//! Las siete pruebas del modelo ejecutable de la especificación (§10).
//!
//! Tres prueban `route` contra el crate real. Las otras cuatro prueban reglas
//! abstractas de la malla (consentimiento de relé, caducidad, saltos y
//! deduplicación); la malla no forma parte de este crate, así que se porta su
//! modelo de referencia aquí, solo para pruebas, para conservar la batería
//! completa junto a la política.

use unbound_policy::{route, Mode, Proto, Route};

/// Modelo de referencia `Peer` de la especificación (solo pruebas).
struct Peer {
    name: &'static str,
    relay: bool,
    seen: std::collections::HashSet<&'static str>,
    queue: Vec<Packet>,
    inbox: Vec<&'static [u8]>,
}

/// (mid, dst, exp, hops, body)
type Packet = (&'static str, &'static str, u64, u32, &'static [u8]);

impl Peer {
    fn new(name: &'static str, relay: bool) -> Peer {
        Peer {
            name,
            relay,
            seen: Default::default(),
            queue: Vec::new(),
            inbox: Vec::new(),
        }
    }

    fn receive(&mut self, packet: Packet, now: u64) -> bool {
        let (mid, dst, exp, hops, body) = packet;
        if self.seen.contains(mid) || now >= exp || !(1..=4).contains(&hops) {
            return false;
        }
        if dst == self.name {
            self.inbox.push(body);
        } else if self.relay && hops > 1 {
            self.queue.push((mid, dst, exp, hops - 1, body));
        } else {
            return false;
        }
        self.seen.insert(mid);
        true
    }
}

const PACKET: Packet = ("m1", "C", 100, 2, b"fixture");
const PROTOS: [Proto; 3] = [Proto::Tcp, Proto::Udp, Proto::Dns];

#[test]
fn test_down() {
    for m in [Mode::Tor, Mode::Vpn] {
        for p in PROTOS {
            assert_eq!(route(m, m, false, p), Route::Block);
        }
    }
}

#[test]
fn test_downgrade() {
    assert_eq!(route(Mode::Tor, Mode::Vpn, true, Proto::Tcp), Route::Block);
}

#[test]
fn test_protocols() {
    for p in PROTOS {
        assert_eq!(route(Mode::Vpn, Mode::Vpn, true, p), Route::Vpn);
        let expected = if p == Proto::Udp {
            Route::Block
        } else {
            Route::Tor
        };
        assert_eq!(route(Mode::Tor, Mode::Tor, true, p), expected);
    }
}

#[test]
fn test_offline_relay() {
    let mut b = Peer::new("B", true);
    let mut c = Peer::new("C", false);
    assert!(b.receive(PACKET, 1));
    assert!(b.inbox.is_empty());
    assert!(c.receive(b.queue[0], 90));
    assert!(!c.receive(b.queue[0], 91));
    assert_eq!(c.inbox, vec![&b"fixture"[..]]);
}

#[test]
fn test_consent() {
    assert!(!Peer::new("B", false).receive(PACKET, 1));
}

#[test]
fn test_expiry() {
    assert!(!Peer::new("C", false).receive(PACKET, 100));
}

#[test]
fn test_hops() {
    assert!(!Peer::new("B", true).receive(("x", "C", 100, 1, b"x"), 1));
}
