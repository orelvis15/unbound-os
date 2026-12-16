//! Salida por la malla contra la red Tor pública: un motor hace de pasarela
//! (Tor por la red) y otro, sin red propia (`"egress":"mesh"`), arranca Arti
//! desde cero y verifica un flujo solo a través de la pasarela. El enlace de
//! malla se sustituye por un socket local; el protocolo de canales tiene sus
//! propias pruebas en `rust/mesh`.
//!
//! ```sh
//! cargo test -p unbound-net --test mesh_egress_live -- --ignored --nocapture
//! ```

mod common;

use std::net::SocketAddr;
use std::os::fd::{IntoRawFd, RawFd};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use common::*;
use unboundnet::tor::egress::{code, RelayContext};
use unboundnet::{start, Callbacks, MemoryIo, StartOptions, State};

fn cfg(dir: &Path, egress: &str) -> String {
    format!(
        r#"{{"generation":1,"mode":"TOR","tun":{},"state_dir":"{}","cache_dir":"{}",
        "tor":{{"bridges":[],"egress":"{egress}","verify_target":"check.torproject.org:443"}},
        "timeouts":{{"bootstrap_s":240,"verify_s":60}}}}"#,
        tun_json(),
        dir.join("state").display(),
        dir.join("cache").display()
    )
}

/// El teléfono sin red: cada conexión de Arti la abre la pasarela.
struct Client {
    rec: Arc<Recorder>,
    gateway: Arc<RelayContext>,
    dials: AtomicUsize,
    results: Mutex<Vec<u8>>,
}

impl Callbacks for Client {
    fn protect(&self, fd: RawFd) -> bool {
        self.rec.protects.lock().unwrap().push((fd, Instant::now()));
        false
    }
    fn egress_dial(&self, target: SocketAddr) -> Option<RawFd> {
        self.dials.fetch_add(1, Ordering::SeqCst);
        let (ours, theirs) = UnixStream::pair().ok()?;
        let r = self.gateway.relay(theirs.into(), target);
        self.results.lock().unwrap().push(r);
        (r == code::OK).then(|| ours.into_raw_fd())
    }
    fn owner_uid(&self, _p: u8, _s: SocketAddr, _d: SocketAddr) -> i32 {
        -1
    }
    fn on_state(&self, generation: u64, state: State, cause: &str) {
        eprintln!("[cliente] {state:?} {cause}");
        self.rec
            .states
            .lock()
            .unwrap()
            .push((generation, state, cause.to_string()));
    }
}

#[test]
#[ignore = "contacta con la red Tor pública"]
fn a_phone_without_network_reaches_tor_through_a_gateway() {
    let base = std::env::temp_dir().join(format!("unbound-mesh-live-{}", std::process::id()));
    // La pasarela: Tor por la red, como cualquier teléfono con conexión.
    let grec = Recorder::new();
    let (gio, _gtun) = MemoryIo::pair();
    let gw = start(
        gio,
        &cfg(&base.join("gateway"), "network"),
        callbacks(&grec),
        StartOptions::default(),
    )
    .unwrap();
    let t0 = Instant::now();
    assert!(
        grec.wait_state(State::ReadyTor, Duration::from_secs(300))
            .is_some(),
        "la pasarela no llegó a READY_TOR: {:?}",
        grec.states()
    );
    eprintln!("pasarela lista en {:?}", t0.elapsed());

    // El cliente: estado vacío, sin consenso; ningún socket de red.
    let crec = Recorder::new();
    let client = Arc::new(Client {
        rec: crec.clone(),
        gateway: Arc::new(gw.relay_context().unwrap()),
        dials: AtomicUsize::new(0),
        results: Mutex::new(Vec::new()),
    });
    let (cio, _ctun) = MemoryIo::pair();
    let t1 = Instant::now();
    let ch = start(
        cio,
        &cfg(&base.join("client"), "mesh"),
        client.clone(),
        StartOptions::default(),
    )
    .unwrap();
    let ready = crec.wait_state(State::ReadyTor, Duration::from_secs(300));
    let results = client.results.lock().unwrap().clone();
    eprintln!(
        "cliente: {:?} en {:?}; {} conexiones por la pasarela, resultados {:?}",
        ready.as_ref().map(|_| "READY_TOR"),
        t1.elapsed(),
        client.dials.load(Ordering::SeqCst),
        results
    );
    assert!(
        ready.is_some(),
        "el cliente no llegó a READY_TOR: {:?}",
        crec.states()
    );
    assert!(results.contains(&code::OK));
    assert!(
        !results.contains(&code::NOT_RELAY),
        "pidió algo que no es un relé"
    );
    assert!(
        crec.protects.lock().unwrap().is_empty(),
        "el cliente abrió un socket de red"
    );
    ch.stop();
    gw.stop();
    let _ = std::fs::remove_dir_all(&base);
}
