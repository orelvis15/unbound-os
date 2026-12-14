//! Camino de paquetes del modo Tor con un motor Tor simulado (sin red):
//! puerta de política antes de READY, DNS virtual, descarte de UDP/QUIC/
//! STUN/ICMP, flujos TCP por nombre y aislamiento por UID.

mod common;

use std::io;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use common::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use unboundnet::config::TorConfig;
use unboundnet::tor::{
    BoxedStream, IsolationKey, Progress, Protector, TorBackend, TorBackendFactory, TorTarget,
};
use unboundnet::{
    dns, start, wire, EngineHandle, GenerationGate, MemoryIo, MemoryPeer, StartOptions, State,
};

#[derive(Default)]
struct FakeTor {
    released: AtomicBool,
    boots: AtomicUsize,
    verified: Mutex<Vec<(String, u16)>>,
    /// La sonda falla tantas veces antes de funcionar.
    verify_failures: AtomicUsize,
    connects: Mutex<Vec<(TorTarget, IsolationKey)>>,
    /// Lo que respondería Arti a «¿por qué no avanza?».
    blockage: Mutex<Option<&'static str>>,
}

#[async_trait]
impl TorBackend for FakeTor {
    async fn bootstrap(&self, progress: Progress) -> Result<(), &'static str> {
        self.boots.fetch_add(1, Ordering::SeqCst);
        progress(10);
        while !self.released.load(Ordering::SeqCst) {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        progress(100);
        Ok(())
    }

    async fn verify(&self, host: &str, port: u16) -> Result<(), &'static str> {
        self.verified.lock().unwrap().push((host.to_string(), port));
        let left = self.verify_failures.load(Ordering::SeqCst);
        if left > 0 {
            self.verify_failures.store(left - 1, Ordering::SeqCst);
            return Err("verify-failed");
        }
        Ok(())
    }

    fn blockage(&self) -> Option<&'static str> {
        *self.blockage.lock().unwrap()
    }

    async fn connect(&self, target: TorTarget, isolation: IsolationKey) -> io::Result<BoxedStream> {
        self.connects.lock().unwrap().push((target, isolation));
        // Servidor de eco en memoria en lugar de un flujo Tor.
        let (client, mut server) = tokio::io::duplex(64 * 1024);
        tokio::spawn(async move {
            let mut buf = [0u8; 4096];
            loop {
                match server.read(&mut buf).await {
                    Ok(0) | Err(_) => return,
                    Ok(n) => {
                        if server.write_all(&buf[..n]).await.is_err() {
                            return;
                        }
                    }
                }
            }
        });
        Ok(Box::new(client))
    }
}

struct Factory(Arc<FakeTor>);

impl TorBackendFactory for Factory {
    fn create(&self, _cfg: &TorConfig, _p: Protector) -> Result<Arc<dyn TorBackend>, &'static str> {
        Ok(self.0.clone())
    }
}

fn tor_cfg(generation: u64, bridges: &str, isolate: bool) -> String {
    format!(
        r#"{{"generation":{generation},"mode":"TOR","mtu":1280,"tun":{},
        "state_dir":"/tmp/unbound-test-no-usado/s","cache_dir":"/tmp/unbound-test-no-usado/c",
        "tor":{{"bridges":[{bridges}],"isolate_by_uid":{isolate},"verify_target":"check.torproject.org:443"}},
        "timeouts":{{"bootstrap_s":30,"verify_s":5}}}}"#,
        tun_json()
    )
}

struct Setup {
    rec: Arc<Recorder>,
    tor: Arc<FakeTor>,
    peer: MemoryPeer,
    h: EngineHandle,
}

fn setup(released: bool, isolate: bool) -> Setup {
    let rec = Recorder::new();
    let tor = Arc::new(FakeTor::default());
    tor.released.store(released, Ordering::SeqCst);
    let (io, peer) = MemoryIo::pair();
    let opts = StartOptions {
        gate: Arc::new(GenerationGate::new()),
        tor_factory: Arc::new(Factory(tor.clone())),
    };
    let h = start(io, &tor_cfg(3, "", isolate), callbacks(&rec), opts).unwrap();
    Setup { rec, tor, peer, h }
}

fn ready(s: &Setup) {
    assert!(
        s.rec
            .wait_state(State::ReadyTor, Duration::from_secs(5))
            .is_some(),
        "{:?}",
        s.rec.states()
    );
}

