// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
//! Port de `NodeInteropTest`: un `MeshNode` recibe tráfico real de un MeshService
//! Kotlin (transcripción de VECTORS.md), resiste tramas manipuladas y conserva
//! su estado tras reiniciar.

mod common;

use common::sim::{HOUR, Raw, START, Sim};
use common::*;
use std::sync::{Arc, Mutex};
use unbound_mesh::crypto::RandomSource;
use unbound_mesh::neomambi::{codec, message_type};
use unbound_mesh::store::{FileStore, MemoryStore};
use unbound_mesh::transport::Link;
use unbound_mesh::util::Clock;
use unbound_mesh::util::java::JavaRandom;
use unbound_mesh::{ADD_OK, MeshConfig, MeshListener, MeshNode, message_state};

struct Capture {
    id: String,
    sent: Mutex<Vec<Vec<u8>>>,
}

impl Capture {
    fn new(id: &str) -> Arc<Capture> {
        Arc::new(Capture {
            id: id.to_string(),
            sent: Mutex::new(Vec::new()),
        })
    }

    fn sent(&self) -> Vec<Vec<u8>> {
        self.sent.lock().unwrap().clone()
    }
}

impl Link for Capture {
    fn id(&self) -> String {
        self.id.clone()
    }

    fn max_frame_size(&self) -> i32 {
        509
    }

    fn send(&self, frame: &[u8]) -> bool {
        self.sent.lock().unwrap().push(frame.to_vec());
        true
    }
}

/// Mensajes públicos como los anota la prueba Java (`nickname + ": " + text`).
#[derive(Default)]
struct Publics {
    with_nick: bool,
    seen: Mutex<Vec<String>>,
}

impl MeshListener for Publics {
    fn on_public_message(&self, _sender: &str, nickname: Option<&str>, text: &str) {
        let line = if self.with_nick {
            format!("{}: {text}", nickname.unwrap_or("null"))
        } else {
            text.to_string()
        };
        self.seen.lock().unwrap().push(line);
    }
}

impl Publics {
    fn all(&self) -> Vec<String> {
        self.seen.lock().unwrap().clone()
    }
}

fn node(clock: &Arc<TestClock>, seed: i64) -> Arc<MeshNode> {
    Arc::new(
        MeshNode::new(
            MeshConfig::default(),
            Arc::new(MemoryStore::new()),
            clock.clone(),
            Arc::new(SeededRandom::new(seed)),
        )
        .unwrap(),
    )
}

#[test]
fn node_accepts_and_relays_kotlin_traffic_byte_for_byte() {
    let root = resource("/vectors/neomambi-v2.json");
    let alice = &list(&root, "identities")[0];
    assert_eq!("alice", str(alice, "name"));
    let frames = list(&root["meshservice_transcript"], "frames");
    let announce = hexv(&frames[0], "wire");
    let message = hexv(&frames[4], "wire");
    let relayed_by_kotlin_bob = hexv(&frames[5], "wire");
    let msg = codec::decode(&message, false).unwrap();
    assert_eq!(message_type::MESSAGE, msg.ty);
    let clock = Arc::new(TestClock::new(msg.timestamp + 1_000));
    let carol = node(&clock, 5);
    let publics = Arc::new(Publics {
        with_nick: true,
        ..Default::default()
    });
    carol.add_listener(publics.clone());
    assert_eq!(
        ADD_OK,
        carol.add_contact(str(alice, "contact_url")).unwrap()
    );
    let from_alice = Capture::new("L1");
    let other = Capture::new("L2");
    carol.handle_link_up(from_alice.clone()).unwrap();
    carol.handle_link_up(other.clone()).unwrap();
    other.sent.lock().unwrap().clear();
    carol.handle_frame("L1", &announce).unwrap();
    let json = carol.list_contacts_json().unwrap();
    assert!(json.contains("\"present\":true"), "{json}");
    assert_eq!(
        0,
        other.sent().len(),
        "sin consentimiento no se reenvía nada"
    );
    carol
        .allow_relay(true, 1 << 20, clock.now_millis() + HOUR)
        .unwrap();
    carol.handle_frame("L1", &message).unwrap();
    assert_eq!(1, publics.all().len());
    assert!(
        publics.all()[0].starts_with(&format!("{}: ", str(alice, "nickname"))),
        "{}",
        publics.all()[0]
    );
    assert_eq!(1, other.sent().len());
    assert_eq!(
        relayed_by_kotlin_bob,
        other.sent()[0],
        "el reenvío es idéntico al de Kotlin"
    );
    assert_eq!(
        0,
        from_alice.sent().len(),
        "nunca de vuelta por el enlace de llegada"
    );
    carol.handle_frame("L1", &message).unwrap();
    assert_eq!(1, publics.all().len(), "duplicado descartado");
    // Fuera de la ventana temporal (−120 s): descartado.
    let late = Arc::new(TestClock::new(msg.timestamp + 121_000));
    let dave = node(&late, 6);
    let dave_publics = Arc::new(Publics::default());
    dave.add_listener(dave_publics.clone());
    dave.handle_frame("L1", &message).unwrap();
    assert_eq!(0, dave_publics.all().len());
}

