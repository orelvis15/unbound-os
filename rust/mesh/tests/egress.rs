// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
//! Canales de salida por la malla (`egress`, docs/SALIDA-MALLA.md) entre
//! teléfonos simulados en memoria: apertura, datos con crédito, cierres,
//! límites de la pasarela y tramas manipuladas.

mod common;

use common::SeededRandom;
use std::collections::{HashMap, VecDeque};
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use unbound_mesh::crypto::X25519KeyPair;
use unbound_mesh::egress::{
    Action, Egress, MAX_CHUNK, MAX_FRAME, MAX_PER_PEER, MIN_FRAME, SETUP_TIMEOUT_MS, Share, WINDOW,
    code, is_egress_frame,
};

const RELAY: &str = "192.0.2.10:9001";
const DAY: i64 = 86_400_000;

struct Node {
    e: Egress,
    /// enlace propio → (nodo, enlace del otro lado)
    links: HashMap<String, (usize, String)>,
    events: Vec<Action>,
    /// Resultado que da la pasarela a cada Connect (None: no contesta).
    connect: Option<u8>,
    /// Entrega los datos al socket local en cuanto llegan.
    consume: bool,
}

struct Net {
    nodes: Vec<Node>,
    now: i64,
    frames: Vec<Vec<u8>>,
    /// Retiene las tramas hacia un nodo (para manipularlas).
    hold: Option<usize>,
    held: Vec<(usize, String, Vec<u8>)>,
}

fn key(seed: u8) -> X25519KeyPair {
    X25519KeyPair::from_private(&[seed; 32])
}

impl Net {
    /// Nodos con estas semillas de clave; `contacts[i]` = índices de sus contactos.
    fn new(seeds: &[u8], contacts: &[&[usize]]) -> Net {
        let keys: Vec<[u8; 32]> = seeds.iter().map(|s| key(*s).public_key()).collect();
        let nodes = seeds
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let list: Arc<Mutex<Vec<[u8; 32]>>> =
                    Arc::new(Mutex::new(contacts[i].iter().map(|j| keys[*j]).collect()));
                let l = list.clone();
                Node {
                    e: Egress::new(
                        key(*s),
                        Arc::new(SeededRandom::new(1000 + i as i64)),
                        Box::new(move || l.lock().unwrap().clone()),
                    ),
                    links: HashMap::new(),
                    events: Vec::new(),
                    connect: Some(code::OK),
                    consume: true,
                }
            })
            .collect();
        Net {
            nodes,
            now: 1_000_000,
            frames: Vec::new(),
            hold: None,
            held: Vec::new(),
        }
    }

    fn link(&mut self, a: usize, b: usize) -> String {
        let la = format!("L{a}{b}");
        let lb = format!("L{b}{a}");
        self.nodes[a].links.insert(la.clone(), (b, lb.clone()));
        self.nodes[b].links.insert(lb, (a, la.clone()));
        la
    }

    fn share(&mut self, n: usize, quota: u64) {
        let now = self.now;
        let acts = self.nodes[n].e.set_share(
            Share {
                enabled: true,
                quota_bytes: quota,
                expires_at: now + DAY,
            },
            now,
        );
        self.run(n, acts);
    }

    fn links_of(&self, n: usize) -> Vec<String> {
        let mut l: Vec<String> = self.nodes[n].links.keys().cloned().collect();
        l.sort();
        l
    }

    fn open(&mut self, n: usize) -> u64 {
        let links = self.links_of(n);
        let now = self.now;
        let (s, acts) = self.nodes[n].e.open(RELAY.parse().unwrap(), &links, now);
        self.run(n, acts);
        s
    }

    /// Ejecuta acciones hasta que no queden tramas en vuelo.
    fn run(&mut self, n: usize, acts: Vec<Action>) {
        let mut q: VecDeque<(usize, Action)> = acts.into_iter().map(|a| (n, a)).collect();
        while let Some((from, a)) = q.pop_front() {
            match a {
                Action::Send { link, frame } => {
                    assert!(frame.len() <= MAX_FRAME, "trama de {} bytes", frame.len());
                    assert!(is_egress_frame(&frame));
                    self.frames.push(frame.clone());
                    let Some((to, their)) = self.nodes[from].links.get(&link).cloned() else {
                        continue; // enlace ya caído
                    };
                    if self.hold == Some(to) {
                        self.held.push((to, their, frame));
                        continue;
                    }
                    let now = self.now;
                    for r in self.nodes[to].e.on_frame(&their, &frame, now) {
                        q.push_back((to, r));
                    }
                }
                Action::Connect { stream, .. } => {
                    self.nodes[from].events.push(a.clone());
                    if let Some(c) = self.nodes[from].connect {
                        for r in self.nodes[from].e.connect_result(stream, c) {
                            q.push_back((from, r));
                        }
                    }
                }
                Action::Data { stream, ref bytes } => {
                    let len = bytes.len();
                    self.nodes[from].events.push(a.clone());
                    if self.nodes[from].consume {
                        for r in self.nodes[from].e.consumed(stream, len) {
                            q.push_back((from, r));
                        }
                    }
                }
                other => self.nodes[from].events.push(other),
            }
        }
    }

    fn release(&mut self, tamper: impl Fn(&mut Vec<u8>)) {
        self.hold = None;
        for (to, link, mut f) in std::mem::take(&mut self.held) {
            tamper(&mut f);
            let now = self.now;
            let acts = self.nodes[to].e.on_frame(&link, &f, now);
            self.run(to, acts);
        }
    }

    fn send(&mut self, n: usize, stream: u64, data: &[u8]) -> usize {
        let now = self.now;
        let (k, acts) = self.nodes[n].e.send(stream, data, now);
        self.run(n, acts);
        k
    }

    fn tick(&mut self, n: usize, ms: i64) {
        self.now += ms;
        let now = self.now;
        let acts = self.nodes[n].e.tick(now);
        self.run(n, acts);
    }

    fn take(&mut self, n: usize) -> Vec<Action> {
        std::mem::take(&mut self.nodes[n].events)
    }

    fn received(&self, n: usize, stream: u64) -> Vec<u8> {
        self.nodes[n]
            .events
            .iter()
            .filter_map(|a| match a {
                Action::Data { stream: s, bytes } if *s == stream => Some(bytes.clone()),
                _ => None,
            })
            .flatten()
            .collect()
    }
}