fn resolve(s: &Setup, id: u16, name: &str) -> std::net::Ipv4Addr {
    s.peer.send(dns_query(
        "10.111.0.2:5353",
        "10.111.0.53:53",
        id,
        name,
        dns::TYPE_A,
    ));
    let resp = s
        .peer
        .recv_timeout(Duration::from_secs(2))
        .expect("respuesta DNS");
    let v = wire::parse_udp(&resp).unwrap();
    assert_eq!(v.src, "10.111.0.53:53".parse::<SocketAddr>().unwrap());
    assert_eq!(v.dst, "10.111.0.2:5353".parse::<SocketAddr>().unwrap());
    assert!(wire::l4_checksum_ok(&resp) && wire::ipv4_header_ok(&resp));
    a_record(v.payload).expect("registro A")
}

#[test]
fn nothing_passes_before_ready_then_states_follow_the_table() {
    let s = setup(false, true);
    assert!(s
        .rec
        .wait_cause(State::Connecting, "bootstrap 10%", Duration::from_secs(2)));
    // CONNECTING: ni DNS ni TCP.
    s.peer.send(dns_query(
        "10.111.0.2:5353",
        "10.111.0.53:53",
        1,
        "example.com",
        dns::TYPE_A,
    ));
    s.peer.send(tcp4(
        "10.111.0.2:40000".parse().unwrap(),
        "93.184.216.34:443".parse().unwrap(),
        1,
        0,
        SYN,
        b"",
    ));
    assert!(wait_until(Duration::from_secs(2), || s
        .h
        .counters()
        .dropped_by_policy
        == 2));
    assert!(s.peer.drain_for(Duration::from_millis(300)).is_empty());
    assert!(s.tor.connects.lock().unwrap().is_empty());
    assert_eq!(s.h.counters().dns_queries, 0);

    s.tor.released.store(true, Ordering::SeqCst);
    ready(&s);
    assert_eq!(
        s.tor.verified.lock().unwrap().as_slice(),
        &[("check.torproject.org".to_string(), 443)]
    );
    let seq = s.rec.state_seq();
    let pos = |st: State| seq.iter().position(|x| *x == st).unwrap();
    assert!(pos(State::Connecting) < pos(State::Verifying));
    assert!(pos(State::Verifying) < pos(State::ReadyTor));
    assert!(s
        .rec
        .wait_cause(State::Connecting, "bootstrap 100%", Duration::from_secs(1)));
    s.h.stop();
}

#[test]
fn virtual_dns_answers_a_with_fake_ip_and_aaaa_empty() {
    let s = setup(true, true);
    ready(&s);
    let ip = resolve(&s, 0x1111, "Example.COM");
    assert_eq!(ip.octets()[0..2], [198, 18]);
    assert_eq!(resolve(&s, 0x2222, "example.com"), ip, "nombre estable");
    let other = resolve(&s, 0x3333, "torproject.org");
    assert_ne!(other, ip);

    s.peer.send(dns_query(
        "10.111.0.2:5353",
        "10.111.0.53:53",
        0x4444,
        "example.com",
        dns::TYPE_AAAA,
    ));
    let resp = s.peer.recv_timeout(Duration::from_secs(2)).unwrap();
    let v = wire::parse_udp(&resp).unwrap();
    let h = dns::parse_header(v.payload).unwrap();
    assert_eq!(h.id, 0x4444);
    assert_eq!(h.rcode(), dns::RCODE_NOERROR);
    assert_eq!(h.ancount, 0);

    // IPv6: consulta al resolvedor virtual IPv6, respuesta desde él.
    s.peer.send(dns_query(
        "[fd75:6e62:6f75::2]:5353",
        "[fd75:6e62:6f75::53]:53",
        0x5555,
        "example.com",
        dns::TYPE_A,
    ));
    let resp = s.peer.recv_timeout(Duration::from_secs(2)).unwrap();
    let v = wire::parse_udp(&resp).unwrap();
    assert_eq!(
        v.src,
        "[fd75:6e62:6f75::53]:53".parse::<SocketAddr>().unwrap()
    );
    assert_eq!(a_record(v.payload), Some(ip));
    assert!(wire::l4_checksum_ok(&resp));

    // DNS a otro servidor: UDP genérico, descartado.
    s.peer.send(dns_query(
        "10.111.0.2:5353",
        "8.8.8.8:53",
        9,
        "example.com",
        dns::TYPE_A,
    ));
    assert!(s.peer.recv_timeout(Duration::from_millis(300)).is_none());
    assert_eq!(s.h.counters().dns_queries, 5);
    assert_eq!(s.h.counters().dropped_udp, 1);
    // Las estadísticas no contienen nombres ni direcciones.
    let json = s.h.stats_json();
    assert!(!json.contains("example") && !json.contains("198.18"));
    s.h.stop();
}

