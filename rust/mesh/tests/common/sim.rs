// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
//! Banco de pruebas (`Sim` de meshcore): varios `MeshNode` sobre la red en memoria
//! con reloj manual, y el enlace de laboratorio `Raw` de `MeshScenarioTest`.

use super::{SeededRandom, TestClock};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use unbound_mesh::crypto::RandomSource;
use unbound_mesh::envelope::{Envelope, LinkFrame, link_frame};
use unbound_mesh::neomambi::{Packet, PeerId, codec, message_type};
use unbound_mesh::store::{MemoryStore, PersistentStore};
use unbound_mesh::transport::{InMemoryNetwork, Link, TransportListener};
use unbound_mesh::util::Clock;
use unbound_mesh::util::java::string_hash;
use unbound_mesh::{ADD_OK, Contact, MeshConfig, MeshListener, MeshNode, NodeError};

pub const START: i64 = 1_800_000_000_000;
pub const HOUR: i64 = 3_600_000;

/// Lo que un nodo notificó (sobrevive a sus reinicios).
#[derive(Default)]
pub struct Recorder {
    pub messages: Mutex<Vec<String>>,
    pub message_ids: Mutex<Vec<String>>,
    pub identity_changes: Mutex<Vec<String>>,
    pub public_messages: Mutex<Vec<String>>,
    /// Estados por mensaje, en orden de primera aparición.
    pub states: Mutex<Vec<(String, Vec<i32>)>>,
}

impl MeshListener for Recorder {
    fn on_message(&self, _contact_id: &str, message_id: &str, body: &[u8], _sent_at: i64) {
        self.messages
            .lock()
            .unwrap()
            .push(String::from_utf8_lossy(body).into_owned());
        self.message_ids
            .lock()
            .unwrap()
            .push(message_id.to_string());
    }

    fn on_message_state(&self, message_id: &str, state: i32) {
        let mut s = self.states.lock().unwrap();
        match s.iter_mut().find(|(k, _)| k == message_id) {
            Some((_, v)) => v.push(state),
            None => s.push((message_id.to_string(), vec![state])),
        }
    }

    fn on_identity_changed(&self, contact_id: &str) {
        self.identity_changes
            .lock()
            .unwrap()
            .push(contact_id.to_string());
    }

    fn on_public_message(&self, _sender: &str, _nickname: Option<&str>, text: &str) {
        self.public_messages.lock().unwrap().push(text.to_string());
    }
}

impl Recorder {
    pub fn messages(&self) -> Vec<String> {
        self.messages.lock().unwrap().clone()
    }

    pub fn message_ids(&self) -> Vec<String> {
        self.message_ids.lock().unwrap().clone()
    }

    pub fn identity_changes(&self) -> Vec<String> {
        self.identity_changes.lock().unwrap().clone()
    }

    pub fn states_of(&self, id: &str) -> Vec<i32> {
        self.states
            .lock()
            .unwrap()
            .iter()
            .find(|(k, _)| k == id)
            .map(|(_, v)| v.clone())
            .unwrap_or_default()
    }
}

pub struct Peer {
    pub name: String,
    pub cfg: MeshConfig,
    pub store: Arc<dyn PersistentStore>,
    pub node: Arc<MeshNode>,
    pub rec: Arc<Recorder>,
}

pub struct Sim {
    pub clock: Arc<TestClock>,
    pub net: InMemoryNetwork,
    pub peers: Vec<Peer>,
    seed: i64,
}

pub type P = usize;

impl Sim {
    pub fn new(seed: i64) -> Self {
        Sim {
            clock: Arc::new(TestClock::new(START)),
            net: InMemoryNetwork::new(seed),
            peers: Vec::new(),
            seed: seed * 1000,
        }
    }

    fn boot_node(
        &mut self,
        name: &str,
        cfg: &MeshConfig,
        store: &Arc<dyn PersistentStore>,
        rec: &Arc<Recorder>,
    ) -> Arc<MeshNode> {
        self.seed += 1;
        let node = Arc::new(
            MeshNode::new(
                cfg.clone(),
                store.clone(),
                self.clock.clone(),
                Arc::new(SeededRandom::new(self.seed)),
            )
            .unwrap(),
        );
        node.add_listener(rec.clone());
        let listener: Arc<dyn TransportListener> = node.clone();
        self.net.transport(name).start(listener);
        node
    }