fn opened(ev: &[Action]) -> Option<(u64, [u8; 32])> {
    ev.iter().find_map(|a| match a {
        Action::Opened { stream, gateway } => Some((*stream, *gateway)),
        _ => None,
    })
}

fn closed(ev: &[Action], stream: u64) -> Option<u8> {
    ev.iter().find_map(|a| match a {
        Action::Closed { stream: s, code } if *s == stream => Some(*code),
        _ => None,
    })
}

fn connect(ev: &[Action]) -> Option<(u64, [u8; 32], SocketAddr)> {
    ev.iter().find_map(|a| match a {
        Action::Connect {
            stream,
            peer,
            target,
        } => Some((*stream, *peer, *target)),
        _ => None,
    })
}

/// Cliente 0 y pasarela 1, contactos entre sí, enlazados, la pasarela comparte.
fn pair() -> Net {
    let mut net = Net::new(&[1, 2], &[&[1], &[0]]);
    net.link(0, 1);
    net.share(1, 10_000_000);
    net
}

#[test]
fn opens_carries_data_both_ways_and_closes() {
    let mut net = pair();
    let s = net.open(0);
    let ev = net.take(0);
    assert_eq!(Some((s, key(2).public_key())), opened(&ev));
    let (gs, peer, target) = connect(&net.take(1)).expect("la pasarela pidió conectar");
    assert_eq!(key(1).public_key(), peer);
    assert_eq!(RELAY.parse::<SocketAddr>().unwrap(), target);

    let up: Vec<u8> = (0..5000u32).map(|i| i as u8).collect();
    assert_eq!(up.len(), net.send(0, s, &up));
    assert_eq!(up, net.received(1, gs));
    let down = vec![7u8; 3000];
    assert_eq!(down.len(), net.send(1, gs, &down));
    assert_eq!(down, net.received(0, s));
    assert_eq!(8000, net.nodes[1].e.used());

    let acts = net.nodes[0].e.close(s);
    net.run(0, acts);
    assert_eq!(Some(code::OK), closed(&net.take(1), gs));
    assert_eq!(0, net.nodes[0].e.channel_count());
    assert_eq!(0, net.nodes[1].e.channel_count());
}

