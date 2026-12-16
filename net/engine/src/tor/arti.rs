//! Motor Tor de producción: `arti-client` en proceso.
//!
//! Características compiladas: tokio, rustls (proveedor `ring`),
//! static-sqlite, compression, onion-service-client, bridge-client y
//! pt-client. Los transportes conectables se configuran solo como *no
//! gestionados*, apuntando al SOCKS5 en proceso de `pt.rs`: Arti nunca lanza
//! binarios externos (sus sockets no pasarían por `protect()`).

use std::collections::{HashMap, HashSet};
use std::io;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use arti_client::config::pt::TransportConfigBuilder;
use arti_client::config::{BoolOrAuto, BridgeConfigBuilder, TorClientConfigBuilder};
use arti_client::status::BlockageKind;
use arti_client::{BootstrapBehavior, IsolationToken, StreamPrefs, TorAddr, TorClient};
use async_trait::async_trait;
use futures::StreamExt;

use super::runtime::{protected_runtime, ProtectedRuntime};
use super::{
    BoxedStream, IsolationKey, Progress, Protector, TorBackend, TorBackendFactory, TorTarget,
};
use crate::config::TorConfig;

/// Fábrica del motor Arti.
#[derive(Debug, Default, Clone, Copy)]
pub struct ArtiFactory;

/// Cliente Arti con un token de aislamiento por grupo.
pub struct ArtiBackend {
    client: Arc<TorClient<ProtectedRuntime>>,
    tokens: Mutex<HashMap<IsolationKey, IsolationToken>>,
    /// ORPorts de los directorios de reserva de Arti: un cliente sin consenso
    /// empieza por ellos (pasarela de la malla, [`super::egress`]).
    fallbacks: HashSet<SocketAddr>,
}

/// Instala `ring` como proveedor criptográfico de rustls (idempotente).
pub fn install_crypto_provider() {
    // rustls marca `ring` como obsoleto por no ofrecer intercambio híbrido
    // poscuántico. Se mantiene a propósito: aws-lc-rs exige cmake para Android,
    // y en Tor el TLS es solo la capa de enlace (los circuitos usan ntor).
    #[allow(deprecated)]
    let provider = rustls::crypto::ring::default_provider();
    let _ = provider.install_default();
}

impl TorBackendFactory for ArtiFactory {
    fn create(
        &self,
        cfg: &TorConfig,
        protector: Protector,
    ) -> Result<Arc<dyn TorBackend>, &'static str> {
        Ok(Arc::new(ArtiBackend::new(cfg, protector)?))
    }
}

/// Cuota de memoria de Arti con el perfil de poca memoria.
const LOW_MEMORY_QUOTA: usize = 48 * 1024 * 1024;
/// Nivel al que Arti vuelve tras recuperar memoria.
const LOW_MEMORY_LOW_WATER: usize = 36 * 1024 * 1024;