    pub fn add(&mut self, name: &str) -> P {
        self.add_with(name, MeshConfig::default(), Arc::new(MemoryStore::new()))
    }

    pub fn add_with(&mut self, name: &str, cfg: MeshConfig, store: Arc<dyn PersistentStore>) -> P {
        let rec = Arc::new(Recorder::default());
        let node = self.boot_node(name, &cfg, &store, &rec);
        self.peers.push(Peer {
            name: name.to_string(),
            cfg,
            store,
            node,
            rec,
        });
        self.peers.len() - 1
    }

    pub fn node(&self, p: P) -> Arc<MeshNode> {
        self.peers[p].node.clone()
    }

    pub fn rec(&self, p: P) -> Arc<Recorder> {
        self.peers[p].rec.clone()
    }

    /// Apagado brusco y arranque desde el almacén persistente.
    pub fn restart(&mut self, p: P) {
        let name = self.peers[p].name.clone();
        self.net.isolate(&name);
        self.net.pump();
        self.net.transport(&name).stop();
        let (cfg, store, rec) = (
            self.peers[p].cfg.clone(),
            self.peers[p].store.clone(),
            self.peers[p].rec.clone(),
        );
        self.peers[p].node = self.boot_node(&name, &cfg, &store, &rec);
    }

    pub fn contact_id_of(&self, p: P, other: P) -> String {
        let contacts = self.node(p).list_contacts().unwrap();
        let want = self.node(other).peer_id_hex();
        if let Some(c) = contacts.iter().find(|c| c.peer_id().hex() == want) {
            return c.id.clone();
        }
        if let Some(c) = contacts
            .iter()
            .find(|c| c.status == Contact::IDENTITY_CHANGED)
        {
            return c.id.clone();
        }
        panic!(
            "{} no tiene a {}",
            self.peers[p].name, self.peers[other].name
        );
    }

    pub fn send(&self, from: P, to: P, text: &str, ttl: i64) -> Result<String, NodeError> {
        self.node(from)
            .send_local(&self.contact_id_of(from, to), Some(text.as_bytes()), ttl)
    }

    pub fn consent(&self, p: P, quota: i64) {
        self.node(p)
            .allow_relay(true, quota, self.clock.now_millis() + 23 * HOUR)
            .unwrap();
    }

    pub fn state(&self, p: P, id: &str) -> i32 {
        self.node(p).get_message_state(id).unwrap()
    }

    /// Emparejamiento mutuo por QR.
    pub fn pair(&self, a: P, b: P) {
        assert_eq!(
            ADD_OK,
            self.node(a)
                .add_contact(&self.node(b).get_identity_url())
                .unwrap(),
            "pair a"
        );
        assert_eq!(
            ADD_OK,
            self.node(b)
                .add_contact(&self.node(a).get_identity_url())
                .unwrap(),
            "pair b"
        );
    }

    pub fn connect(&self, a: P, b: P) {
        self.net.connect(&self.peers[a].name, &self.peers[b].name);
        self.net.pump();
    }

    pub fn isolate(&self, a: P) {
        self.net.isolate(&self.peers[a].name);
    }

    /// Avanza el reloj en pasos, con tick en todos los nodos y entrega de tramas.
    pub fn run(&self, millis: i64, step: i64) {
        let mut t = 0;
        while t < millis {
            self.clock.advance(step);
            for p in &self.peers {
                p.node.tick().unwrap();
            }
            self.net.pump();
            t += step;
        }
    }

    pub fn settle(&self) {
        self.net.pump();
        self.run(30_000, 1_000);
    }
}

/// Enlace manual que captura lo que el nodo envía y permite inyectar tramas 0x30.
pub struct Raw {
    pub id: String,
    pub sent: Arc<Mutex<Vec<Vec<u8>>>>,
    pub node: Arc<MeshNode>,
    pub hop: PeerId,
}