#[test]
fn every_frame_fits_a_ble_write() {
    let mut net = pair();
    let s = net.open(0);
    let big = vec![1u8; 40_000];
    assert_eq!(big.len(), net.send(0, s, &big));
    assert!(net.frames.iter().all(|f| f.len() <= MAX_FRAME));
    assert!(
        net.frames.iter().any(|f| f.len() == MAX_FRAME),
        "trozos de {MAX_CHUNK}"
    );
}

#[test]
fn data_is_cut_to_each_links_frame_size() {
    // Bluetooth con MTU 247: tramas de 244 bytes. Un enlace aún menor queda en el mínimo.
    let mut net = pair();
    net.nodes[0].e.set_link_frame("L01", 244);
    net.nodes[1].e.set_link_frame("L10", 60);
    let s = net.open(0);
    let gs = connect(&net.take(1)).unwrap().0;
    net.frames.clear();
    let up: Vec<u8> = (0..30_000u32).map(|i| i as u8).collect();
    let down: Vec<u8> = (0..30_000u32).map(|i| (i * 7) as u8).collect();
    assert_eq!(up.len(), net.send(0, s, &up));
    assert_eq!(down.len(), net.send(1, gs, &down));
    assert_eq!(up, net.received(1, gs));
    assert_eq!(down, net.received(0, s));
    assert!(net.frames.iter().all(|f| f.len() <= 244));
    assert!(net.frames.iter().any(|f| f.len() == 244));
    assert!(net.frames.iter().any(|f| f.len() == MIN_FRAME));
}

#[test]
fn credit_limits_what_is_in_flight() {
    let mut net = pair();
    net.nodes[1].consume = false; // la pasarela no vacía su socket local
    let s = net.open(0);
    let data = vec![3u8; 200_000];
    let first = net.send(0, s, &data);
    assert_eq!(WINDOW as usize, first, "solo la ventana inicial");
    assert_eq!(0, net.send(0, s, &data[first..]));
    // La pasarela entrega 20 KiB: devuelve crédito y el cliente puede seguir.
    let gs = connect(&net.take(1)).unwrap().0;
    let acts = net.nodes[1].e.consumed(gs, 20 * 1024);
    net.run(1, acts);
    assert!(net.take(0).contains(&Action::Writable { stream: s }));
    assert_eq!(20 * 1024, net.send(0, s, &data[first..]));
}

#[test]
fn stranger_gets_no_answer() {
    // 0 conoce la clave de 1, pero 1 no tiene a 0 como contacto.
    let mut net = Net::new(&[1, 2], &[&[1], &[]]);
    net.link(0, 1);
    net.share(1, 1_000_000);
    let s = net.open(0);
    assert!(net.take(1).is_empty());
    assert_eq!(1, net.frames.len(), "solo el INIT: la pasarela no responde");
    assert_eq!(0, net.nodes[1].e.channel_count());
    net.tick(0, SETUP_TIMEOUT_MS);
    assert_eq!(Some(code::NO_GATEWAY), closed(&net.take(0), s));
}

#[test]
fn finds_the_gateway_among_other_phones() {
    // 0 enlazado con 2 (otro teléfono, contacto que no comparte) y con 1 (pasarela).
    let mut net = Net::new(&[1, 2, 3], &[&[1, 2], &[0], &[0]]);
    net.link(0, 2);
    net.link(0, 1);
    net.share(1, 1_000_000);
    let s = net.open(0);
    assert_eq!(Some((s, key(2).public_key())), opened(&net.take(0)));
    assert!(connect(&net.take(1)).is_some());
    assert!(net.take(2).is_empty());
    // 2 respondió al INIT dirigido a ella, dijo que no comparte y no queda nada abierto.
    assert_eq!(0, net.nodes[2].e.channel_count());
    assert_eq!(1, net.nodes[0].e.channel_count());
}

