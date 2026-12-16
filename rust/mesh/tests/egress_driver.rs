// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
//! Conductor de la salida por la malla con sockets reales: dos teléfonos en
//! memoria unidos por un enlace, y un «relé» de eco local detrás de la pasarela.
#![cfg(unix)]

use std::io::{Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::sync::mpsc;
use std::sync::{Arc, Mutex, Weak};
use std::thread;
use std::time::{Duration, Instant};

use unbound_mesh::crypto::{OsRandom, X25519KeyPair};
use unbound_mesh::egress::driver::{Driver, Host};
use unbound_mesh::egress::{Egress, Share, code};
use unbound_mesh::util::SystemClock;

type Relay = Box<dyn Fn(OwnedFd, SocketAddr) -> u8 + Send + Sync>;

/// Un lado del enlace: entrega las tramas al otro teléfono.
struct Wire {
    peer: Mutex<Weak<Driver>>,
    /// Nombre del enlace en el otro teléfono.
    peer_link: &'static str,
    relay: Relay,
}

impl Host for Wire {
    fn send(&self, _link: &str, frame: Vec<u8>) {
        let peer = self.peer.lock().unwrap().upgrade();
        if let Some(p) = peer {
            assert!(p.on_frame(self.peer_link, &frame));
        }
    }
    fn relay(&self, fd: OwnedFd, target: SocketAddr) -> u8 {
        (self.relay)(fd, target)
    }
}

/// Copia entre el socket de la pasarela y una conexión TCP real.
fn bridge(fd: OwnedFd, target: SocketAddr) -> u8 {
    let Ok(tcp) = TcpStream::connect(target) else {
        return code::UNREACHABLE;
    };
    let local = UnixStream::from(fd);
    let (mut lr, mut lw) = (local.try_clone().unwrap(), local);
    let (mut tr, mut tw) = (tcp.try_clone().unwrap(), tcp);
    thread::spawn(move || {
        let _ = std::io::copy(&mut lr, &mut tw);
        let _ = tw.shutdown(Shutdown::Write);
    });
    thread::spawn(move || {
        let _ = std::io::copy(&mut tr, &mut lw);
        let _ = lw.shutdown(Shutdown::Write);
    });
    code::OK
}

fn echo_server() -> SocketAddr {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap();
    thread::spawn(move || {
        for s in l.incoming().flatten() {
            thread::spawn(move || {
                let (mut r, mut w) = (s.try_clone().unwrap(), s);
                let _ = std::io::copy(&mut r, &mut w);
                let _ = w.shutdown(Shutdown::Write);
            });
        }
    });
    addr
}

struct Pair {
    client: Arc<Driver>,
    gateway: Arc<Driver>,
}

fn pair_with(relay: Relay, share: Share) -> Pair {
    let ck = X25519KeyPair::generate(&OsRandom);
    let gk = X25519KeyPair::generate(&OsRandom);
    let (cpub, gpub) = (ck.public_key(), gk.public_key());
    let cwire = Arc::new(Wire {
        peer: Mutex::new(Weak::new()),
        peer_link: "from-client",
        relay: Box::new(|_, _| code::DENIED),
    });
    let gwire = Arc::new(Wire {
        peer: Mutex::new(Weak::new()),
        peer_link: "from-gateway",
        relay,
    });
    let client = Arc::new(Driver::new(
        Egress::new(ck, Arc::new(OsRandom), Box::new(move || vec![gpub])),
        cwire.clone(),
        Arc::new(SystemClock),
    ));
    let gateway = Arc::new(Driver::new(
        Egress::new(gk, Arc::new(OsRandom), Box::new(move || vec![cpub])),
        gwire.clone(),
        Arc::new(SystemClock),
    ));
    *cwire.peer.lock().unwrap() = Arc::downgrade(&gateway);
    *gwire.peer.lock().unwrap() = Arc::downgrade(&client);
    assert!(client.link_up("from-gateway", 512));
    assert!(gateway.link_up("from-client", 512));
    gateway.set_share(share);
    Pair { client, gateway }
}

fn sharing(quota: u64) -> Share {
    Share {
        enabled: true,
        quota_bytes: quota,
        expires_at: i64::MAX,
    }
}

fn pair() -> Pair {
    pair_with(Box::new(bridge), sharing(1 << 40))
}

fn open(p: &Pair, target: SocketAddr) -> UnixStream {
    let s = UnixStream::from(p.client.open(target).expect("abre"));
    s.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
    s
}

fn data(n: usize, seed: u8) -> Vec<u8> {
    (0..n)
        .map(|i| (i as u8).wrapping_mul(31).wrapping_add(seed))
        .collect()
}

/// Escribe en un hilo y lee lo que vuelve.
fn round_trip(s: &UnixStream, out: &[u8]) -> Vec<u8> {
    let mut w = s.try_clone().unwrap();
    let sent = out.to_vec();
    let t = thread::spawn(move || w.write_all(&sent).unwrap());
    let mut back = vec![0u8; out.len()];
    (&*s).read_exact(&mut back).unwrap();
    t.join().unwrap();
    back
}

fn stat(d: &Driver, key: &str) -> u64 {
    let v: serde_json::Value = serde_json::from_str(&d.stats_json()).unwrap();
    v[key].as_u64().unwrap()
}

#[test]
fn a_megabyte_goes_and_comes_back_intact() {
    let p = pair();
    let s = open(&p, echo_server());
    let out = data(1 << 20, 7);
    assert!(out == round_trip(&s, &out), "los datos no coinciden");
    // La pasarela cuenta los dos sentidos.
    assert!(stat(&p.gateway, "used_bytes") >= 2 << 20);
    assert_eq!(1, stat(&p.gateway, "streams"));
}

#[test]
fn several_streams_at_once_do_not_mix() {
    let p = pair();
    let echo = echo_server();
    let handles: Vec<_> = (0..6u8)
        .map(|i| {
            let s = open(&p, echo);
            thread::spawn(move || {
                let out = data(200_000, i);
                assert!(out == round_trip(&s, &out), "flujo {i} mezclado");
            })
        })
        .collect();
    for h in handles {
        h.join().unwrap();
    }
}

#[test]
fn the_gateway_refusal_reaches_the_client() {
    let p = pair_with(Box::new(|_, _| code::NOT_RELAY), sharing(1 << 40));
    assert_eq!(
        Err(code::NOT_RELAY),
        p.client.open(echo_server()).map(|_| ())
    );
    assert_eq!(0, stat(&p.gateway, "streams"));
}

#[test]
fn a_refusal_after_the_tunnel_dropped_its_socket_is_still_a_refusal() {
    // El túnel suelta su extremo antes de responder: el cierre no puede pasar
    // por una apertura.
    let p = pair_with(
        Box::new(|fd, _| {
            drop(fd);
            thread::sleep(Duration::from_millis(300));
            code::NOT_RELAY
        }),
        sharing(1 << 40),
    );
    assert_eq!(
        Err(code::NOT_RELAY),
        p.client.open(echo_server()).map(|_| ())
    );
}

#[test]
fn not_sharing_is_denied() {
    let p = pair_with(Box::new(bridge), Share::default());
    assert_eq!(Err(code::DENIED), p.client.open(echo_server()).map(|_| ()));
}

#[test]
fn an_expired_share_is_reported_and_denied() {
    let p = pair();
    let flag = |d: &Driver, key: &str| {
        let v: serde_json::Value = serde_json::from_str(&d.stats_json()).unwrap();
        v[key].as_bool().unwrap()
    };
    assert!(flag(&p.gateway, "sharing") && flag(&p.gateway, "active"));
    // Activado pero vencido: Ajustes no debe mostrarlo como compartido.
    p.gateway.set_share(Share {
        enabled: true,
        quota_bytes: 1 << 20,
        expires_at: 1,
    });
    assert!(flag(&p.gateway, "sharing") && !flag(&p.gateway, "active"));
    assert_eq!(Err(code::DENIED), p.client.open(echo_server()).map(|_| ()));
}

#[test]
fn without_links_it_fails_at_once() {
    let ck = X25519KeyPair::generate(&OsRandom);
    let host = Arc::new(Wire {
        peer: Mutex::new(Weak::new()),
        peer_link: "x",
        relay: Box::new(|_, _| code::OK),
    });
    let d = Driver::new(
        Egress::new(ck, Arc::new(OsRandom), Box::new(|| vec![[9u8; 32]])),
        host,
        Arc::new(SystemClock),
    );
    // Un enlace en el que no cabe el apretón no cuenta.
    assert!(!d.link_up("pequeno", 100));
    let t = Instant::now();
    assert_eq!(Err(code::NO_GATEWAY), d.open(echo_server()).map(|_| ()));
    assert!(t.elapsed() < Duration::from_secs(1));
}

#[test]
fn closing_the_client_socket_closes_the_relay_side() {
    let (tx, rx) = mpsc::channel::<UnixStream>();
    let tx = Mutex::new(tx);
    let p = pair_with(
        Box::new(move |fd, _| {
            tx.lock().unwrap().send(UnixStream::from(fd)).unwrap();
            code::OK
        }),
        sharing(1 << 40),
    );
    let s = open(&p, echo_server());
    let mut relay = rx.recv_timeout(Duration::from_secs(5)).unwrap();
    relay
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    (&s).write_all(b"hola").unwrap();
    let mut four = [0u8; 4];
    relay.read_exact(&mut four).unwrap();
    assert_eq!(b"hola", &four);
    drop(s);
    let mut rest = Vec::new();
    assert_eq!(0, relay.read_to_end(&mut rest).unwrap());
    assert!(wait(
        || stat(&p.gateway, "streams") == 0 && stat(&p.client, "streams") == 0
    ));
}

#[test]
fn the_relay_closing_reaches_the_client_after_its_data() {
    let p = pair_with(
        Box::new(|fd, _| {
            let mut s = UnixStream::from(fd);
            thread::spawn(move || {
                s.write_all(&data(100_000, 3)).unwrap();
                // Se suelta: el relé cerró.
            });
            code::OK
        }),
        sharing(1 << 40),
    );
    let mut s = open(&p, echo_server());
    let mut all = Vec::new();
    s.read_to_end(&mut all).unwrap();
    assert!(all == data(100_000, 3), "llegaron {} bytes", all.len());
}

#[test]
fn a_link_going_down_closes_the_stream() {
    let p = pair();
    let mut s = open(&p, echo_server());
    p.client.link_down("from-gateway");
    p.gateway.link_down("from-client");
    let mut rest = Vec::new();
    assert_eq!(0, s.read_to_end(&mut rest).unwrap());
    assert!(wait(|| stat(&p.gateway, "streams") == 0));
}

#[test]
fn running_out_of_quota_cuts_the_stream() {
    let p = pair_with(Box::new(bridge), sharing(50_000));
    let s = open(&p, echo_server());
    let mut w = s.try_clone().unwrap();
    thread::spawn(move || {
        let _ = w.write_all(&data(500_000, 1));
    });
    let mut back = Vec::new();
    let _ = (&s).read_to_end(&mut back);
    assert!(back.len() < 50_000, "pasaron {} bytes", back.len());
    assert!(stat(&p.gateway, "used_bytes") <= 50_000);
}

#[test]
fn shutting_down_closes_everything() {
    let p = pair();
    let mut s = open(&p, echo_server());
    p.client.shutdown();
    let mut rest = Vec::new();
    assert_eq!(0, s.read_to_end(&mut rest).unwrap());
    assert_eq!(Err(code::LOCAL), p.client.open(echo_server()).map(|_| ()));
    assert!(wait(|| stat(&p.gateway, "streams") == 0));
}

fn wait(mut f: impl FnMut() -> bool) -> bool {
    let end = Instant::now() + Duration::from_secs(10);
    while Instant::now() < end {
        if f() {
            return true;
        }
        thread::sleep(Duration::from_millis(20));
    }
    false
}
