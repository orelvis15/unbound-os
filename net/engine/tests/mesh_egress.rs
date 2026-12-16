//! Pasarela de la salida por la malla (docs/SALIDA-MALLA.md) con un motor Tor
//! simulado: solo reenvía con Tor listo, saliendo por la red, hacia relés de
//! su consenso, por un socket protegido, y corta todo al parar.

mod common;

use std::collections::HashSet;
use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpListener};
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use common::*;
use unboundnet::config::TorConfig;
use unboundnet::tor::egress::code;
use unboundnet::tor::{
    BoxedStream, IsolationKey, Progress, Protector, TorBackend, TorBackendFactory, TorTarget,
};
use unboundnet::{start, EngineHandle, GenerationGate, MemoryIo, StartOptions, State};

#[derive(Default)]
struct FakeTor {
    released: AtomicBool,
    relays: Mutex<HashSet<SocketAddr>>,
}

#[async_trait]
impl TorBackend for FakeTor {
    async fn bootstrap(&self, _progress: Progress) -> Result<(), &'static str> {
        while !self.released.load(Ordering::SeqCst) {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        Ok(())
    }
    async fn verify(&self, _host: &str, _port: u16) -> Result<(), &'static str> {
        Ok(())
    }
    async fn connect(&self, _t: TorTarget, _i: IsolationKey) -> io::Result<BoxedStream> {
        Err(io::ErrorKind::Unsupported.into())
    }
    fn is_relay(&self, addr: SocketAddr) -> bool {
        self.relays.lock().unwrap().contains(&addr)
    }
}

struct Factory(Arc<FakeTor>);

impl TorBackendFactory for Factory {
    fn create(&self, _c: &TorConfig, _p: Protector) -> Result<Arc<dyn TorBackend>, &'static str> {
        Ok(self.0.clone())
    }
}

fn cfg(egress: &str) -> String {
    format!(
        r#"{{"generation":4,"mode":"TOR","mtu":1280,"tun":{},
        "state_dir":"/tmp/unbound-test-no-usado/s","cache_dir":"/tmp/unbound-test-no-usado/c",
        "tor":{{"bridges":[],"egress":"{egress}","verify_target":"check.torproject.org:443"}},
        "timeouts":{{"bootstrap_s":30,"verify_s":5}}}}"#,
        tun_json()
    )
}

struct Gw {
    rec: Arc<Recorder>,
    tor: Arc<FakeTor>,
    h: EngineHandle,
    /// El otro extremo de la TUN: si se suelta, el motor se bloquea.
    _tun: unboundnet::MemoryPeer,
}

fn gateway(egress: &str, released: bool) -> Gw {
    let rec = Recorder::new();
    let tor = Arc::new(FakeTor::default());
    tor.released.store(released, Ordering::SeqCst);
    let (io, tun) = MemoryIo::pair();
    let opts = StartOptions {
        gate: Arc::new(GenerationGate::new()),
        tor_factory: Arc::new(Factory(tor.clone())),
    };
    let h = start(io, &cfg(egress), callbacks(&rec), opts).unwrap();
    if released {
        assert!(rec
            .wait_state(State::ReadyTor, Duration::from_secs(5))
            .is_some());
    }
    Gw {
        rec,
        tor,
        h,
        _tun: tun,
    }
}

/// Un «relé» local que responde en mayúsculas.
fn relay() -> SocketAddr {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap();
    std::thread::spawn(move || {
        for s in l.incoming().flatten() {
            std::thread::spawn(move || {
                let mut r = s.try_clone().unwrap();
                let mut w = s;
                let mut buf = [0u8; 4096];
                while let Ok(n) = r.read(&mut buf) {
                    if n == 0 || w.write_all(&buf[..n].to_ascii_uppercase()).is_err() {
                        return;
                    }
                }
            });
        }
    });
    addr
}