#[test]
fn not_sharing_is_denied() {
    let mut net = Net::new(&[1, 2], &[&[1], &[0]]);
    net.link(0, 1);
    let s = net.open(0);
    assert_eq!(Some(code::DENIED), closed(&net.take(0), s));
    assert!(connect(&net.take(1)).is_none());
}

#[test]
fn expired_share_is_denied() {
    let mut net = pair();
    net.now += DAY;
    let s = net.open(0);
    assert_eq!(Some(code::DENIED), closed(&net.take(0), s));
}

#[test]
fn falls_back_to_a_second_gateway() {
    let mut net = Net::new(&[1, 2, 3], &[&[1, 2], &[0], &[0]]);
    net.link(0, 1);
    net.link(0, 2);
    net.share(1, 1_000_000);
    net.share(2, 1_000_000);
    net.nodes[1].connect = Some(code::UNREACHABLE);
    let s = net.open(0);
    let ev = net.take(0);
    assert_eq!(Some((s, key(3).public_key())), opened(&ev), "{ev:?}");
}

#[test]
fn reports_the_gateway_reason_when_all_fail() {
    let mut net = pair();
    net.nodes[1].connect = Some(code::NOT_RELAY);
    let s = net.open(0);
    assert_eq!(Some(code::NOT_RELAY), closed(&net.take(0), s));
    assert_eq!(0, net.nodes[1].e.channel_count());
}

#[test]
fn quota_closes_the_stream() {
    let mut net = pair();
    net.share(1, 10_000);
    let s = net.open(0);
    let gs = connect(&net.take(1)).unwrap().0;
    assert_eq!(8000, net.send(0, s, &[0u8; 8000]));
    net.send(0, s, &[0u8; 4000]);
    assert_eq!(Some(code::QUOTA), closed(&net.take(1), gs));
    assert_eq!(Some(code::QUOTA), closed(&net.take(0), s));
    // Sin cuota no se abre otro.
    let s2 = net.open(0);
    assert_eq!(Some(code::QUOTA), closed(&net.take(0), s2));
}

#[test]
fn turning_sharing_off_closes_relayed_streams() {
    let mut net = pair();
    let s = net.open(0);
    let gs = connect(&net.take(1)).unwrap().0;
    let now = net.now;
    let acts = net.nodes[1].e.set_share(Share::default(), now);
    net.run(1, acts);
    assert_eq!(Some(code::DENIED), closed(&net.take(1), gs));
    assert_eq!(Some(code::DENIED), closed(&net.take(0), s));
}

#[test]
fn too_many_streams_from_one_contact() {
    let mut net = pair();
    let streams: Vec<u64> = (0..MAX_PER_PEER).map(|_| net.open(0)).collect();
    let ev = net.take(0);
    assert_eq!(
        MAX_PER_PEER,
        ev.iter()
            .filter(|a| matches!(a, Action::Opened { .. }))
            .count()
    );
    let extra = net.open(0);
    assert_eq!(Some(code::BUSY), closed(&net.take(0), extra));
    let acts = net.nodes[0].e.close(streams[0]);
    net.run(0, acts);
    let again = net.open(0);
    assert!(opened(&net.take(0)).is_some_and(|(s, _)| s == again));
}

#[test]
fn tampered_data_closes_the_channel() {
    let mut net = pair();
    let s = net.open(0);
    let gs = connect(&net.take(1)).unwrap().0;
    net.hold = Some(1);
    net.send(0, s, b"hola");
    net.release(|f| {
        let last = f.len() - 1;
        f[last] ^= 1;
    });
    assert_eq!(Some(code::PROTOCOL), closed(&net.take(1), gs));
    assert_eq!(Some(code::PROTOCOL), closed(&net.take(0), s));
    assert_eq!(0, net.nodes[0].e.channel_count());
}