#[test]
fn quic_stun_udp_and_icmp_are_dropped_in_tor_mode() {
    let s = setup(true, true);
    ready(&s);
    s.peer
        .send(udp("10.111.0.2:5000", "142.250.0.1:443", b"quic-initial"));
    s.peer
        .send(udp("10.111.0.2:5001", "74.125.0.1:19302", b"stun"));
    s.peer.send(udp("10.111.0.2:5002", "1.2.3.4:3478", b"stun"));
    s.peer.send(udp("10.111.0.2:5003", "1.2.3.4:9999", b"udp"));
    s.peer.send(udp(
        "[fd75:6e62:6f75::2]:5004",
        "[2001:db8::1]:443",
        b"quic6",
    ));
    s.peer.send(icmp_echo(TUN_V4, "8.8.8.8".parse().unwrap()));
    assert!(wait_until(Duration::from_secs(2), || {
        let c = s.h.counters();
        c.dropped_udp == 5 && c.dropped_icmp == 1
    }));
    assert!(s.peer.drain_for(Duration::from_millis(300)).is_empty());
    assert!(s.tor.connects.lock().unwrap().is_empty());
    s.h.stop();
}

/// Abre un flujo TCP desde la «aplicación» y devuelve el número de
/// secuencia del servidor y el siguiente nuestro.
fn handshake(s: &Setup, src: SocketAddr, dst: SocketAddr) -> (u32, u32) {
    let isn = 1000u32;
    s.peer.send(tcp4(src, dst, isn, 0, SYN, b""));
    let synack = loop {
        let p = s
            .peer
            .recv_timeout(Duration::from_secs(3))
            .expect("SYN-ACK");
        if let Some(seg) = parse_tcp4(&p) {
            if seg.flags & (SYN | ACK) == SYN | ACK {
                assert!(wire::l4_checksum_ok(&p));
                break seg;
            }
        }
    };
    assert_eq!(synack.src, dst);
    assert_eq!(synack.dst, src);
    assert_eq!(synack.ack, isn + 1);
    let server_next = synack.seq.wrapping_add(1);
    s.peer.send(tcp4(src, dst, isn + 1, server_next, ACK, b""));
    (server_next, isn + 1)
}

#[test]
fn tcp_flow_goes_through_tor_by_hostname_with_uid_isolation() {
    let s = setup(true, true);
    ready(&s);
    let fake = resolve(&s, 7, "example.com");
    let src: SocketAddr = "10.111.0.2:40001".parse().unwrap();
    let dst = SocketAddr::new(fake.into(), 443);
    let (server_next, my_next) = handshake(&s, src, dst);
    assert!(wait_until(Duration::from_secs(3), || !s
        .tor
        .connects
        .lock()
        .unwrap()
        .is_empty()));
    {
        let c = s.tor.connects.lock().unwrap();
        // Resolución remota: Tor recibe el nombre, nunca una IP resuelta aquí.
        assert_eq!(c[0].0, TorTarget::Host("example.com".into(), 443));
        assert_eq!(c[0].1, IsolationKey::Uid(10_123));
    }
    assert_eq!(s.h.counters().flows_active, 1);

    // Datos de ida y vuelta (eco).
    s.peer
        .send(tcp4(src, dst, my_next, server_next, ACK | PSH, b"hola tor"));
    let mut echoed = Vec::new();
    assert!(wait_until(Duration::from_secs(3), || {
        while let Some(p) = s.peer.recv_timeout(Duration::from_millis(20)) {
            if let Some(seg) = parse_tcp4(&p) {
                echoed.extend_from_slice(&seg.payload);
            }
        }
        echoed == b"hola tor"
    }));
    assert!(s.h.stats().per_app_isolation);
    s.h.stop();
}

