//! Salida por la malla contra la red Tor pública: un motor hace de pasarela
//! (Tor por la red) y otro, sin red propia (`"egress":"mesh"`), arranca Arti
//! desde cero y verifica un flujo solo a través de la pasarela.
//!
//! - `a_phone_without_network_reaches_tor_through_a_gateway`: el enlace de
//!   malla es un socket local directo.
//! - `tor_bootstraps_over_encrypted_mesh_frames`: entre los dos, el protocolo
//!   de canales de `unbound-mesh` (Noise IK, tramas de 512 bytes, crédito),
//!   como entre dos teléfonos.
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
use unbound_mesh::crypto::{OsRandom, X25519KeyPair};
use unbound_mesh::egress::driver::{Driver, Host};
use unbound_mesh::egress::{Egress, Share};
use unbound_mesh::util::SystemClock;
use unboundnet::tor::egress::{code, RelayContext};
use unboundnet::{start, Callbacks, EngineHandle, MemoryIo, MemoryPeer, StartOptions, State};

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

/// Un teléfono con red, ya en READY_TOR.
fn gateway_engine(dir: &Path) -> (EngineHandle, MemoryPeer) {
    let rec = Recorder::new();
    let (io, tun) = MemoryIo::pair();
    let h = start(
        io,
        &cfg(dir, "network"),
        callbacks(&rec),
        StartOptions::default(),
    )
    .unwrap();
    assert!(
        rec.wait_state(State::ReadyTor, Duration::from_secs(300))
            .is_some(),
        "la pasarela no llegó a READY_TOR: {:?}",
        rec.states()
    );
    (h, tun)
}

/// Un lado del enlace de malla: tramas al otro teléfono; la pasarela entrega
/// cada petición a su motor.
struct Phone {
    peer: Mutex<std::sync::Weak<Driver>>,
    peer_link: &'static str,
    gateway: Option<Arc<RelayContext>>,
    frames: AtomicUsize,
    bytes: AtomicUsize,
    largest: AtomicUsize,
}

impl Host for Phone {
    fn send(&self, _link: &str, frame: Vec<u8>) {
        self.frames.fetch_add(1, Ordering::Relaxed);
        self.bytes.fetch_add(frame.len(), Ordering::Relaxed);
        self.largest.fetch_max(frame.len(), Ordering::Relaxed);
        let peer = self.peer.lock().unwrap().upgrade();
        if let Some(p) = peer {
            p.on_frame(self.peer_link, &frame);
        }
    }
    fn relay(&self, fd: std::os::fd::OwnedFd, target: SocketAddr) -> u8 {
        match &self.gateway {
            Some(g) => g.relay(fd, target),
            None => code::NO_TOR,
        }
    }
}

/// El cliente pide cada conexión a su conductor de malla.
struct MeshClient {
    rec: Arc<Recorder>,
    driver: Arc<Driver>,
    results: Mutex<Vec<u8>>,
}

impl Callbacks for MeshClient {
    fn protect(&self, fd: RawFd) -> bool {
        self.rec.protects.lock().unwrap().push((fd, Instant::now()));
        false
    }
    fn egress_dial(&self, target: SocketAddr) -> Option<RawFd> {
        let r = self.driver.open(target);
        self.results
            .lock()
            .unwrap()
            .push(*r.as_ref().err().unwrap_or(&code::OK));
        r.ok().map(IntoRawFd::into_raw_fd)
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
fn tor_bootstraps_over_encrypted_mesh_frames() {
    let base = std::env::temp_dir().join(format!("unbound-mesh-frames-{}", std::process::id()));
    let t0 = Instant::now();
    let (gw, _gtun) = gateway_engine(&base.join("gateway"));
    eprintln!("pasarela lista en {:?}", t0.elapsed());

    // Dos teléfonos que se conocen (contactos verificados) y un enlace entre ellos.
    let ck = X25519KeyPair::generate(&OsRandom);
    let gk = X25519KeyPair::generate(&OsRandom);
    let (cpub, gpub) = (ck.public_key(), gk.public_key());
    let to_gateway = Arc::new(Phone {
        peer: Mutex::new(std::sync::Weak::new()),
        peer_link: "from-client",
        gateway: None,
        frames: AtomicUsize::new(0),
        bytes: AtomicUsize::new(0),
        largest: AtomicUsize::new(0),
    });
    let to_client = Arc::new(Phone {
        peer: Mutex::new(std::sync::Weak::new()),
        peer_link: "from-gateway",
        gateway: Some(Arc::new(gw.relay_context().unwrap())),
        frames: AtomicUsize::new(0),
        bytes: AtomicUsize::new(0),
        largest: AtomicUsize::new(0),
    });
    let client_mesh = Arc::new(Driver::new(
        Egress::new(ck, Arc::new(OsRandom), Box::new(move || vec![gpub])),
        to_gateway.clone(),
        Arc::new(SystemClock),
    ));
    let gateway_mesh = Arc::new(Driver::new(
        Egress::new(gk, Arc::new(OsRandom), Box::new(move || vec![cpub])),
        to_client.clone(),
        Arc::new(SystemClock),
    ));
    *to_gateway.peer.lock().unwrap() = Arc::downgrade(&gateway_mesh);
    *to_client.peer.lock().unwrap() = Arc::downgrade(&client_mesh);
    assert!(client_mesh.link_up("from-gateway", 512));
    assert!(gateway_mesh.link_up("from-client", 512));
    gateway_mesh.set_share(Share {
        enabled: true,
        quota_bytes: 64 << 20,
        expires_at: i64::MAX,
    });

    let crec = Recorder::new();
    let client = Arc::new(MeshClient {
        rec: crec.clone(),
        driver: client_mesh.clone(),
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
    let (up, down) = (&to_gateway, &to_client);
    eprintln!(
        "cliente: {:?} en {:?}; conexiones {:?}; tramas cliente→pasarela {} ({} KiB), \
         pasarela→cliente {} ({} KiB), la mayor {} bytes; pasarela {}",
        ready.as_ref().map(|_| "READY_TOR"),
        t1.elapsed(),
        results,
        up.frames.load(Ordering::Relaxed),
        up.bytes.load(Ordering::Relaxed) / 1024,
        down.frames.load(Ordering::Relaxed),
        down.bytes.load(Ordering::Relaxed) / 1024,
        up.largest
            .load(Ordering::Relaxed)
            .max(down.largest.load(Ordering::Relaxed)),
        gateway_mesh.stats_json()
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
    assert!(up.largest.load(Ordering::Relaxed) <= 512);
    assert!(down.largest.load(Ordering::Relaxed) <= 512);
    ch.stop();
    client_mesh.shutdown();
    gateway_mesh.shutdown();
    gw.stop();
    let _ = std::fs::remove_dir_all(&base);
}