fn relay_through(g: &Gw, target: SocketAddr) -> (u8, UnixStream) {
    let (mesh, engine) = UnixStream::pair().unwrap();
    mesh.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let r = g.h.relay_context().unwrap().relay(engine.into(), target);
    (r, mesh)
}

#[test]
fn relays_to_a_consensus_relay_over_a_protected_socket() {
    let g = gateway("network", true);
    let target = relay();
    g.tor.relays.lock().unwrap().insert(target);
    let before = g.rec.protects.lock().unwrap().len();
    let (r, mut mesh) = relay_through(&g, target);
    assert_eq!(code::OK, r);
    assert_eq!(before + 1, g.rec.protects.lock().unwrap().len());
    // Mucho más que un búfer, en los dos sentidos.
    let data: Vec<u8> = (0..200_000u32).map(|i| b'a' + (i % 26) as u8).collect();
    let mut w = mesh.try_clone().unwrap();
    let sent = data.clone();
    let writer = std::thread::spawn(move || w.write_all(&sent).unwrap());
    let mut back = vec![0u8; data.len()];
    mesh.read_exact(&mut back).unwrap();
    writer.join().unwrap();
    assert_eq!(data.to_ascii_uppercase(), back);
    g.h.stop();
}

#[test]
fn refuses_anything_that_is_not_a_relay() {
    let g = gateway("network", true);
    // Un servidor que aceptaría la conexión, pero no está en el consenso.
    let web = relay();
    let (r, _m) = relay_through(&g, web);
    assert_eq!(code::NOT_RELAY, r);
    assert!(g.rec.protects.lock().unwrap().is_empty(), "abrió un socket");
    g.h.stop();
}

#[test]
fn an_unreachable_relay_is_reported() {
    let g = gateway("network", true);
    let closed = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    g.tor.relays.lock().unwrap().insert(closed);
    assert_eq!(code::UNREACHABLE, relay_through(&g, closed).0);
    // Sin protección no se conecta.
    let target = relay();
    g.tor.relays.lock().unwrap().insert(target);
    g.rec.protect_ok.store(false, Ordering::SeqCst);
    assert_eq!(code::UNREACHABLE, relay_through(&g, target).0);
    g.h.stop();
}

#[test]
fn no_relaying_before_tor_is_ready() {
    let g = gateway("network", false);
    let target = relay();
    g.tor.relays.lock().unwrap().insert(target);
    assert_eq!(code::NO_TOR, relay_through(&g, target).0);
    g.tor.released.store(true, Ordering::SeqCst);
    assert!(g
        .rec
        .wait_state(State::ReadyTor, Duration::from_secs(5))
        .is_some());
    assert_eq!(code::OK, relay_through(&g, target).0);
    g.h.stop();
}

#[test]
fn a_phone_that_itself_goes_through_the_mesh_is_not_a_gateway() {
    let g = gateway("mesh", true);
    let target = relay();
    g.tor.relays.lock().unwrap().insert(target);
    assert_eq!(code::NO_TOR, relay_through(&g, target).0);
    assert!(g.rec.protects.lock().unwrap().is_empty());
    g.h.stop();
}

#[test]
fn stopping_the_engine_cuts_relayed_connections() {
    let g = gateway("network", true);
    let target = relay();
    g.tor.relays.lock().unwrap().insert(target);
    let ctx = g.h.relay_context().unwrap();
    let (r, mut mesh) = relay_through(&g, target);
    assert_eq!(code::OK, r);
    mesh.write_all(b"x").unwrap();
    let mut one = [0u8; 1];
    mesh.read_exact(&mut one).unwrap();
    g.h.stop();
    let mut rest = Vec::new();
    assert_eq!(0, mesh.read_to_end(&mut rest).unwrap(), "sigue abierta");
    // Un contexto guardado no reenvía después de parar.
    let (_m, e) = UnixStream::pair().unwrap();
    assert_ne!(code::OK, ctx.relay(e.into(), target));
}