impl ArtiBackend {
    /// Crea el cliente sin arrancarlo (debe llamarse dentro de tokio).
    pub fn new(cfg: &TorConfig, protector: Protector) -> Result<ArtiBackend, &'static str> {
        install_crypto_provider();
        let runtime = protected_runtime(protector, cfg.egress).map_err(|_| "tor-runtime")?;
        for dir in [&cfg.state_dir, &cfg.cache_dir] {
            std::fs::create_dir_all(dir).map_err(|_| "tor-storage")?;
        }
        // Puentes distintos de los del arranque anterior: Arti no los probaría
        // mientras conserve la muestra vieja (ver guards.rs).
        super::guards::sync_bridge_state(
            &cfg.state_dir,
            cfg.bridges.iter().map(|b| b.line.as_str()),
        )?;
        let mut b = TorClientConfigBuilder::from_directories(&cfg.state_dir, &cfg.cache_dir);
        // Los directorios están en el almacenamiento privado de la app, que
        // Android ya aísla por UID y SELinux; las comprobaciones de permisos
        // de fs-mistrust fallan con la jerarquía de /data de Android.
        b.storage().permissions().dangerously_trust_everyone();
        if cfg.low_memory {
            // Teléfonos de 2–3 GB: Arti libera memoria (cierra circuitos y
            // colas) al pasar de la cuota, en vez de crecer hasta que Android
            // mate el proceso del túnel.
            b.system()
                .memory()
                .max(LOW_MEMORY_QUOTA)
                .low_water(LOW_MEMORY_LOW_WATER);
        }
        for bridge in &cfg.bridges {
            let bb: BridgeConfigBuilder = bridge
                .line
                .parse()
                .map_err(|_| "invalid-config:tor.bridges")?;
            b.bridges().bridges().push(bb);
        }
        if !cfg.bridges.is_empty() {
            b.bridges().enabled(BoolOrAuto::Explicit(true));
        }
        if let Some(pt) = &cfg.pt_proxy {
            let mut t = TransportConfigBuilder::default();
            let protocols = pt
                .protocols
                .iter()
                .map(|p| p.parse())
                .collect::<Result<Vec<_>, _>>()
                .map_err(|_| "invalid-config:tor.bridges")?;
            t.protocols(protocols).proxy_addr(pt.addr);
            b.bridges().transports().push(t);
        }
        let config = b.build().map_err(|_| "tor-config")?;
        let fallbacks = {
            use tor_linkspec::HasAddrs;
            let list: &tor_dircommon::fallback::FallbackList = config.as_ref();
            list.iter().flat_map(|f| f.addrs()).collect()
        };
        let client = TorClient::with_runtime(runtime)
            .config(config)
            .bootstrap_behavior(BootstrapBehavior::Manual)
            .create_unbootstrapped()
            .map_err(|_| "tor-init")?;
        Ok(ArtiBackend {
            client,
            tokens: Mutex::new(HashMap::new()),
            fallbacks,
        })
    }

    fn token(&self, key: IsolationKey) -> IsolationToken {
        let mut t = match self.tokens.lock() {
            Ok(t) => t,
            Err(e) => e.into_inner(),
        };
        *t.entry(key).or_insert_with(IsolationToken::new)
    }

    fn prefs(&self, key: IsolationKey) -> StreamPrefs {
        let mut prefs = StreamPrefs::new();
        prefs.connect_to_onion_services(BoolOrAuto::Explicit(true));
        prefs.set_isolation(self.token(key));
        prefs
    }
}

#[async_trait]
impl TorBackend for ArtiBackend {
    async fn bootstrap(&self, progress: Progress) -> Result<(), &'static str> {
        let mut events = self.client.bootstrap_events();
        let boot = self.client.bootstrap();
        futures::pin_mut!(boot);
        progress((self.client.bootstrap_status().as_frac() * 100.0) as u8);
        loop {
            tokio::select! {
                r = &mut boot => return r.map_err(|_| "bootstrap-failed"),
                ev = events.next() => match ev {
                    Some(s) => {
                        progress((s.as_frac() * 100.0) as u8);
                        // Arti solo lo declara tras 60 s y 6 intentos, con el
                        // desfase autenticado por los relés: no hace falta
                        // esperar al plazo del arranque para decirlo.
                        if s.blocked().is_some_and(|b| matches!(b.kind(), BlockageKind::ClockSkewed)) {
                            return Err("tor-clock");
                        }
                    }
                    None => return (&mut boot).await.map_err(|_| "bootstrap-failed"),
                },
            }
        }
    }

    fn blockage(&self) -> Option<&'static str> {
        match self.client.bootstrap_status().blocked()?.kind() {
            BlockageKind::ClockSkewed => Some("tor-clock"),
            _ => None,
        }
    }

    async fn verify(&self, host: &str, port: u16) -> Result<(), &'static str> {
        // Circuito propio para la sonda, separado de las aplicaciones.
        let mut prefs = StreamPrefs::new();
        prefs.new_isolation_group();
        let addr: TorAddr = match host.parse::<std::net::IpAddr>() {
            Ok(ip) => TorAddr::dangerously_from((ip, port)).map_err(|_| "verify-config")?,
            Err(_) => TorAddr::from((host, port)).map_err(|_| "verify-config")?,
        };
        let stream = self
            .client
            .connect_with_prefs(addr, &prefs)
            .await
            .map_err(|_| "verify-failed")?;
        drop(stream);
        Ok(())
    }

    async fn connect(&self, target: TorTarget, isolation: IsolationKey) -> io::Result<BoxedStream> {
        let prefs = self.prefs(isolation);
        let addr = match target {
            TorTarget::Host(h, p) => TorAddr::from((h.as_str(), p)),
            // La aplicación eligió una IP literal; no la resolvimos nosotros.
            TorTarget::Ip(sa) => TorAddr::dangerously_from((sa.ip(), sa.port())),
        }
        .map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
        let stream = self
            .client
            .connect_with_prefs(addr, &prefs)
            .await
            .map_err(|_| io::Error::from(io::ErrorKind::ConnectionRefused))?;
        Ok(Box::new(stream))
    }

    fn is_relay(&self, addr: SocketAddr) -> bool {
        use tor_linkspec::HasAddrs;
        if self.fallbacks.contains(&addr) {
            return true;
        }
        use tor_netdir::Timeliness;
        let Ok(dirs) = self.client.dirmgr() else {
            return false;
        };
        let Ok(netdir) = dirs.netdir(Timeliness::Timely) else {
            return false;
        };
        let found = netdir.relays().any(|r| r.addrs().any(|a| a == addr));
        found
    }
}

