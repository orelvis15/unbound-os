//! WireGuard de extremo a extremo en el anfitrión, sin root: el motor habla
//! con un par gotatun en proceso sobre UDP de loopback. El par descifra,
//! responde DNS como 10.66.0.1 y hace eco UDP en el puerto 9999.

mod common;

use std::net::{SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use bytes::BytesMut;
use common::*;
use gotatun::noise::index_table::IndexTable;
use gotatun::noise::rate_limiter::RateLimiter;
use gotatun::noise::{Tunn, TunnResult};
use gotatun::packet::{Packet, WgKind};
use gotatun::x25519::{PublicKey, StaticSecret};
use unboundnet::{
    dns, keys, start, wire, EngineHandle, GenerationGate, MemoryIo, MemoryPeer, StartOptions, State,
};

const ECHO_PORT: u16 = 9999;

/// Par WireGuard de prueba.
struct TestPeer {
    addr: SocketAddr,
    public_b64: String,
    seen: Arc<Mutex<Vec<Vec<u8>>>>,
    first_datagram: Arc<Mutex<Option<Instant>>>,
    datagrams: Arc<AtomicUsize>,
    answer_dns: Arc<AtomicBool>,
    /// Descarta todo lo que le llega, como un bloqueo hacia el servidor.
    mute: Arc<AtomicBool>,
    /// Sigue enviando datos al cliente cada 200 ms (retransmisiones de
    /// flujos abiertos), como en un bloqueo en un solo sentido.
    chatter: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

fn to_vec(kind: WgKind) -> Vec<u8> {
    let p: Packet = kind.into();
    p.as_ref().to_vec()
}

impl TestPeer {
    fn spawn(client_public_b64: &str) -> TestPeer {
        let (secret_b64, public_b64) = keys::generate_keypair().unwrap();
        let mut secret = [0u8; 32];
        secret.copy_from_slice(&STANDARD.decode(secret_b64.as_str()).unwrap());
        let mut client_pub = [0u8; 32];
        client_pub.copy_from_slice(&STANDARD.decode(client_public_b64).unwrap());

        let sock = UdpSocket::bind("127.0.0.1:0").unwrap();
        sock.set_read_timeout(Some(Duration::from_millis(50)))
            .unwrap();
        let addr = sock.local_addr().unwrap();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let first_datagram = Arc::new(Mutex::new(None));
        let datagrams = Arc::new(AtomicUsize::new(0));
        let answer_dns = Arc::new(AtomicBool::new(true));
        let mute = Arc::new(AtomicBool::new(false));
        let chatter = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));

        let thread = {
            let (seen, first, count, answer, mute_in, chatter_out, stop) = (
                seen.clone(),
                first_datagram.clone(),
                datagrams.clone(),
                answer_dns.clone(),
                mute.clone(),
                chatter.clone(),
                stop.clone(),
            );
            std::thread::spawn(move || {
                let secret = StaticSecret::from(secret);
                let ours = PublicKey::from(&secret);
                let mut tunn = Tunn::new(
                    secret,
                    PublicKey::from(client_pub),
                    None,
                    None,
                    IndexTable::from_os_rng(),
                    Arc::new(RateLimiter::new(&ours, 1000)),
                );
                let mut client: Option<SocketAddr> = None;
                let mut last_tick = Instant::now();
                let mut last_chatter = Instant::now();
                let mut buf = vec![0u8; 65535];
                while !stop.load(Ordering::SeqCst) {
                    if last_tick.elapsed() > Duration::from_millis(250) {
                        last_tick = Instant::now();
                        if let (Ok(Some(p)), Some(c)) = (tunn.update_timers(), client) {
                            let _ = sock.send_to(&to_vec(p), c);
                        }
                    }
                    if let (true, Some(c)) = (chatter_out.load(Ordering::SeqCst), client) {
                        if last_chatter.elapsed() > Duration::from_millis(200) {
                            last_chatter = Instant::now();
                            let data = wire::build_udp(
                                "203.0.113.7:9999".parse().unwrap(),
                                "10.66.0.2:5555".parse().unwrap(),
                                b"retransmision",
                            )
                            .unwrap();
                            let pkt = Packet::from_bytes(BytesMut::from(&data[..]));
                            if let Some(k) = tunn.handle_outgoing_packet(pkt, || 1420) {
                                let _ = sock.send_to(&to_vec(k), c);
                            }
                        }
                    }
                    let Ok((n, from)) = sock.recv_from(&mut buf) else {
                        continue;
                    };
                    if mute_in.load(Ordering::SeqCst) {
                        continue;
                    }
                    first.lock().unwrap().get_or_insert_with(Instant::now);
                    count.fetch_add(1, Ordering::SeqCst);
                    client = Some(from);
                    let Ok(kind) = Packet::from_bytes(BytesMut::from(&buf[..n])).try_into_wg()
                    else {
                        continue;
                    };
                    match tunn.handle_incoming_packet(kind) {
                        TunnResult::WriteToNetwork(p) => {
                            let _ = sock.send_to(&to_vec(p), from);
                        }
                        TunnResult::WriteToTunnel(p) => {
                            if p.is_empty() {
                                continue;
                            }
                            let ip = p.as_ref().to_vec();
                            seen.lock().unwrap().push(ip.clone());
                            if let Some(reply) = respond(&ip, answer.load(Ordering::SeqCst)) {
                                let pkt = Packet::from_bytes(BytesMut::from(&reply[..]));
                                if let Some(k) = tunn.handle_outgoing_packet(pkt, || 1420) {
                                    let _ = sock.send_to(&to_vec(k), from);
                                }
                            }
                        }
                        _ => {}
                    }
                    let queued: Vec<Vec<u8>> =
                        tunn.get_queued_packets(|| 1420).map(to_vec).collect();
                    for q in queued {
                        let _ = sock.send_to(&q, from);
                    }
                }
            })
        };
        TestPeer {
            addr,
            public_b64,
            seen,
            first_datagram,
            datagrams,
            answer_dns,
            mute,
            chatter,
            stop,
            thread: Some(thread),
        }
    }

    /// Consultas DNS al servidor del túnel vistas hasta ahora (sondas).
    fn dns_queries(&self) -> usize {
        self.seen()
            .iter()
            .filter(|p| wire::parse_udp(p).is_some_and(|u| u.dst.port() == 53))
            .count()
    }

    fn seen(&self) -> Vec<Vec<u8>> {
        self.seen.lock().unwrap().clone()
    }

    fn seen_payload(&self, needle: &[u8]) -> bool {
        self.seen()
            .iter()
            .any(|p| wire::parse_udp(p).is_some_and(|u| u.payload == needle))
    }
}