#[test]
fn unattributed_flows_share_a_token_and_disable_per_app_claim() {
    let s = setup(true, true);
    s.rec.uid.store(-1, Ordering::SeqCst);
    ready(&s);
    assert!(
        s.h.stats().per_app_isolation,
        "antes de fallar la atribución"
    );
    // IP literal (sin DNS virtual): Tor recibe la IP elegida por la app.
    let src: SocketAddr = "10.111.0.2:40002".parse().unwrap();
    let dst: SocketAddr = "93.184.216.34:80".parse().unwrap();
    handshake(&s, src, dst);
    assert!(wait_until(Duration::from_secs(3), || !s
        .tor
        .connects
        .lock()
        .unwrap()
        .is_empty()));
    {
        let c = s.tor.connects.lock().unwrap();
        assert_eq!(c[0].0, TorTarget::Ip(dst));
        assert_eq!(c[0].1, IsolationKey::Unattributed);
    }
    let st = s.h.stats();
    assert!(
        !st.per_app_isolation,
        "no se declara aislamiento por app si falla la atribución"
    );
    s.h.stop();
}

#[test]
fn isolation_disabled_uses_shared_group_and_never_asks_uid() {
    let s = setup(true, false);
    ready(&s);
    let fake = resolve(&s, 8, "example.org");
    handshake(
        &s,
        "10.111.0.2:40003".parse().unwrap(),
        SocketAddr::new(fake.into(), 443),
    );
    assert!(wait_until(Duration::from_secs(3), || !s
        .tor
        .connects
        .lock()
        .unwrap()
        .is_empty()));
    assert_eq!(s.tor.connects.lock().unwrap()[0].1, IsolationKey::Shared);
    assert_eq!(s.rec.uid_calls.load(Ordering::SeqCst), 0);
    assert!(!s.h.stats().per_app_isolation);
    s.h.stop();
}

#[test]
fn unknown_fake_ip_is_not_connected() {
    let s = setup(true, true);
    ready(&s);
    s.peer.send(tcp4(
        "10.111.0.2:40004".parse().unwrap(),
        "198.18.99.99:443".parse().unwrap(),
        1,
        0,
        SYN,
        b"",
    ));
    std::thread::sleep(Duration::from_millis(500));
    assert!(s.tor.connects.lock().unwrap().is_empty());
    s.h.stop();
}

#[test]
fn pluggable_transport_bridge_blocks_instead_of_connecting_without_it() {
    let rec = Recorder::new();
    let tor = Arc::new(FakeTor::default());
    tor.released.store(true, Ordering::SeqCst);
    let (io, peer) = MemoryIo::pair();
    let opts = StartOptions {
        gate: Arc::new(GenerationGate::new()),
        tor_factory: Arc::new(Factory(tor.clone())),
    };
    let cfg = tor_cfg(
        4,
        r#""obfs4 192.0.2.4:80 4352E58420E68F5E40BF7C74FADDCCD9D1349413 cert=abc iat-mode=0""#,
        true,
    );
    let h = start(io, &cfg, callbacks(&rec), opts).unwrap();
    assert!(rec.wait_cause(State::Blocked, "pt-unavailable", Duration::from_secs(2)));
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(
        tor.boots.load(Ordering::SeqCst),
        0,
        "no arranca Tor sin el transporte"
    );
    peer.send(dns_query(
        "10.111.0.2:5353",
        "10.111.0.53:53",
        1,
        "example.com",
        1,
    ));
    assert!(peer.recv_timeout(Duration::from_millis(300)).is_none());
    assert!(rec.states().iter().all(|(_, s, _)| *s == State::Blocked));
    h.stop();
}

fn start_with(
    tor: &Arc<FakeTor>,
    rec: &Arc<Recorder>,
    bridges: &str,
) -> (EngineHandle, MemoryPeer) {
    let (io, peer) = MemoryIo::pair();
    let opts = StartOptions {
        gate: Arc::new(GenerationGate::new()),
        tor_factory: Arc::new(Factory(tor.clone())),
    };
    (
        start(io, &tor_cfg(5, bridges, true), callbacks(rec), opts).unwrap(),
        peer,
    )
}