struct RawLink {
    id: String,
    sent: Arc<Mutex<Vec<Vec<u8>>>>,
}

impl Link for RawLink {
    fn id(&self) -> String {
        self.id.clone()
    }

    fn max_frame_size(&self) -> i32 {
        65_535
    }

    fn send(&self, frame: &[u8]) -> bool {
        self.sent.lock().unwrap().push(frame.to_vec());
        true
    }
}

static RAW_COUNTER: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(1);

impl Raw {
    fn new(node: Arc<MeshNode>, id: String) -> Raw {
        let hop = PeerId::new(
            SeededRandom::new(i64::from(string_hash(&id)))
                .bytes(8)
                .try_into()
                .unwrap(),
        );
        Raw {
            id,
            sent: Arc::new(Mutex::new(Vec::new())),
            node,
            hop,
        }
    }

    fn up(&self) {
        self.node
            .handle_link_up(Arc::new(RawLink {
                id: self.id.clone(),
                sent: self.sent.clone(),
            }))
            .unwrap();
    }

    pub fn attach(node: &Arc<MeshNode>) -> Raw {
        let n = RAW_COUNTER.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let r = Raw::new(node.clone(), format!("raw-{n}"));
        r.up();
        r.sent.lock().unwrap().clear();
        r
    }

    /// Saca del nodo los sobres que ofrece (OFFER → REQUEST → ENVELOPE).
    pub fn pull(node: &Arc<MeshNode>, sim: &Sim) -> Vec<Envelope> {
        let n = RAW_COUNTER.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let r = Raw::new(node.clone(), format!("pull-{n}"));
        r.up();
        let mut ids = Vec::new();
        for f in r.frames() {
            if f.subtype == link_frame::OFFER {
                ids.extend(f.offers.iter().map(|o| o.id));
            }
        }
        r.sent.lock().unwrap().clear();
        r.inject(&link_frame::request(&ids).unwrap(), sim);
        let out = r
            .frames()
            .into_iter()
            .filter(|f| f.subtype == link_frame::ENVELOPE)
            .filter_map(|f| f.envelope)
            .collect();
        node.handle_link_down(&r.id).unwrap();
        out
    }

    pub fn push(&self, e: &Envelope, sim: &Sim) -> u8 {
        self.sent.lock().unwrap().clear();
        self.inject(&link_frame::envelope(e), sim);
        for f in self.frames() {
            if f.subtype == link_frame::HOP_ACK {
                for (i, id) in f.ids.iter().enumerate() {
                    if *id == e.id() {
                        return f.ack_codes[i];
                    }
                }
            }
        }
        panic!("sin HOP_ACK");
    }

    pub fn inject(&self, link_payload: &[u8], sim: &Sim) {
        let p = Packet::broadcast(
            message_type::UNBOUND_ENVELOPE,
            self.hop,
            link_payload.to_vec(),
            1,
            sim.clock.now_millis(),
        );
        self.node
            .handle_frame(&self.id, &codec::encode(&p).unwrap())
            .unwrap();
        sim.clock.advance(1); // packetId distinto para la siguiente inyección
    }

    pub fn frames(&self) -> Vec<LinkFrame> {
        let mut out = Vec::new();
        for w in self.sent.lock().unwrap().iter() {
            let p = codec::try_decode(w, true).expect("trama decodificable");
            if p.ty == message_type::UNBOUND_ENVELOPE {
                assert_eq!(1, p.ttl, "las tramas de la extensión son de un salto");
                assert!(codec::try_decode(w, false).is_none());
                out.push(link_frame::decode(p.payload()).unwrap());
            }
        }
        out
    }

    pub fn sent(&self) -> Vec<Vec<u8>> {
        self.sent.lock().unwrap().clone()
    }
}

/// Para depurar: nombre → índice.
pub fn index(sim: &Sim) -> HashMap<String, P> {
    sim.peers
        .iter()
        .enumerate()
        .map(|(i, p)| (p.name.clone(), i))
        .collect()
}