#[test]
fn mutated_frames_never_crash_the_node() {
    let root = resource("/vectors/neomambi-v2.json");
    let mut seeds: Vec<Vec<u8>> = list(&root["meshservice_transcript"], "frames")
        .iter()
        .map(|o| hexv(o, "wire"))
        .collect();
    // Tramas 0x30 reales de dos nodos Unbound.
    let mut sim = Sim::new(30);
    let a = sim.add("A");
    let c = sim.add("C");
    sim.pair(a, c);
    sim.send(a, c, "semilla", HOUR).unwrap();
    let raw = Raw::attach(&sim.node(a));
    sim.node(a).tick().unwrap();
    seeds.extend(raw.sent());
    let alice = &list(&root, "identities")[0];
    let clock = Arc::new(TestClock::new(
        codec::decode(&seeds[0], false).unwrap().timestamp,
    ));
    let victim = node(&clock, 8);
    victim.add_contact(str(alice, "contact_url")).unwrap();
    victim
        .allow_relay(true, 1 << 20, clock.now_millis() + HOUR)
        .unwrap();
    victim.handle_link_up(Capture::new("F")).unwrap();
    let r = SeededRandom::new(99);
    let mut pick = JavaRandom::new(4);
    for i in 0..8_000 {
        let mut f = seeds[pick.next_int_bound(seeds.len() as i32) as usize].clone();
        let flips = 1 + pick.next_int_bound(4);
        for _ in 0..flips {
            let at = pick.next_int_bound(f.len() as i32) as usize;
            f[at] ^= 1 << pick.next_int_bound(8);
        }
        if pick.next_int_bound(10) == 0 {
            let n = pick.next_int_bound(f.len() as i32 + 1) as usize;
            f.truncate(n);
        }
        if pick.next_int_bound(50) == 0 {
            f = r.bytes(pick.next_int_bound(600) as usize);
        }
        victim.handle_frame("F", &f).unwrap();
        if i % 1000 == 0 {
            victim.tick().unwrap();
        }
    }
    assert_eq!(
        0,
        victim.queue_stats().unwrap().frame_errors,
        "excepciones inesperadas con tramas manipuladas"
    );
}

#[test]
fn identity_contacts_and_states_survive_restart() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("A");
    let clock = Arc::new(TestClock::new(START));
    let open = |seed: i64| {
        MeshNode::new(
            MeshConfig::default(),
            Arc::new(FileStore::open(&dir).unwrap()),
            clock.clone(),
            Arc::new(SeededRandom::new(seed)),
        )
        .unwrap()
    };
    let a = open(1);
    let c = node(&clock, 2);
    assert_eq!(ADD_OK, a.add_contact(&c.get_identity_url()).unwrap());
    let url = a.get_identity_url();
    let cid = a.list_contacts().unwrap()[0].id.clone();
    let id = a.send_local(&cid, Some(b"persistente"), HOUR).unwrap();
    let again = open(3);
    assert_eq!(url, again.get_identity_url());
    assert_eq!(cid, again.list_contacts().unwrap()[0].id);
    assert_eq!(message_state::QUEUED, again.get_message_state(&id).unwrap());
    assert_eq!(1, again.queue_stats().unwrap().own_items);
    assert_ne!(id, again.send_local(&cid, Some(b"otro"), HOUR).unwrap());
}