#[cfg(test)]
mod low_memory_tests {
    use super::*;

    /// Sin consenso, la pasarela solo acepta los directorios de reserva.
    #[tokio::test]
    async fn without_a_consensus_only_fallbacks_are_relays() {
        struct Never;
        impl crate::Callbacks for Never {
            fn protect(&self, _fd: std::os::fd::RawFd) -> bool {
                false
            }
            fn owner_uid(&self, _p: u8, _s: SocketAddr, _d: SocketAddr) -> i32 {
                -1
            }
            fn on_state(&self, _g: u64, _s: unbound_policy::State, _c: &str) {}
        }
        let tmp = std::env::temp_dir().join(format!("unbound-fallbacks-{}", std::process::id()));
        let cfg = TorConfig {
            state_dir: tmp.join("state"),
            cache_dir: tmp.join("cache"),
            bridges: Vec::new(),
            isolate_by_uid: true,
            verify_host: "check.torproject.org".into(),
            verify_port: 443,
            low_memory: false,
            pt_proxy: None,
            egress: Default::default(),
        };
        let b = ArtiBackend::new(&cfg, Protector::new(Arc::new(Never))).unwrap();
        assert!(b.fallbacks.len() > 100, "{}", b.fallbacks.len());
        let some = *b.fallbacks.iter().next().unwrap();
        assert!(b.is_relay(some));
        assert!(!b.is_relay("192.0.2.1:443".parse().unwrap()));
        assert!(!b.is_relay(SocketAddr::new(some.ip(), some.port().wrapping_add(1))));
        let _ = std::fs::remove_dir_all(&tmp);
    }

    /// La cuota del perfil de poca memoria es una configuración válida para Arti.
    #[test]
    fn arti_accepts_memory_quota() {
        let dir = std::env::temp_dir().join(format!("unbound-arti-quota-{}", std::process::id()));
        let mut b = TorClientConfigBuilder::from_directories(dir.join("state"), dir.join("cache"));
        b.storage().permissions().dangerously_trust_everyone();
        b.system()
            .memory()
            .max(LOW_MEMORY_QUOTA)
            .low_water(LOW_MEMORY_LOW_WATER);
        let cfg = b.build().expect("configuración de Arti válida");
        assert!(
            format!("{cfg:?}").contains(&LOW_MEMORY_QUOTA.to_string()),
            "la cuota queda en la configuración"
        );
    }
}

#[cfg(test)]
mod live_pt_tests {
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use super::*;
    use crate::config::parse_bridge_line;
    use crate::tor::pt;