impl Drop for TestPeer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// Servicios del lado del servidor: DNS en 10.66.0.1:53 y eco UDP.
fn respond(ip: &[u8], answer_dns: bool) -> Option<Vec<u8>> {
    let u = wire::parse_udp(ip)?;
    if u.dst == "10.66.0.1:53".parse::<SocketAddr>().unwrap() {
        if !answer_dns {
            return None;
        }
        let q = dns::parse_question(u.payload).ok()?;
        let resp = dns::build_response(
            u.payload,
            Some(&q),
            dns::RCODE_NOERROR,
            Some("93.184.216.34".parse().unwrap()),
        )?;
        return wire::build_udp(u.dst, u.src, &resp);
    }
    if u.dst.port() == ECHO_PORT {
        return wire::build_udp(u.dst, u.src, u.payload);
    }
    None
}

struct Client {
    rec: Arc<Recorder>,
    peer: MemoryPeer,
    h: EngineHandle,
}

fn vpn_cfg(
    generation: u64,
    private_b64: &str,
    server: &TestPeer,
    endpoint: SocketAddr,
    verify_s: u64,
) -> String {
    format!(
        r#"{{"generation":{generation},"mode":"VPN","mtu":1280,"tun":{},
        "wireguard":{{"private_key":"{private_b64}","addresses":["10.66.0.2/32"],"dns":["10.66.0.1"],
          "peers":[{{"public_key":"{}","preshared_key":null,"endpoint":"{endpoint}",
            "allowed_ips":["0.0.0.0/0","::/0"],"persistent_keepalive":0}}],
          "verify_dns_name":"example.com"}},
        "timeouts":{{"handshake_s":3,"verify_s":{verify_s}}}}}"#,
        tun_json(),
        server.public_b64
    )
}

/// Como `vpn_cfg`, con los plazos de la vigilancia en READY_VPN.
fn vpn_cfg_live(
    generation: u64,
    private_b64: &str,
    server: &TestPeer,
    silence_s: u64,
    liveness_s: u64,
    probe_s: u64,
) -> String {
    let base = vpn_cfg(generation, private_b64, server, server.addr, 5);
    let old = r#""verify_s":5}"#;
    assert!(base.contains(old));
    base.replace(
        old,
        &format!(
            r#""verify_s":5,"silence_s":{silence_s},"liveness_s":{liveness_s},"liveness_probe_s":{probe_s}}}"#
        ),
    )
}

