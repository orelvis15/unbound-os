//! Motor Tor de producción: `arti-client` en proceso.
//!
//! Características compiladas: tokio, rustls (proveedor `ring`),
//! static-sqlite, compression, onion-service-client y bridge-client.
//! **No** se compila `pt-client`: los transportes conectables se ejecutan
//! como binarios externos cuyos sockets no pasan por `protect()`; una línea
//! de puente con transporte produce BLOCKED `pt-unavailable` (ver mod.rs).

use std::collections::HashMap;
use std::io;
use std::sync::{Arc, Mutex};

use arti_client::config::{BoolOrAuto, BridgeConfigBuilder, TorClientConfigBuilder};
use arti_client::{BootstrapBehavior, IsolationToken, StreamPrefs, TorAddr, TorClient};
use async_trait::async_trait;
use futures::StreamExt;

use super::runtime::{protected_runtime, ProtectedRuntime};
use super::{BoxedStream, IsolationKey, Progress, Protector, TorBackend, TorBackendFactory, TorTarget};
use crate::config::TorConfig;

/// Fábrica del motor Arti.
#[derive(Debug, Default, Clone, Copy)]
pub struct ArtiFactory;

/// Cliente Arti con un token de aislamiento por grupo.
pub struct ArtiBackend {
    client: Arc<TorClient<ProtectedRuntime>>,
    tokens: Mutex<HashMap<IsolationKey, IsolationToken>>,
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
    fn create(&self, cfg: &TorConfig, protector: Protector) -> Result<Arc<dyn TorBackend>, &'static str> {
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
        let runtime = protected_runtime(protector).map_err(|_| "tor-runtime")?;
        for dir in [&cfg.state_dir, &cfg.cache_dir] {
            std::fs::create_dir_all(dir).map_err(|_| "tor-storage")?;
        }
        let mut b = TorClientConfigBuilder::from_directories(&cfg.state_dir, &cfg.cache_dir);
        // Los directorios están en el almacenamiento privado de la app, que
        // Android ya aísla por UID y SELinux; las comprobaciones de permisos
        // de fs-mistrust fallan con la jerarquía de /data de Android.
        b.storage().permissions().dangerously_trust_everyone();
        if cfg.low_memory {
            // Teléfonos de 2–3 GB: Arti libera memoria (cierra circuitos y
            // colas) al pasar de la cuota, en vez de crecer hasta que Android
            // mate el proceso del túnel.
            b.system().memory().max(LOW_MEMORY_QUOTA).low_water(LOW_MEMORY_LOW_WATER);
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
        let config = b.build().map_err(|_| "tor-config")?;
        let client = TorClient::with_runtime(runtime)
            .config(config)
            .bootstrap_behavior(BootstrapBehavior::Manual)
            .create_unbootstrapped()
            .map_err(|_| "tor-init")?;
        Ok(ArtiBackend {
            client,
            tokens: Mutex::new(HashMap::new()),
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
                    Some(s) => progress((s.as_frac() * 100.0) as u8),
                    None => return (&mut boot).await.map_err(|_| "bootstrap-failed"),
                },
            }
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
}

#[cfg(test)]
mod low_memory_tests {
    use super::*;

    /// La cuota del perfil de poca memoria es una configuración válida para Arti.
    #[test]
    fn arti_accepts_memory_quota() {
        let dir = std::env::temp_dir().join(format!("unbound-arti-quota-{}", std::process::id()));
        let mut b = TorClientConfigBuilder::from_directories(dir.join("state"), dir.join("cache"));
        b.storage().permissions().dangerously_trust_everyone();
        b.system().memory().max(LOW_MEMORY_QUOTA).low_water(LOW_MEMORY_LOW_WATER);
        let cfg = b.build().expect("configuración de Arti válida");
        assert!(format!("{cfg:?}").contains(&LOW_MEMORY_QUOTA.to_string()), "la cuota queda en la configuración");
    }
}