    struct AllowAll;
    impl crate::callbacks::Callbacks for AllowAll {
        fn protect(&self, _fd: std::os::fd::RawFd) -> bool {
            true
        }
        fn resolve(&self, host: &str) -> Vec<std::net::IpAddr> {
            use std::net::ToSocketAddrs;
            (host, 0)
                .to_socket_addrs()
                .map(|all| all.map(|a| a.ip()).collect())
                .unwrap_or_default()
        }
        fn owner_uid(&self, _: u8, _: std::net::SocketAddr, _: std::net::SocketAddr) -> i32 {
            -1
        }
        fn on_state(&self, _: u64, _: unbound_policy::State, _: &str) {}
    }

    /// Red Tor real a través de puentes y la biblioteca de transportes.
    /// Se ejecuta a mano:
    ///
    /// ```text
    /// UNBOUND_PT_LIB=<libunboundpt del anfitrión> UNBOUND_BRIDGES=<fichero, una línea por puente> \
    ///   cargo test -p unbound-net --lib live_bridges -- --ignored --nocapture
    /// ```
    /// `UNBOUND_LOW_MEMORY=1` aplica el perfil de poca memoria.
    #[test]
    #[ignore]
    fn live_bridges_bootstrap_and_streams() {
        if let Ok(filter) = std::env::var("UNBOUND_TRACE") {
            let _ = tracing_subscriber::fmt()
                .with_env_filter(tracing_subscriber::EnvFilter::new(filter))
                .with_writer(std::io::stderr)
                .try_init();
        }
        let path = std::env::var("UNBOUND_BRIDGES").expect("UNBOUND_BRIDGES");
        let bridges = std::fs::read_to_string(path)
            .expect("fichero de puentes")
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(|l| parse_bridge_line(l).expect("línea de puente"))
            .collect();
        // UNBOUND_LIVE_DIR reutiliza un estado existente (p. ej. copiado del
        // emulador: no_backup/tor-state y cache/tor-cache).
        let (state_dir, cache_dir) = match std::env::var("UNBOUND_LIVE_DIR") {
            Ok(d) => {
                let d = std::path::PathBuf::from(d);
                (d.join("no_backup/tor-state"), d.join("cache/tor-cache"))
            }
            Err(_) => {
                let d =
                    std::env::temp_dir().join(format!("unbound-live-pt-{}", std::process::id()));
                (d.join("state"), d.join("cache"))
            }
        };
        let cfg = TorConfig {
            state_dir,
            cache_dir,
            bridges,
            isolate_by_uid: true,
            verify_host: "check.torproject.org".into(),
            verify_port: 443,
            low_memory: std::env::var("UNBOUND_LOW_MEMORY").is_ok(),
            pt_proxy: None,
            egress: Default::default(),
        };
        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let protector = Protector::new(Arc::new(AllowAll));
            let (_running, tcfg) = pt::launch(&cfg, protector.clone()).expect("transportes");
            let backend = ArtiBackend::new(&tcfg, protector).expect("arti");
            let t0 = Instant::now();
            backend
                .bootstrap(Box::new(|p| eprintln!("bootstrap {p}%")))
                .await
                .expect("bootstrap");
            eprintln!("bootstrap en {:?}", t0.elapsed());
            for i in 0..3 {
                let t = Instant::now();
                let mut prefs = StreamPrefs::new();
                prefs.new_isolation_group();
                let addr = TorAddr::from(("check.torproject.org", 443)).unwrap();
                match tokio::time::timeout(
                    Duration::from_secs(90),
                    backend.client.connect_with_prefs(addr, &prefs),
                )
                .await
                {
                    Ok(Ok(_)) => eprintln!("flujo {i}: OK en {:?}", t.elapsed()),
                    Ok(Err(e)) => eprintln!("flujo {i}: error «{e}» en {:?}", t.elapsed()),
                    Err(_) => eprintln!("flujo {i}: sin respuesta en 90 s"),
                }
            }
        });
    }
}