#[test]
fn with_bridges_a_failed_probe_is_retried_on_the_same_client() {
    let rec = Recorder::new();
    let tor = Arc::new(FakeTor::default());
    tor.released.store(true, Ordering::SeqCst);
    tor.verify_failures.store(2, Ordering::SeqCst);
    let (h, _peer) = start_with(
        &tor,
        &rec,
        r#""192.0.2.3:443 4352E58420E68F5E40BF7C74FADDCCD9D1349413""#,
    );
    assert!(
        rec.wait_state(State::ReadyTor, Duration::from_secs(15))
            .is_some(),
        "{:?}",
        rec.states()
    );
    assert_eq!(
        tor.verified.lock().unwrap().len(),
        3,
        "dos fallos y un acierto"
    );
    assert_eq!(
        tor.boots.load(Ordering::SeqCst),
        1,
        "sin rehacer el cliente"
    );
    assert!(rec
        .states()
        .iter()
        .all(|(_, s, c)| *s != State::Blocked || !c.starts_with("verify")));
    h.stop();
}

#[test]
fn without_bridges_one_failed_probe_blocks() {
    let rec = Recorder::new();
    let tor = Arc::new(FakeTor::default());
    tor.released.store(true, Ordering::SeqCst);
    tor.verify_failures.store(1, Ordering::SeqCst);
    let (h, _peer) = start_with(&tor, &rec, "");
    assert!(rec.wait_cause(State::Blocked, "verify-failed", Duration::from_secs(5)));
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(tor.verified.lock().unwrap().len(), 1);
    assert!(rec.states().iter().all(|(_, s, _)| *s != State::ReadyTor));
    h.stop();
}

#[test]
fn network_change_blocks_then_reverifies() {
    let s = setup(true, true);
    ready(&s);
    let before = s.rec.states().len();
    s.h.network_changed();
    assert!(s
        .rec
        .wait_cause(State::Blocked, "network-changed", Duration::from_secs(2)));
    assert!(wait_until(Duration::from_secs(3), || {
        s.rec.states()[before..]
            .iter()
            .any(|(_, st, _)| *st == State::ReadyTor)
    }));
    let tail: Vec<State> = s.rec.states()[before..]
        .iter()
        .map(|(_, st, _)| *st)
        .collect();
    let pos = |st: State| tail.iter().position(|x| *x == st).unwrap();
    assert!(pos(State::Blocked) < pos(State::Connecting));
    assert!(pos(State::Connecting) < pos(State::Verifying));
    assert!(pos(State::Verifying) < pos(State::ReadyTor));
    assert_eq!(s.tor.verified.lock().unwrap().len(), 2);
    s.h.stop();
}

/// Callbacks que, como podría hacer el servicio Java, consultan `stats()`
/// desde dentro de `onState`.
struct Reentrant {
    rec: Arc<Recorder>,
    handle: Arc<Mutex<Option<EngineHandle>>>,
    seen: Arc<Mutex<Vec<String>>>,
}

impl unboundnet::Callbacks for Reentrant {
    fn protect(&self, fd: std::os::fd::RawFd) -> bool {
        unboundnet::Callbacks::protect(&Cb(self.rec.clone()), fd)
    }

    fn owner_uid(&self, p: u8, s: SocketAddr, d: SocketAddr) -> i32 {
        unboundnet::Callbacks::owner_uid(&Cb(self.rec.clone()), p, s, d)
    }

    fn on_state(&self, generation: u64, state: State, cause: &str) {
        unboundnet::Callbacks::on_state(&Cb(self.rec.clone()), generation, state, cause);
        if let Some(h) = self.handle.lock().unwrap().as_ref() {
            self.seen.lock().unwrap().push(h.stats_json());
        }
    }
}