/// Tráfico de una app hacia el eco del servidor cada 200 ms mientras dure.
fn app_traffic(c: &Client, until: Instant) {
    while Instant::now() < until {
        c.peer
            .send(udp("10.111.0.2:5555", "203.0.113.7:9999", b"app"));
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// Tráfico de una app cada 200 ms hasta que el motor pase a BLOCKED con
/// `cause` (devuelve cuánto tardó desde `from`) o se agote `max`.
fn traffic_until_blocked(
    c: &Client,
    cause: &str,
    from: Instant,
    max: Duration,
) -> Option<Duration> {
    while from.elapsed() < max {
        let blocked = c
            .rec
            .states()
            .iter()
            .any(|(_, st, cs)| *st == State::Blocked && cs == cause);
        if blocked {
            return Some(from.elapsed());
        }
        c.peer
            .send(udp("10.111.0.2:5555", "203.0.113.7:9999", b"app"));
        std::thread::sleep(Duration::from_millis(200));
    }
    None
}

fn client_keys() -> (String, String) {
    let (s, p) = keys::generate_keypair().unwrap();
    (s.to_string(), p)
}

fn start_client(cfg: &str, gate: Arc<GenerationGate>) -> Client {
    let rec = Recorder::new();
    let (io, peer) = MemoryIo::pair();
    let opts = StartOptions {
        gate,
        ..StartOptions::default()
    };
    let h = start(io, cfg, callbacks(&rec), opts).unwrap();
    Client { rec, peer, h }
}

#[test]
fn handshake_dns_verification_and_bidirectional_forwarding() {
    let (cs, cp) = client_keys();
    let server = TestPeer::spawn(&cp);
    let c = start_client(
        &vpn_cfg(11, &cs, &server, server.addr, 5),
        Arc::new(GenerationGate::new()),
    );
    assert!(
        c.rec
            .wait_state(State::ReadyVpn, Duration::from_secs(8))
            .is_some(),
        "{:?}",
        c.rec.states()
    );

    // Orden de estados: BLOCKED? → CONNECTING → VERIFYING → READY_VPN.
    let seq = c.rec.state_seq();
    let pos = |st: State| seq.iter().position(|x| *x == st).unwrap();
    assert!(pos(State::Connecting) < pos(State::Verifying));
    assert!(pos(State::Verifying) < pos(State::ReadyVpn));
    assert!(c.rec.states().iter().all(|(g, _, _)| *g == 11));

    // protect() antes del primer datagrama.
    let protect_at = c.rec.protects.lock().unwrap()[0].1;
    let first = server.first_datagram.lock().unwrap().unwrap();
    assert!(protect_at <= first, "protect debe preceder al primer envío");

    // La sonda fue una consulta DNS real desde la dirección WireGuard.
    let probe = server
        .seen()
        .into_iter()
        .find_map(|p| {
            let u = wire::parse_udp(&p)?;
            (u.dst.port() == 53).then(|| (u.src, u.dst, u.payload.to_vec()))
        })
        .expect("sonda DNS");
    assert_eq!(probe.0.ip().to_string(), "10.66.0.2");
    assert_eq!(probe.1, "10.66.0.1:53".parse::<SocketAddr>().unwrap());
    assert_eq!(dns::parse_question(&probe.2).unwrap().name, "example.com");
    assert!(
        c.peer.drain_for(Duration::from_millis(100)).is_empty(),
        "la sonda no llega a las apps"
    );

    // App → túnel: origen traducido a la dirección WireGuard.
    c.peer
        .send(udp("10.111.0.2:5555", "203.0.113.7:9999", b"ping-wg"));
    let back = c.peer.recv_timeout(Duration::from_secs(3)).expect("eco");
    assert!(server.seen().iter().any(|p| {
        wire::parse_udp(p)
            .is_some_and(|u| u.payload == b"ping-wg" && u.src.ip().to_string() == "10.66.0.2")
            && wire::l4_checksum_ok(p)
            && wire::ipv4_header_ok(p)
    }));
    // Túnel → app: destino traducido a la dirección TUN.
    let u = wire::parse_udp(&back).unwrap();
    assert_eq!(u.payload, b"ping-wg");
    assert_eq!(u.src, "203.0.113.7:9999".parse::<SocketAddr>().unwrap());
    assert_eq!(u.dst, "10.111.0.2:5555".parse::<SocketAddr>().unwrap());
    assert!(wire::l4_checksum_ok(&back) && wire::ipv4_header_ok(&back));

    // DNS de las apps al resolvedor virtual → DNS del túnel → respuesta
    // presentada como si viniera del resolvedor virtual.
    c.peer.send(dns_query(
        "10.111.0.2:5353",
        "10.111.0.53:53",
        0x7777,
        "example.net",
        dns::TYPE_A,
    ));
    let r = c
        .peer
        .recv_timeout(Duration::from_secs(3))
        .expect("respuesta DNS");
    let u = wire::parse_udp(&r).unwrap();
    assert_eq!(u.src, "10.111.0.53:53".parse::<SocketAddr>().unwrap());
    assert!(dns::is_valid_answer(
        u.payload,
        0x7777,
        "example.net",
        dns::TYPE_A
    ));
    assert!(wire::l4_checksum_ok(&r));

    // Sin dirección IPv6 en WireGuard: IPv6 se descarta. ICMP también.
    let before = c.h.counters();
    c.peer
        .send(udp("[fd75:6e62:6f75::2]:5555", "[2001:db8::7]:9999", b"v6"));
    c.peer
        .send(icmp_echo(TUN_V4, "203.0.113.7".parse().unwrap()));
    assert!(wait_until(Duration::from_secs(2), || {
        let a = c.h.counters();
        a.dropped_by_policy == before.dropped_by_policy + 1
            && a.dropped_icmp == before.dropped_icmp + 1
    }));
    std::thread::sleep(Duration::from_millis(200));
    assert!(!server.seen_payload(b"v6"));
    c.h.stop();
}

#[test]
fn no_app_packet_enters_the_tunnel_before_ready() {
    let (cs, cp) = client_keys();
    let server = TestPeer::spawn(&cp);
    server.answer_dns.store(false, Ordering::SeqCst);
    let c = start_client(
        &vpn_cfg(12, &cs, &server, server.addr, 3),
        Arc::new(GenerationGate::new()),
    );
    assert!(c
        .rec
        .wait_state(State::Verifying, Duration::from_secs(5))
        .is_some());
    // Handshake hecho, verificación pendiente: la app intenta salir.
    c.peer.send(udp(
        "10.111.0.2:5555",
        "203.0.113.7:9999",
        b"leak-before-ready",
    ));
    c.peer.send(dns_query(
        "10.111.0.2:5353",
        "10.111.0.53:53",
        1,
        "example.org",
        dns::TYPE_A,
    ));
    assert!(c
        .rec
        .wait_cause(State::Blocked, "verify-timeout", Duration::from_secs(6)));
    c.peer.send(udp(
        "10.111.0.2:5555",
        "203.0.113.7:9999",
        b"leak-after-failure",
    ));
    std::thread::sleep(Duration::from_millis(300));
    assert!(!server.seen_payload(b"leak-before-ready"));
    assert!(!server.seen_payload(b"leak-after-failure"));
    // Todo lo que vio el par fueron sondas del motor hacia 10.66.0.1:53.
    for p in server.seen() {
        let u = wire::parse_udp(&p).unwrap();
        assert_eq!(u.dst, "10.66.0.1:53".parse::<SocketAddr>().unwrap());
        assert_eq!(u.src.ip().to_string(), "10.66.0.2");
        assert_eq!(dns::parse_question(u.payload).unwrap().name, "example.com");
    }
    assert!(!c.rec.state_seq().contains(&State::ReadyVpn));
    assert!(c.peer.drain_for(Duration::from_millis(100)).is_empty());
    // Dos UDP de aplicación (contados por clase) y una consulta DNS.
    let k = c.h.counters();
    assert!(k.dropped_udp >= 2 && k.dropped_by_policy >= 1, "{k:?}");
    c.h.stop();
}

#[test]
fn protect_failure_closes_socket_without_sending() {
    let (cs, cp) = client_keys();
    let server = TestPeer::spawn(&cp);
    let rec = Recorder::new();
    rec.protect_ok.store(false, Ordering::SeqCst);
    let (io, _peer) = MemoryIo::pair();
    let opts = StartOptions {
        gate: Arc::new(GenerationGate::new()),
        ..StartOptions::default()
    };
    let h = start(
        io,
        &vpn_cfg(13, &cs, &server, server.addr, 3),
        callbacks(&rec),
        opts,
    )
    .unwrap();
    assert!(rec.wait_cause(State::Blocked, "protect-failed", Duration::from_secs(3)));
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(
        server.datagrams.load(Ordering::SeqCst),
        0,
        "nada salió sin protect"
    );
    assert_eq!(h.counters().protect_failures, 1);
    assert!(!rec.state_seq().contains(&State::Verifying));
    h.stop();
}

#[test]
fn handshake_timeout_reports_blocked() {
    let (cs, cp) = client_keys();
    let server = TestPeer::spawn(&cp);
    // Extremo mudo: recibe y no contesta.
    let mute = UdpSocket::bind("127.0.0.1:0").unwrap();
    let c = start_client(
        &vpn_cfg(14, &cs, &server, mute.local_addr().unwrap(), 3),
        Arc::new(GenerationGate::new()),
    );
    assert!(c
        .rec
        .wait_cause(State::Blocked, "handshake-timeout", Duration::from_secs(6)));
    let mut buf = [0u8; 2048];
    mute.set_read_timeout(Some(Duration::from_millis(200)))
        .unwrap();
    assert!(mute.recv_from(&mut buf).is_ok(), "se envió el handshake");
    assert!(!c.rec.state_seq().contains(&State::Verifying));
    c.h.stop();
}

/// NET-08: una verificación tardía de una generación sustituida no activa
/// READY.
#[test]
fn late_verification_from_superseded_generation_is_ignored() {
    let gate = Arc::new(GenerationGate::new());
    let (cs, cp) = client_keys();
    let server = TestPeer::spawn(&cp);
    server.answer_dns.store(false, Ordering::SeqCst);
    let old = start_client(&vpn_cfg(20, &cs, &server, server.addr, 10), gate.clone());
    assert!(old
        .rec
        .wait_state(State::Verifying, Duration::from_secs(5))
        .is_some());

    // El usuario cambia de modo: nueva generación.
    let newer = start_client(r#"{"generation":21,"mode":"BLOCK"}"#, gate.clone());
    assert!(newer
        .rec
        .wait_cause(State::Blocked, "mode-block", Duration::from_secs(2)));
    // Ahora llega la confirmación del túnel antiguo.
    server.answer_dns.store(true, Ordering::SeqCst);
    assert!(
        old.rec
            .wait_cause(State::Blocked, "superseded", Duration::from_secs(6)),
        "{:?}",
        old.rec.states()
    );
    assert!(!old.rec.state_seq().contains(&State::ReadyVpn));
    old.peer.send(udp(
        "10.111.0.2:5555",
        "203.0.113.7:9999",
        b"after-superseded",
    ));
    std::thread::sleep(Duration::from_millis(300));
    assert!(!server.seen_payload(b"after-superseded"));
    old.h.stop();
    newer.h.stop();
}

#[test]
fn network_change_recreates_and_reprotects_socket() {
    let (cs, cp) = client_keys();
    let server = TestPeer::spawn(&cp);
    let c = start_client(
        &vpn_cfg(30, &cs, &server, server.addr, 5),
        Arc::new(GenerationGate::new()),
    );
    assert!(c
        .rec
        .wait_state(State::ReadyVpn, Duration::from_secs(8))
        .is_some());
    let before = c.rec.states().len();
    c.h.network_changed();
    assert!(c
        .rec
        .wait_cause(State::Blocked, "network-changed", Duration::from_secs(2)));
    assert!(wait_until(Duration::from_secs(8), || {
        c.rec.states()[before..]
            .iter()
            .any(|(_, s, _)| *s == State::ReadyVpn)
    }));
    let protects = c.rec.protects.lock().unwrap().clone();
    assert_eq!(protects.len(), 2, "un socket nuevo y protegido");
    // Sigue funcionando tras el cambio.
    c.peer
        .send(udp("10.111.0.2:5555", "203.0.113.7:9999", b"after-change"));
    let back = c
        .peer
        .recv_timeout(Duration::from_secs(3))
        .expect("eco tras el cambio");
    assert_eq!(wire::parse_udp(&back).unwrap().payload, b"after-change");
    c.h.stop();
}

/// NET-05: el servidor deja de recibir y de contestar (bloqueo en los dos
/// sentidos). Con tráfico de las apps, la vigilancia sale de READY_VPN con
/// `wg-no-reply` en `silence` + `liveness_probe`, sin esperar a que caduque
/// la sesión de WireGuard (90 s de handshakes como mínimo).
#[test]
fn silent_server_leaves_ready_with_no_reply() {
    let (cs, cp) = client_keys();
    let server = TestPeer::spawn(&cp);
    let c = start_client(
        &vpn_cfg_live(21, &cs, &server, 1, 30, 2),
        Arc::new(GenerationGate::new()),
    );
    assert!(c
        .rec
        .wait_state(State::ReadyVpn, Duration::from_secs(8))
        .is_some());
    // Con el servidor contestando, el tráfico no dispara nada.
    app_traffic(&c, Instant::now() + Duration::from_secs(3));
    assert_eq!(c.rec.state_seq().last(), Some(&State::ReadyVpn));

    server.mute.store(true, Ordering::SeqCst);
    let cut = Instant::now();
    let took = traffic_until_blocked(&c, "wg-no-reply", cut, Duration::from_secs(10));
    // silence (1 s) + liveness_probe (2 s) + pasos de 1 s, con holgura.
    assert!(
        took.is_some_and(|t| t <= Duration::from_secs(7)),
        "{took:?} {:?}",
        c.rec.states()
    );
    c.h.stop();
}

/// NET-05: bloqueo en un solo sentido, como el del ensayo en el emulador:
/// lo del cliente no llega, pero el servidor sigue enviando. Cada paquete
/// recibido reinicia la señal «envié y no recibí»; la regla de la edad de
/// la última prueba de vida (`liveness`) lo detecta.
#[test]
fn one_way_block_leaves_ready_with_no_reply() {
    let (cs, cp) = client_keys();
    let server = TestPeer::spawn(&cp);
    let c = start_client(
        &vpn_cfg_live(22, &cs, &server, 1, 4, 2),
        Arc::new(GenerationGate::new()),
    );
    assert!(c
        .rec
        .wait_state(State::ReadyVpn, Duration::from_secs(8))
        .is_some());
    server.chatter.store(true, Ordering::SeqCst);
    std::thread::sleep(Duration::from_millis(500));
    server.mute.store(true, Ordering::SeqCst);
    let cut = Instant::now();
    let took = traffic_until_blocked(&c, "wg-no-reply", cut, Duration::from_secs(12));
    // Con lo que sigue llegando, la regla de silencio (1 s + 2 s de sonda)
    // no salta: la detección es de la regla de la edad, liveness (4 s
    // desde la última prueba) + liveness_probe (2 s) + pasos de 1 s.
    assert!(
        took.is_some_and(|t| t >= Duration::from_millis(3500) && t <= Duration::from_secs(10)),
        "{took:?} {:?}",
        c.rec.states()
    );
    c.h.stop();
}

/// Sin falsos positivos: con tráfico continuo y el servidor contestando,
/// las sondas de vida se contestan y el túnel sigue en READY_VPN; sin
/// tráfico de las apps no se sondea.
#[test]
fn healthy_tunnel_stays_ready_and_idle_one_sends_no_probes() {
    let (cs, cp) = client_keys();
    let server = TestPeer::spawn(&cp);
    let c = start_client(
        &vpn_cfg_live(23, &cs, &server, 1, 1, 2),
        Arc::new(GenerationGate::new()),
    );
    assert!(c
        .rec
        .wait_state(State::ReadyVpn, Duration::from_secs(8))
        .is_some());
    let after_verify = server.dns_queries();
    app_traffic(&c, Instant::now() + Duration::from_secs(6));
    assert_eq!(
        c.rec.state_seq().last(),
        Some(&State::ReadyVpn),
        "{:?}",
        c.rec.states()
    );
    assert!(!c.rec.state_seq().contains(&State::Blocked));
    let with_traffic = server.dns_queries();
    assert!(
        with_traffic >= after_verify + 3,
        "sondas de vida contestadas: {}",
        with_traffic - after_verify
    );
    // Las respuestas a las sondas no llegan a las apps (solo el eco).
    assert!(c
        .peer
        .drain_for(Duration::from_millis(300))
        .iter()
        .all(|p| wire::parse_udp(p).is_some_and(|u| u.src.port() == ECHO_PORT)));
    // Inactivo: ninguna sonda más.
    std::thread::sleep(Duration::from_secs(4));
    assert_eq!(server.dns_queries(), with_traffic);
    assert_eq!(c.rec.state_seq().last(), Some(&State::ReadyVpn));
    c.h.stop();
}