#[test]
fn replayed_init_never_reaches_a_relay() {
    let mut net = pair();
    net.hold = Some(1);
    net.open(0);
    let (_, _, init) = net.held[0].clone();
    // La pasarela «real» nunca lo ve; una copia lo recibe por otro enlace.
    net.held.clear();
    net.hold = None;
    let now = net.now;
    let acts = net.nodes[1].e.on_frame("otro", &init, now);
    assert!(
        acts.iter().any(|a| matches!(a, Action::Send { .. })),
        "responde RESP"
    );
    assert!(connect(&acts).is_none());
    assert_eq!(1, net.nodes[1].e.channel_count());
    net.tick(1, SETUP_TIMEOUT_MS);
    assert_eq!(0, net.nodes[1].e.channel_count());
    assert!(net.take(1).is_empty(), "sin Connect");
}

#[test]
fn gateway_that_never_connects_times_out() {
    let mut net = pair();
    net.nodes[1].connect = None;
    let s = net.open(0);
    let gs = connect(&net.take(1)).unwrap().0;
    net.tick(1, SETUP_TIMEOUT_MS);
    assert_eq!(Some(code::TIMEOUT), closed(&net.take(1), gs));
    assert_eq!(Some(code::TIMEOUT), closed(&net.take(0), s));
    // Un resultado tardío no resucita nada.
    let late = net.nodes[1].e.connect_result(gs, code::OK);
    assert!(late.is_empty());
}

#[test]
fn gateway_closing_before_it_answers_is_a_failure() {
    // La pasarela suelta el flujo mientras conecta (su socket local se cerró):
    // el cliente no puede tomarlo por una apertura.
    let mut net = pair();
    net.nodes[1].connect = None;
    let s = net.open(0);
    let gs = connect(&net.take(1)).unwrap().0;
    let a = net.nodes[1].e.close(gs);
    net.run(1, a);
    let ev = net.take(0);
    assert!(!ev.iter().any(|a| matches!(a, Action::Opened { .. })));
    assert_eq!(Some(code::UNREACHABLE), closed(&ev, s));
}

#[test]
fn link_down_closes_both_ends() {
    let mut net = pair();
    let s = net.open(0);
    let gs = connect(&net.take(1)).unwrap().0;
    let a0 = net.nodes[0].e.link_down("L01");
    let a1 = net.nodes[1].e.link_down("L10");
    net.run(0, a0);
    net.run(1, a1);
    assert_eq!(Some(code::LINK_DOWN), closed(&net.take(0), s));
    assert_eq!(Some(code::LINK_DOWN), closed(&net.take(1), gs));
}

#[test]
fn no_links_or_no_contacts_fail_at_once() {
    let mut net = Net::new(&[1], &[&[]]);
    let s = net.open(0);
    assert_eq!(Some(code::NO_GATEWAY), closed(&net.take(0), s));
    assert!(net.frames.is_empty());
}

#[test]
fn ignores_mesh_packets_and_garbage() {
    let mut net = pair();
    let now = net.now;
    for f in [
        vec![2u8; 40],
        vec![],
        vec![0xE6, 1, 0, 0],
        vec![0xE6; 600],
        vec![0xE6, 9, 0, 0, 0, 1, 5],
    ] {
        assert!(net.nodes[1].e.on_frame("L10", &f, now).is_empty());
    }
    assert!(!is_egress_frame(&[2, 0xE6]));
}

#[test]
fn unknown_channel_data_is_aborted_once() {
    let mut net = pair();
    let now = net.now;
    let data = [
        0xE6, 3, 0, 0, 0, 7, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17,
    ];
    let acts = net.nodes[1].e.on_frame("L10", &data, now);
    let Some(Action::Send { frame, .. }) = acts.first() else {
        panic!("sin ABORT: {acts:?}");
    };
    assert_eq!(&[0xE6, 4, 0, 0, 0, 7, code::PROTOCOL][..], &frame[..]);
    // Un ABORT nunca se contesta.
    assert!(net.nodes[0].e.on_frame("L01", frame, now).is_empty());
}