#[test]
fn stats_from_inside_on_state_does_not_deadlock() {
    let rec = Recorder::new();
    let tor = Arc::new(FakeTor::default());
    let handle = Arc::new(Mutex::new(None));
    let seen = Arc::new(Mutex::new(Vec::new()));
    let cb = Arc::new(Reentrant {
        rec: rec.clone(),
        handle: handle.clone(),
        seen: seen.clone(),
    });
    let (io, _peer) = MemoryIo::pair();
    let opts = StartOptions {
        gate: Arc::new(GenerationGate::new()),
        tor_factory: Arc::new(Factory(tor.clone())),
    };
    let h = start(io, &tor_cfg(5, "", true), cb, opts).unwrap();
    *handle.lock().unwrap() = Some(h);
    tor.released.store(true, Ordering::SeqCst);
    assert!(
        rec.wait_state(State::ReadyTor, Duration::from_secs(5))
            .is_some(),
        "{:?}",
        rec.states()
    );
    assert!(wait_until(Duration::from_secs(2), || seen
        .lock()
        .unwrap()
        .iter()
        .any(
            |s| s.contains(r#""state":"READY_TOR""#) && s.contains(r#""last_cause":"verified""#)
        )));
    let h = handle.lock().unwrap().take().unwrap();
    h.stop();
}

/// Arranque que no termina en 1 s (el mínimo de `timeouts.bootstrap_s`).
fn start_stuck(tor: &Arc<FakeTor>, rec: &Arc<Recorder>) -> EngineHandle {
    let (io, _peer) = MemoryIo::pair();
    let cfg = tor_cfg(7, "", true).replace(r#""bootstrap_s":30"#, r#""bootstrap_s":1"#);
    let opts = StartOptions {
        gate: Arc::new(GenerationGate::new()),
        tor_factory: Arc::new(Factory(tor.clone())),
    };
    start(io, &cfg, callbacks(rec), opts).unwrap()
}

#[test]
fn a_stuck_bootstrap_blocks_with_bootstrap_timeout() {
    let rec = Recorder::new();
    let tor = Arc::new(FakeTor::default());
    let h = start_stuck(&tor, &rec);
    assert!(
        rec.wait_cause(State::Blocked, "bootstrap-timeout", Duration::from_secs(5)),
        "{:?}",
        rec.states()
    );
    assert!(rec.states().iter().all(|(_, s, _)| *s != State::ReadyTor));
    h.stop();
}

#[test]
fn a_skewed_clock_is_reported_instead_of_the_timeout() {
    let rec = Recorder::new();
    let tor = Arc::new(FakeTor::default());
    *tor.blockage.lock().unwrap() = Some("tor-clock");
    let h = start_stuck(&tor, &rec);
    assert!(
        rec.wait_cause(State::Blocked, "tor-clock", Duration::from_secs(5)),
        "{:?}",
        rec.states()
    );
    assert!(rec
        .states()
        .iter()
        .all(|(_, s, c)| *s != State::ReadyTor && c != "bootstrap-timeout"));
    h.stop();
}

/// El túnel elige sus direcciones al azar en cada proceso (`TunAddresses`):
/// el DNS virtual responde en las que diga la configuración, en las dos
/// familias, y no en las de referencia.
#[test]
fn virtual_dns_follows_the_configured_addresses() {
    let rec = Recorder::new();
    let tor = Arc::new(FakeTor::default());
    tor.released.store(true, Ordering::SeqCst);
    let (io, peer) = MemoryIo::pair();
    let cfg = tor_cfg(3, "", true).replace(
        tun_json(),
        r#"{"ipv4":"10.200.7.2","ipv6":"fd3a:9c:e1f0::2","dns_v4":"10.200.7.53","dns_v6":"fd3a:9c:e1f0::53"}"#,
    );
    let opts = StartOptions {
        gate: Arc::new(GenerationGate::new()),
        tor_factory: Arc::new(Factory(tor.clone())),
    };
    let h = start(io, &cfg, callbacks(&rec), opts).unwrap();
    assert!(rec
        .wait_state(State::ReadyTor, Duration::from_secs(5))
        .is_some());

    // Las de referencia ya no son el resolvedor: la consulta no tiene respuesta.
    peer.send(dns_query(
        "10.200.7.2:5353",
        "10.111.0.53:53",
        1,
        "example.com",
        dns::TYPE_A,
    ));
    assert!(peer.recv_timeout(Duration::from_millis(500)).is_none());

    for (src, dns_addr) in [
        ("10.200.7.2:5353", "10.200.7.53:53"),
        ("[fd3a:9c:e1f0::2]:5353", "[fd3a:9c:e1f0::53]:53"),
    ] {
        peer.send(dns_query(src, dns_addr, 2, "example.com", dns::TYPE_A));
        let resp = peer
            .recv_timeout(Duration::from_secs(2))
            .unwrap_or_else(|| panic!("sin respuesta de {dns_addr}"));
        let v = wire::parse_udp(&resp).unwrap();
        assert_eq!(v.src, dns_addr.parse::<SocketAddr>().unwrap());
        assert_eq!(v.dst, src.parse::<SocketAddr>().unwrap());
        assert_eq!(
            a_record(v.payload).expect("registro A").octets()[0..2],
            [198, 18]
        );
    }
    h.stop();
}
