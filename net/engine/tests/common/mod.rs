//! Utilidades compartidas por las pruebas de integración en el anfitrión.
#![allow(dead_code)]

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::os::fd::RawFd;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use unboundnet::{dns, wire, Callbacks, State};

/// Llamadas registradas por el motor.
pub struct Recorder {
    pub protect_ok: AtomicBool,
    pub protects: Mutex<Vec<(RawFd, Instant)>>,
    pub states: Mutex<Vec<(u64, State, String)>>,
    pub uid: AtomicI32,
    pub uid_calls: AtomicUsize,
}

impl Recorder {
    pub fn new() -> Arc<Recorder> {
        Arc::new(Recorder {
            protect_ok: AtomicBool::new(true),
            protects: Mutex::new(Vec::new()),
            states: Mutex::new(Vec::new()),
            uid: AtomicI32::new(10_123),
            uid_calls: AtomicUsize::new(0),
        })
    }

    pub fn states(&self) -> Vec<(u64, State, String)> {
        self.states.lock().unwrap().clone()
    }

    pub fn state_seq(&self) -> Vec<State> {
        self.states().into_iter().map(|(_, s, _)| s).collect()
    }

    /// Espera a que se notifique `state` (para cualquier generación).
    pub fn wait_state(&self, state: State, timeout: Duration) -> Option<(u64, String)> {
        let deadline = Instant::now() + timeout;
        loop {
            if let Some((g, _, c)) = self
                .states()
                .into_iter()
                .rev()
                .find(|(_, s, _)| *s == state)
            {
                return Some((g, c));
            }
            if Instant::now() >= deadline {
                return None;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Espera una notificación con causa exacta.
    pub fn wait_cause(&self, state: State, cause: &str, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        loop {
            if self
                .states()
                .iter()
                .any(|(_, s, c)| *s == state && c == cause)
            {
                return true;
            }
            if Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

/// Adaptador `Arc<Recorder>` → `Callbacks`.
pub struct Cb(pub Arc<Recorder>);

impl Callbacks for Cb {
    fn protect(&self, fd: RawFd) -> bool {
        self.0.protects.lock().unwrap().push((fd, Instant::now()));
        self.0.protect_ok.load(Ordering::SeqCst)
    }

    fn owner_uid(&self, _proto: u8, _src: SocketAddr, _dst: SocketAddr) -> i32 {
        self.0.uid_calls.fetch_add(1, Ordering::SeqCst);
        self.0.uid.load(Ordering::SeqCst)
    }

    fn on_state(&self, generation: u64, state: State, cause: &str) {
        self.0
            .states
            .lock()
            .unwrap()
            .push((generation, state, cause.to_string()));
    }
}

pub fn callbacks(rec: &Arc<Recorder>) -> Arc<dyn Callbacks> {
    Arc::new(Cb(rec.clone()))
}

/// Espera a que se cumpla una condición.
pub fn wait_until(timeout: Duration, mut f: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + timeout;
    loop {
        if f() {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

pub const TUN_V4: Ipv4Addr = Ipv4Addr::new(10, 111, 0, 2);
pub const DNS_V4: Ipv4Addr = Ipv4Addr::new(10, 111, 0, 53);

pub fn tun_json() -> &'static str {
    r#"{"ipv4":"10.111.0.2","ipv6":"fd75:6e62:6f75::2","dns_v4":"10.111.0.53","dns_v6":"fd75:6e62:6f75::53"}"#
}

// ---------------------------------------------------------------------------
// Construcción de paquetes.

pub fn udp(src: &str, dst: &str, payload: &[u8]) -> Vec<u8> {
    wire::build_udp(src.parse().unwrap(), dst.parse().unwrap(), payload).unwrap()
}

pub fn dns_query(src: &str, dst: &str, id: u16, name: &str, qtype: u16) -> Vec<u8> {
    udp(src, dst, &dns::build_query(id, name, qtype))
}

pub fn icmp_echo(src: Ipv4Addr, dst: Ipv4Addr) -> Vec<u8> {
    let mut p = vec![0x45, 0, 0, 28, 0, 0, 0x40, 0, 64, 1, 0, 0];
    p.extend_from_slice(&src.octets());
    p.extend_from_slice(&dst.octets());
    let hc = wire::checksum(&p);
    p[10..12].copy_from_slice(&hc.to_be_bytes());
    let mut icmp = vec![8, 0, 0, 0, 0, 1, 0, 1];
    let c = wire::checksum(&icmp);
    icmp[2..4].copy_from_slice(&c.to_be_bytes());
    p.extend_from_slice(&icmp);
    p
}

pub const SYN: u8 = 0x02;
pub const ACK: u8 = 0x10;
pub const PSH: u8 = 0x08;
pub const FIN: u8 = 0x01;
pub const RST: u8 = 0x04;

/// Segmento TCP/IPv4 con sumas correctas.
pub fn tcp4(
    src: SocketAddr,
    dst: SocketAddr,
    seq: u32,
    ack: u32,
    flags: u8,
    payload: &[u8],
) -> Vec<u8> {
    let (IpAddr::V4(s), IpAddr::V4(d)) = (src.ip(), dst.ip()) else {
        panic!("solo IPv4");
    };
    let mut t = Vec::new();
    t.extend_from_slice(&src.port().to_be_bytes());
    t.extend_from_slice(&dst.port().to_be_bytes());
    t.extend_from_slice(&seq.to_be_bytes());
    t.extend_from_slice(&ack.to_be_bytes());
    t.push(0x50);
    t.push(flags);
    t.extend_from_slice(&65535u16.to_be_bytes());
    t.extend_from_slice(&[0, 0, 0, 0]);
    t.extend_from_slice(payload);
    let mut pseudo = Vec::new();
    pseudo.extend_from_slice(&s.octets());
    pseudo.extend_from_slice(&d.octets());
    pseudo.push(0);
    pseudo.push(6);
    pseudo.extend_from_slice(&(t.len() as u16).to_be_bytes());
    pseudo.extend_from_slice(&t);
    let c = wire::checksum(&pseudo);
    t[16..18].copy_from_slice(&c.to_be_bytes());
    let total = (20 + t.len()) as u16;
    let mut p = vec![0x45, 0];
    p.extend_from_slice(&total.to_be_bytes());
    p.extend_from_slice(&[0, 0, 0x40, 0, 64, 6, 0, 0]);
    p.extend_from_slice(&s.octets());
    p.extend_from_slice(&d.octets());
    let hc = wire::checksum(&p);
    p[10..12].copy_from_slice(&hc.to_be_bytes());
    p.extend_from_slice(&t);
    p
}

/// Campos de un segmento TCP/IPv4.
#[derive(Debug, Clone)]
pub struct Seg {
    pub src: SocketAddr,
    pub dst: SocketAddr,
    pub seq: u32,
    pub ack: u32,
    pub flags: u8,
    pub payload: Vec<u8>,
}

pub fn parse_tcp4(p: &[u8]) -> Option<Seg> {
    if p.len() < 40 || p[0] >> 4 != 4 || p[9] != 6 {
        return None;
    }
    let ihl = usize::from(p[0] & 0xf) * 4;
    let total = usize::from(u16::from_be_bytes([p[2], p[3]]));
    let t = &p[ihl..total];
    let off = usize::from(t[12] >> 4) * 4;
    let ip = |o: usize| IpAddr::V4(Ipv4Addr::new(p[o], p[o + 1], p[o + 2], p[o + 3]));
    Some(Seg {
        src: SocketAddr::new(ip(12), u16::from_be_bytes([t[0], t[1]])),
        dst: SocketAddr::new(ip(16), u16::from_be_bytes([t[2], t[3]])),
        seq: u32::from_be_bytes([t[4], t[5], t[6], t[7]]),
        ack: u32::from_be_bytes([t[8], t[9], t[10], t[11]]),
        flags: t[13],
        payload: t[off..].to_vec(),
    })
}

/// IP del registro A de una respuesta DNS (una pregunta, una respuesta).
pub fn a_record(resp: &[u8]) -> Option<Ipv4Addr> {
    let h = dns::parse_header(resp).ok()?;
    if h.ancount != 1 {
        return None;
    }
    let q = dns::parse_question(resp).ok()?;
    let rr = resp.get(q.end..q.end + 16)?;
    Some(Ipv4Addr::new(rr[12], rr[13], rr[14], rr[15]))
}
