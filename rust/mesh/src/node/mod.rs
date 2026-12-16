// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
//! Nodo de malla de Unbound (`MeshNode` de meshcore): compatibilidad Neo Mambí
//! (ANNOUNCE firmado, mensajes públicos, Noise XX en vivo, fragmentos, relé con
//! consentimiento) y extensión 0x30 de entrega diferida con almacenamiento y
//! reenvío, recibos autenticados y persistencia.
//!
//! Hilos: todas las operaciones se serializan con un único cerrojo. Los envíos a
//! los enlaces y los avisos a los oyentes se acumulan durante la operación y se
//! ejecutan al soltarlo, aunque la operación falle, como en meshcore.
//!
//! Paridad: el orden de consumo de aleatoriedad, de llamadas al almacén y de
//! eventos es el de la versión Java (incluido el orden de iteración de su
//! `HashMap` de estados, ver [`crate::util::java::JavaStringHashMap`]).

mod config;
mod contact;
mod error;
mod identity;
mod json;
pub mod message_state;
mod records;
mod seen_set;
mod sf_queue;

pub use config::MeshConfig;
pub use contact::Contact;
pub use error::{MeshError, NodeError, Reason, RuntimeKind};
pub use identity::Identity;

use crate::crypto::{RandomSource, random_array};
use crate::envelope::{self, Envelope, OfferEntry, link_frame, sealing, tokens};
use crate::error::Error;
use crate::neomambi::{
    Announcement, ContactUrl, FragmentPayload, FragmentReassembler, NoisePayload,
    NoiseSessionManager, Packet, PacketDeduplicator, PeerId, PrivateMessage, SessionState, codec,
    fragmenter, message_type, protocol, relay_rule, signing,
};
use crate::store::PersistentStore;
use crate::transport::{Link, TransportListener};
use crate::util::bytes::{from_utf8, is_valid_utf8, utf8};
use crate::util::java::{self, JavaStringHashMap};
use crate::util::{Clock, hex};
use error::{Fail, Fr};
use hashlink::{LinkedHashMap, LinkedHashSet};
use records::{OutboundRecord, QueueItem, RelayPolicy};
use seen_set::{SeenError, SeenSet};
use sf_queue::{Admission, StoreForwardQueue};
use std::any::Any;
use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::{Arc, Mutex, MutexGuard, RwLock};
use zeroize::Zeroizing;

/// Resultado de `add_contact`.
pub const ADD_OK: i32 = 0;
pub const ADD_ALREADY_KNOWN: i32 = 1;
pub const ADD_INVALID: i32 = 2;
/// La tarjeta coincide en parte (clave Noise, de firma o nombre) con un contacto
/// verificado: posible reinstalación o suplantación. El contacto queda en
/// IDENTITY_CHANGED y se avisa; no se cifra para la clave nueva sin verificar.
pub const ADD_KEY_CHANGED: i32 = 3;
pub const ADD_SELF: i32 = 4;

/// Un msg1 de XX mide 32 bytes; msg2, 96: menos de esto es un msg1 cruzado.
const NOISE_MSG2_MIN_SIZE: usize = 80;
const MAX_BUFFERED_ENCRYPTED: usize = 16;
const MAX_PENDING_PEERS: usize = 64;
const BUFFERED_TTL_MS: i64 = 30_000;
const TOKEN_PAST_HOURS: i64 = 25;
const TOKEN_FUTURE_HOURS: i64 = 1;

/// Oyente de eventos del nodo (`MeshListener`). Se llama sin el cerrojo tomado.
pub trait MeshListener: Send + Sync {
    /// Mensaje privado entregado (sobre diferido o Noise en vivo), una sola vez.
    fn on_message(&self, _contact_id: &str, _message_id: &str, _body: &[u8], _sent_at_millis: i64) {
    }
    /// Cambio de estado de un mensaje propio.
    fn on_message_state(&self, _message_id: &str, _state: i32) {}
    /// Un contacto presentó otra identidad: verificar en persona.
    fn on_identity_changed(&self, _contact_id: &str) {}
    /// Mensaje público de Neo Mambí (MESSAGE en claro, firmado si el emisor lo anuncia).
    fn on_public_message(&self, _sender_peer_id_hex: &str, _nickname: Option<&str>, _text: &str) {}
}

/// Marca de pánico "fatal": equivale a un `java.lang.Error`, que meshcore no
/// captura (ni despacha lo pendiente ni lo cuenta como trama errónea). La usa la
/// fachada JNI cuando un callback Java lanza un `Error`.
pub struct FatalUnwind(pub Box<dyn Any + Send>);

fn is_fatal(payload: &(dyn Any + Send)) -> bool {
    payload.is::<FatalUnwind>()
}

/// Estadísticas de la cola (`QueueStats`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QueueStats {
    pub own_items: i32,
    pub relay_items: i32,
    pub total_bytes: i64,
    pub relay_bytes: i64,
    pub seen_ids: i32,
    pub relaying: bool,
    pub storage_errors: i64,
    /// Tramas que provocaron un error interno inesperado (debe ser 0).
    pub frame_errors: i64,
}

enum Event {
    Message {
        contact_id: String,
        message_id: String,
        body: Vec<u8>,
        sent_at: i64,
    },
    MessageState {
        message_id: String,
        state: i32,
    },
    IdentityChanged {
        contact_id: String,
    },
    PublicMessage {
        sender: String,
        nickname: Option<String>,
        text: String,
    },
}

struct LinkState {
    link: Arc<dyn Link>,
    hop_id: PeerId,
    offered_at: HashMap<String, i64>,
}

impl LinkState {
    fn threshold(&self, cfg: &MeshConfig) -> i32 {
        cfg.fragment_threshold.min(self.link.max_frame_size())
    }
}

/// Trama pendiente de enviar al soltar el cerrojo.
type Outgoing = (Arc<dyn Link>, Arc<[u8]>);

/// Enlace + identificador de salto para enviar tramas de la extensión.
#[derive(Clone)]
struct LinkRef {
    link: Arc<dyn Link>,
    hop_id: PeerId,
}

struct PeerEntry {
    nickname: String,
    noise_key: [u8; 32],
    signing_key: [u8; 32],
    capabilities: i32,
    last_seen: i64,
}

struct Buffered {
    packet: Packet,
    at: i64,
}

/// Estado protegido por el cerrojo.
struct State {
    cfg: MeshConfig,
    store: Arc<dyn PersistentStore>,
    clock: Arc<dyn Clock>,
    random: Arc<dyn RandomSource>,
    me: Identity,

    contacts: LinkedHashMap<String, Contact>,
    contact_by_peer: HashMap<PeerId, String>,
    pair_keys: HashMap<String, Zeroizing<[u8; 32]>>,
    token_index: HashMap<String, String>,
    token_index_hour: i64,

    policy: RelayPolicy,
    queue: StoreForwardQueue,
    outbound: JavaStringHashMap<OutboundRecord>,
    seen: SeenSet,
    live_seen: LinkedHashSet<String>,

    links: LinkedHashMap<String, LinkState>,
    dedup: PacketDeduplicator,
    reassembler: FragmentReassembler,
    sessions: NoiseSessionManager,
    peers: LinkedHashMap<PeerId, PeerEntry>,
    pending_encrypted: LinkedHashMap<PeerId, Vec<Buffered>>,

    outbox: Vec<Outgoing>,
    events: Vec<Event>,

    discovery_enabled: bool,
    discovery_until: i64,
    last_announce: i64,
    storage_errors: i64,
    frame_errors: i64,
}

/// Nodo de malla.
pub struct MeshNode {
    state: Mutex<State>,
    listeners: RwLock<Vec<Arc<dyn MeshListener>>>,
    peer_id_hex: String,
    identity_url: String,
    fingerprint: String,
}

impl From<SeenError> for Fail {
    fn from(e: SeenError) -> Self {
        match e {
            SeenError::Store(s) => Fail::from(s),
            SeenError::Runtime(r) => Fail::from(r),
        }
    }
}

impl MeshNode {
    /// Abre (o crea) el nodo sobre el almacén. Una identidad nueva consume 64 bytes
    /// de `random`. Los registros ilegibles se cuentan en `storage_errors`.
    pub fn new(
        config: MeshConfig,
        store: Arc<dyn PersistentStore>,
        clock: Arc<dyn Clock>,
        random: Arc<dyn RandomSource>,
    ) -> Result<MeshNode, NodeError> {
        Self::open(config, store, clock, random).map_err(Fail::into_node_error)
    }

    fn open(
        cfg: MeshConfig,
        store: Arc<dyn PersistentStore>,
        clock: Arc<dyn Clock>,
        random: Arc<dyn RandomSource>,
    ) -> Fr<MeshNode> {
        let me = match store.read("identity")? {
            None => {
                let generated = Identity::generate(&*random);
                store.write("identity", &generated.encode())?;
                generated
            }
            Some(b) => Identity::decode(&b)?,
        };
        let sessions = NoiseSessionManager::new(me.noise.clone(), Some(random.clone()));
        let policy = RelayPolicy::decode(store.read("policy")?.as_deref())?;
        let mut seen = SeenSet::new(cfg.max_seen_ids);
        seen.load(&*store)?;
        let peer_id_hex = me.peer_id.hex();
        let identity_url = ContactUrl::of(
            &me.noise_public(),
            Some(&me.signing_public()),
            cfg.nickname.as_deref(),
        )
        .encode();
        let fingerprint = hex::encode(&PeerId::fingerprint(&me.noise_public()));
        let mut st = State {
            cfg,
            store: store.clone(),
            clock,
            random,
            me,
            contacts: LinkedHashMap::new(),
            contact_by_peer: HashMap::new(),
            pair_keys: HashMap::new(),
            token_index: HashMap::new(),
            token_index_hour: i64::MIN,
            policy,
            queue: StoreForwardQueue::default(),
            outbound: JavaStringHashMap::new(),
            seen,
            live_seen: LinkedHashSet::new(),
            links: LinkedHashMap::new(),
            dedup: PacketDeduplicator::default(),
            reassembler: FragmentReassembler::default(),
            sessions,
            peers: LinkedHashMap::new(),
            pending_encrypted: LinkedHashMap::new(),
            outbox: Vec::new(),
            events: Vec::new(),
            discovery_enabled: false,
            discovery_until: 0,
            last_announce: i64::MIN / 2,
            storage_errors: 0,
            frame_errors: 0,
        };
        for key in store.list("c.")? {
            let Some(b) = store.read(&key)? else { continue };
            match Contact::decode(&b) {
                Ok(c) => match st.index_contact(c) {
                    Ok(()) => {}
                    Err(Error::Crypto(_)) => st.storage_errors += 1,
                    Err(e) => return Err(e.into()),
                },
                Err(Error::Wire(_)) => st.storage_errors += 1,
                Err(e) => return Err(e.into()),
            }
        }
        for key in store.list("q.")? {
            let Some(b) = store.read(&key)? else { continue };
            match QueueItem::decode(&b) {
                Ok(q) => st.queue.put(q),
                Err(Error::Wire(_)) => {
                    store.delete(&key)?;
                    st.storage_errors += 1;
                }
                Err(e) => return Err(e.into()),
            }
        }
        for key in store.list("o.")? {
            let Some(b) = store.read(&key)? else { continue };
            match OutboundRecord::decode(&key[2..], &b) {
                Ok(r) => {
                    st.outbound.insert(r.id.clone(), r);
                }
                Err(Error::Wire(_)) => st.storage_errors += 1,
                Err(e) => return Err(e.into()),
            }
        }
        Ok(MeshNode {
            state: Mutex::new(st),
            listeners: RwLock::new(Vec::new()),
            peer_id_hex,
            identity_url,
            fingerprint,
        })
    }

    // ------------------------------------------------------------------ API

    pub fn add_listener(&self, l: Arc<dyn MeshListener>) {
        self.listeners
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .push(l);
    }

    /// Quita la primera aparición del oyente (comparación por identidad).
    pub fn remove_listener(&self, l: &Arc<dyn MeshListener>) {
        let mut ls = self.listeners.write().unwrap_or_else(|e| e.into_inner());
        if let Some(i) = ls.iter().position(|x| Arc::ptr_eq(x, l)) {
            ls.remove(i);
        }
    }

    pub fn peer_id_hex(&self) -> String {
        self.peer_id_hex.clone()
    }

    /// Tarjeta QR propia (formato neomambi://contact, con clave de firma).
    pub fn get_identity_url(&self) -> String {
        self.identity_url.clone()
    }

    /// Huella completa (64 hex) para verificar en persona.
    pub fn fingerprint(&self) -> String {
        self.fingerprint.clone()
    }

    /// Encola un mensaje para un contacto verificado. Devuelve el ID (32 hex) del sobre.
    /// `body = None` equivale al `null` de Java.
    pub fn send_local(
        &self,
        contact_id: &str,
        body: Option<&[u8]>,
        ttl_millis: i64,
    ) -> Result<String, NodeError> {
        self.locked_checked(|st| st.do_send_local(contact_id, body, ttl_millis))
    }

    pub fn get_message_state(&self, message_id: &str) -> Result<i32, NodeError> {
        self.locked(|st| {
            Ok(st
                .outbound
                .get(message_id)
                .map_or(message_state::UNKNOWN, |r| r.state))
        })
    }

    /// Consentimiento de relé (§7.1): cuota y caducidad; al revocarlo se borra lo ajeno.
    pub fn allow_relay(
        &self,
        enabled: bool,
        quota_bytes: i64,
        expires_at_millis: i64,
    ) -> Result<(), NodeError> {
        self.locked(|st| {
            st.policy.enabled = enabled;
            st.policy.quota_bytes = quota_bytes.min(st.cfg.profile_queue_bytes).max(0);
            st.policy.expires_at = expires_at_millis;
            st.store.write("policy", &st.policy.encode())?;
            if !st.policy.consent_active(st.clock.now_millis()) {
                st.purge_relay_items()?;
            } else {
                st.shrink_relay_items(st.policy.quota_bytes)?;
                st.offer_all()?;
            }
            Ok(())
        })
    }

    /// Estado de batería (§8): por debajo del umbral no se acepta ni se reenvía.
    pub fn set_battery_level(&self, percent: i32, charging: bool) -> Result<(), NodeError> {
        self.locked(|st| {
            st.policy.battery_percent = percent;
            st.policy.charging = charging;
            Ok(())
        })
    }

    /// Revoca un contacto: cancela sus pendientes y olvida sus claves.
    pub fn revoke_peer(&self, contact_id: &str) -> Result<bool, NodeError> {
        self.locked(|st| {
            let Some(c) = st.contacts.get(contact_id) else {
                return Ok(false);
            };
            let pid = c.peer_id();
            st.sessions.remove(&pid);
            st.pending_encrypted.remove(&pid);
            st.purge_own_items_for(contact_id)?;
            st.contacts.remove(contact_id);
            st.contact_by_peer.remove(&pid);
            st.pair_keys.remove(contact_id);
            st.token_index_hour = i64::MIN;
            st.store.delete(&format!("c.{contact_id}"))?;
            Ok(true)
        })
    }

    /// Visibilidad: anuncia la presencia (ANNOUNCE firmado) hasta `until_millis`.
    pub fn set_discovery_enabled(&self, enabled: bool, until_millis: i64) -> Result<(), NodeError> {
        self.locked(|st| {
            st.discovery_enabled = enabled;
            st.discovery_until = until_millis;
            if st.discovery_active(st.clock.now_millis()) {
                st.announce()?;
            }
            Ok(())
        })
    }

    pub fn is_discovery_active(&self) -> Result<bool, NodeError> {
        self.locked(|st| Ok(st.discovery_active(st.clock.now_millis())))
    }

    /// Añade un contacto desde su tarjeta QR (emparejamiento mutuo). Ver `ADD_*`.
    pub fn add_contact(&self, contact_url: &str) -> Result<i32, NodeError> {
        self.locked(|st| st.do_add_contact(contact_url, false))
    }

    /// Como `add_contact`, pero el usuario confirmó que es otra persona con el mismo
    /// nombre: solo una coincidencia de claves cuenta como cambio de identidad.
    pub fn add_contact_as_new(&self, contact_url: &str) -> Result<i32, NodeError> {
        self.locked(|st| st.do_add_contact(contact_url, true))
    }

    /// Nueva verificación tras un cambio de identidad: se fija la clave nueva.
    pub fn confirm_identity_change(&self, contact_id: &str) -> Result<bool, NodeError> {
        self.locked(|st| {
            let Some(c) = st.contacts.get(contact_id).cloned() else {
                return Ok(false);
            };
            if c.status != Contact::IDENTITY_CHANGED || c.pending_noise_key().is_none() {
                return Ok(false);
            }
            st.sessions.remove(&c.peer_id());
            st.contact_by_peer.remove(&c.peer_id());
            st.save_contact(c.with_confirmed_change())?;
            Ok(true)
        })
    }

    pub fn list_contacts(&self) -> Result<Vec<Contact>, NodeError> {
        self.locked(|st| Ok(st.contacts.values().cloned().collect()))
    }

    /// Par Noise propio, para los canales de salida por la malla
    /// ([`crate::egress`]): la misma clave que ya conocen los contactos.
    pub fn noise_key_pair(&self) -> Result<crate::crypto::X25519KeyPair, NodeError> {
        self.locked(|st| Ok(st.me.noise_key_pair().clone()))
    }

    /// Claves Noise de los contactos verificados (los únicos que pueden usar
    /// este teléfono como pasarela, o servirle de pasarela).
    pub fn verified_noise_keys(&self) -> Result<Vec<[u8; 32]>, NodeError> {
        self.locked(|st| {
            Ok(st
                .contacts
                .values()
                .filter(|c| c.status == Contact::VERIFIED)
                .map(Contact::noise_key)
                .collect())
        })
    }

    /// Contactos en JSON para la interfaz (sin claves privadas).
    pub fn list_contacts_json(&self) -> Result<String, NodeError> {
        self.locked(|st| {
            let mut sb = String::from("[");
            let now = st.clock.now_millis();
            let mut first = true;
            for c in st.contacts.values() {
                if !first {
                    sb.push(',');
                }
                first = false;
                let present = st
                    .peers
                    .get(&c.peer_id())
                    .is_some_and(|pe| now.wrapping_sub(pe.last_seen) <= protocol::PEER_TIMEOUT_MS);
                sb.push_str(&c.to_json(present));
            }
            sb.push(']');
            Ok(sb)
        })
    }

    /// Borra la cola local (propios → REJECTED; ajenos descartados).
    pub fn purge_queue(&self) -> Result<(), NodeError> {
        self.locked(|st| {
            for id in st.queue.ids() {
                st.drop_item(&id, message_state::REJECTED)?;
            }
            Ok(())
        })
    }

    /// Mantenimiento periódico: caducidad, purgas, anuncios y reintentos.
    pub fn tick(&self) -> Result<(), NodeError> {
        self.locked(|st| {
            let now = st.clock.now_millis();
            st.expire(now)?;
            if st.discovery_active(now)
                && now.wrapping_sub(st.last_announce) >= st.cfg.announce_interval_ms
            {
                st.announce()?;
            }
            st.offer_all()?;
            Ok(())
        })
    }

    /// Despedida ordenada: LEAVE firmado si se estaba anunciando.
    pub fn shutdown(&self) -> Result<(), NodeError> {
        self.locked(|st| {
            if st.discovery_active(st.clock.now_millis()) {
                let leave = Packet::broadcast(
                    message_type::LEAVE,
                    st.me.peer_id,
                    Vec::new(),
                    protocol::DEFAULT_TTL,
                    st.clock.now_millis(),
                );
                let signed = signing::sign(&leave, st.me.signing_seed());
                st.send_own(&signed)?;
            }
            Ok(())
        })
    }

    pub fn queue_stats(&self) -> Result<QueueStats, NodeError> {
        self.locked(|st| {
            let mut own = 0;
            let mut relay = 0;
            for q in st.queue.values() {
                if q.is_own() {
                    own += 1;
                } else {
                    relay += 1;
                }
            }
            Ok(QueueStats {
                own_items: own,
                relay_items: relay,
                total_bytes: st.queue.total_bytes(),
                relay_bytes: st.queue.relay_bytes(),
                seen_ids: st.seen.size() as i32,
                relaying: st.policy.relay_allowed(st.clock.now_millis(), &st.cfg),
                storage_errors: st.storage_errors,
                frame_errors: st.frame_errors,
            })
        })
    }

    /// Estadísticas en JSON para la interfaz.
    pub fn queue_stats_json(&self) -> Result<String, NodeError> {
        let q = self.queue_stats()?;
        Ok(format!(
            "{{\"ownItems\":{},\"relayItems\":{},\"totalBytes\":{},\"relayBytes\":{},\"relaying\":{}}}",
            q.own_items, q.relay_items, q.total_bytes, q.relay_bytes, q.relaying
        ))
    }

    // ------------------------------------------------------------------ transporte

    /// `onLinkUp` con el error que meshcore lanzaría.
    pub fn handle_link_up(&self, link: Arc<dyn Link>) -> Result<(), NodeError> {
        self.locked(|st| {
            let id = link.id();
            let hop = PeerId::new(random_array::<8>(&*st.random));
            st.links.replace(
                id,
                LinkState {
                    link,
                    hop_id: hop,
                    offered_at: HashMap::new(),
                },
            );
            if st.discovery_active(st.clock.now_millis()) {
                st.announce()?;
            }
            st.offer_all()?;
            Ok(())
        })
    }

    pub fn handle_link_down(&self, link_id: &str) -> Result<(), NodeError> {
        self.locked(|st| {
            st.links.remove(link_id);
            // Las sesiones dependen del camino: se rehacen al reconectar.
            st.sessions.clear();
            st.pending_encrypted.clear();
            for q in st.queue.values_mut() {
                q.answered_by.remove(link_id);
            }
            Ok(())
        })
    }

    /// `onFrame`: los errores de almacenamiento y los internos se cuentan, no salen.
    pub fn handle_frame(&self, link_id: &str, frame: &[u8]) -> Result<(), NodeError> {
        self.locked(|st| {
            match catch_unwind(AssertUnwindSafe(|| st.handle_frame(link_id, frame))) {
                Ok(Ok(())) => {}
                Ok(Err(Fail::Io(_))) => st.storage_errors += 1,
                Ok(Err(_)) => st.frame_errors += 1,
                Err(p) if is_fatal(&*p) => resume_unwind(p),
                // Un fallo interno con una trama no debe tumbar el nodo.
                Err(_) => st.frame_errors += 1,
            }
            Ok(())
        })
    }

    /// `onFrame(linkId, null)` de meshcore: el `NullPointerException` de la
    /// decodificación se cuenta como trama errónea. Solo para la fachada JNI.
    #[doc(hidden)]
    pub fn handle_null_frame(&self) -> Result<(), NodeError> {
        self.locked(|st| {
            st.frame_errors += 1;
            Ok(())
        })
    }

    // ------------------------------------------------------------------ cerrojo

    fn lock_state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn locked<T>(&self, body: impl FnOnce(&mut State) -> Fr<T>) -> Result<T, NodeError> {
        match self.locked_checked(body) {
            Err(NodeError::Mesh(m)) => Err(NodeError::runtime(
                RuntimeKind::IllegalState,
                format!("{}: {}", m.reason.name(), m.message),
            )),
            other => other,
        }
    }

    fn locked_checked<T>(&self, body: impl FnOnce(&mut State) -> Fr<T>) -> Result<T, NodeError> {
        let (result, out, events) = {
            let mut st = self.lock_state();
            let r = catch_unwind(AssertUnwindSafe(|| body(&mut st)));
            if let Err(p) = &r
                && is_fatal(&**p)
            {
                drop(st);
                let Err(p) = r else { unreachable!() };
                resume_unwind(p);
            }
            let out = std::mem::take(&mut st.outbox);
            let events = std::mem::take(&mut st.events);
            (r, out, events)
        };
        for (link, frame) in out {
            link.send(&frame);
        }
        for e in events {
            self.dispatch(e);
        }
        match result {
            Err(p) => resume_unwind(p),
            Ok(Ok(v)) => Ok(v),
            Ok(Err(Fail::Mesh(m))) => Err(NodeError::Mesh(m)),
            Ok(Err(Fail::Io(_))) => Err(NodeError::Mesh(MeshError::new(
                Reason::Storage,
                "error de almacenamiento",
            ))),
            Ok(Err(Fail::Runtime(kind, message))) => Err(NodeError::Runtime { kind, message }),
        }
    }

    fn dispatch(&self, e: Event) {
        let ls: Vec<Arc<dyn MeshListener>> = self
            .listeners
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        for l in ls {
            match &e {
                Event::Message {
                    contact_id,
                    message_id,
                    body,
                    sent_at,
                } => l.on_message(contact_id, message_id, body, *sent_at),
                Event::MessageState { message_id, state } => l.on_message_state(message_id, *state),
                Event::IdentityChanged { contact_id } => l.on_identity_changed(contact_id),
                Event::PublicMessage {
                    sender,
                    nickname,
                    text,
                } => l.on_public_message(sender, nickname.as_deref(), text),
            }
        }
    }
}

/// Los errores de los callbacks del transporte se descartan aquí (en meshcore
/// llegarían al transporte); `handle_*` los devuelve.
impl TransportListener for MeshNode {
    fn on_link_up(&self, link: Arc<dyn Link>) {
        let _ = self.handle_link_up(link);
    }

    fn on_link_down(&self, link_id: &str) {
        let _ = self.handle_link_down(link_id);
    }

    fn on_frame(&self, link_id: &str, frame: &[u8]) {
        let _ = self.handle_frame(link_id, frame);
    }
}

impl State {
    fn now(&self) -> i64 {
        self.clock.now_millis()
    }

    // ------------------------------------------------------------------ envío local

    fn do_send_local(
        &mut self,
        contact_id: &str,
        body: Option<&[u8]>,
        ttl_millis: i64,
    ) -> Fr<String> {
        let body = match body {
            Some(b) if b.len() <= sealing::MAX_BODY => b,
            _ => {
                return Err(Fail::mesh(
                    Reason::InvalidArgument,
                    format!("cuerpo vacío o > {}", sealing::MAX_BODY),
                ));
            }
        };
        if ttl_millis <= 0 || ttl_millis > envelope::MAX_LIFETIME_MS {
            return Err(Fail::mesh(
                Reason::InvalidArgument,
                "caducidad fuera de (0, 24 h]",
            ));
        }
        let Some(c) = self.contacts.get(contact_id).cloned() else {
            return Err(Fail::mesh(Reason::UnknownContact, "contacto desconocido"));
        };
        if c.status != Contact::VERIFIED {
            return Err(Fail::mesh(
                Reason::IdentityChanged,
                "la identidad del contacto cambió: verificar",
            ));
        }
        let now = self.now();
        let id = random_array::<{ envelope::ID_SIZE }>(&*self.random);
        let payload = sealing::message_payload(now, body)?;
        let env = self.seal(&c, id, now.wrapping_add(ttl_millis), &payload, now)?;
        let id_hex = env.id_hex();
        let expires_at = env.expires_at;
        let item = QueueItem::new(QueueItem::OWN_MESSAGE, env, "", contact_id, now);
        let (key, encoded) = (item.key(), item.encode()?);
        let mut evicted = Vec::new();
        if self.queue.admit(item, &self.cfg, i64::MAX, &mut evicted) != Admission::Accepted {
            return Err(Fail::mesh(Reason::QueueFull, "cola llena"));
        }
        let persisted = (|| -> Fr<()> {
            self.store.write(&key, &encoded)?;
            let rec = OutboundRecord {
                id: id_hex.clone(),
                contact_id: contact_id.to_string(),
                state: message_state::QUEUED,
                expires_at,
                updated_at: now,
            };
            self.store.write(&rec.key(), &rec.encode()?)?;
            self.outbound.insert(id_hex.clone(), rec);
            self.seen.add(&*self.store, &id_hex, expires_at)?;
            Ok(())
        })();
        match persisted {
            Ok(()) => {}
            Err(Fail::Io(_)) => {
                self.queue.remove(&id_hex);
                return Err(Fail::mesh(Reason::Storage, "no se pudo persistir"));
            }
            Err(e) => return Err(e),
        }
        for v in evicted {
            self.store.delete(&v.key())?;
        }
        self.events.push(Event::MessageState {
            message_id: id_hex.clone(),
            state: message_state::QUEUED,
        });
        self.offer_all()?;
        if self.cfg.live_noise_delivery && is_valid_utf8(body) {
            self.send_live(&c, &id_hex, &from_utf8(body), now)?;
        }
        Ok(id_hex)
    }

    fn seal(
        &self,
        c: &Contact,
        id: [u8; 16],
        expires_at: i64,
        payload: &[u8],
        now: i64,
    ) -> Fr<Envelope> {
        let pk = self
            .pair_keys
            .get(&c.id)
            .ok_or_else(|| Fail::npe("pairKey"))?;
        let token = tokens::token(pk, &c.noise_key(), tokens::epoch_hour(now));
        let max_hops = self.cfg.max_hops;
        let header = Envelope::header_of(&id, &token, expires_at, max_hops as u8);
        let ct = sealing::seal(
            self.me.noise_key_pair(),
            &c.noise_key(),
            &header,
            payload,
            self.random.clone(),
        )?;
        Ok(Envelope::new(
            id, token, expires_at, max_hops, max_hops, ct,
        )?)
    }

    fn queue_receipt(&mut self, c: &Contact, ref_id: &[u8; 16], now: i64) -> Fr<()> {
        let id = random_array::<{ envelope::ID_SIZE }>(&*self.random);
        let payload = sealing::receipt_payload(ref_id, now);
        let env = self.seal(
            c,
            id,
            now.wrapping_add(self.cfg.receipt_lifetime_ms),
            &payload,
            now,
        )?;
        let (id_hex, expires_at) = (env.id_hex(), env.expires_at);
        let item = QueueItem::new(QueueItem::OWN_RECEIPT, env, "", &c.id, now);
        let (key, encoded) = (item.key(), item.encode()?);
        let mut evicted = Vec::new();
        if self.queue.admit(item, &self.cfg, i64::MAX, &mut evicted) != Admission::Accepted {
            return Ok(());
        }
        self.store.write(&key, &encoded)?;
        self.seen.add(&*self.store, &id_hex, expires_at)?;
        for v in evicted {
            self.store.delete(&v.key())?;
        }
        Ok(())
    }

    // ------------------------------------------------------------------ contactos

    fn do_add_contact(&mut self, url: &str, ignore_nickname: bool) -> Fr<i32> {
        let Some(u) = ContactUrl::parse_verified(url) else {
            return Ok(ADD_INVALID);
        };
        if u.signing_key_hex.is_none() {
            return Ok(ADD_INVALID);
        }
        let (Some(nk), Some(sk)) = (u.noise_key(), u.signing_key()) else {
            return Ok(ADD_INVALID);
        };
        if nk == self.me.noise_public() {
            return Ok(ADD_SELF);
        }
        let nick = java::strip(&u.nickname).to_string();
        let snapshot: Vec<Contact> = self.contacts.values().cloned().collect();
        for c in snapshot {
            if c.status == Contact::IDENTITY_CHANGED
                && c.pending_noise_key() == Some(nk)
                && c.pending_signing_key() == Some(sk)
            {
                // Se escaneó en persona la tarjeta con las claves nuevas: es la nueva verificación.
                self.sessions.remove(&c.peer_id());
                self.contact_by_peer.remove(&c.peer_id());
                self.save_contact(c.with_confirmed_change())?;
                return Ok(ADD_ALREADY_KNOWN);
            }
            let same_noise = c.noise_key() == nk;
            let same_sign = c.signing_key() == sk;
            let same_nick = !ignore_nickname
                && !nick.is_empty()
                && nick != protocol::FALLBACK_NICKNAME
                && nick == c.nickname;
            if same_noise && same_sign {
                if c.status == Contact::IDENTITY_CHANGED {
                    self.save_contact(c.with_reverified())?;
                }
                return Ok(ADD_ALREADY_KNOWN);
            }
            if same_noise || same_sign || same_nick {
                self.flag_identity_changed(&c, nk, sk)?;
                return Ok(ADD_KEY_CHANGED);
            }
        }
        let id = hex::encode(&random_array::<16>(&*self.random));
        let nickname = if nick.is_empty() {
            protocol::FALLBACK_NICKNAME.to_string()
        } else {
            nick
        };
        let c = Contact::new(
            id,
            nickname,
            nk,
            sk,
            Contact::VERIFIED,
            None,
            None,
            self.now(),
        );
        if tokens::pair_key(
            self.me.noise_key_pair().private_key(),
            &self.me.noise_public(),
            &nk,
        )
        .is_err()
        {
            return Ok(ADD_INVALID);
        }
        self.save_contact(c)?;
        Ok(ADD_OK)
    }

    fn save_contact(&mut self, c: Contact) -> Fr<()> {
        self.store.write(&format!("c.{}", c.id), &c.encode()?)?;
        match self.index_contact(c) {
            Ok(()) => Ok(()),
            Err(Error::Crypto(_)) => Err(Fail::Io("clave de contacto inválida".into())),
            Err(e) => Err(e.into()),
        }
    }

    fn index_contact(&mut self, c: Contact) -> crate::error::Result<()> {
        let id = c.id.clone();
        let pid = c.peer_id();
        let nk = c.noise_key();
        self.contacts.replace(id.clone(), c);
        self.contact_by_peer.insert(pid, id.clone());
        let pk = tokens::pair_key(
            self.me.noise_key_pair().private_key(),
            &self.me.noise_public(),
            &nk,
        )?;
        self.pair_keys.insert(id, pk);
        self.token_index_hour = i64::MIN;
        Ok(())
    }

    /// Marca el contacto como IDENTITY_CHANGED: cancela lo pendiente y avisa. La
    /// clave fijada no cambia hasta verificar.
    fn flag_identity_changed(
        &mut self,
        c: &Contact,
        new_noise: [u8; 32],
        new_signing: [u8; 32],
    ) -> Fr<()> {
        let flagged = c.with_identity_change(new_noise, new_signing);
        self.store
            .write(&format!("c.{}", c.id), &flagged.encode()?)?;
        self.contacts.replace(c.id.clone(), flagged);
        self.sessions.remove(&c.peer_id());
        self.pending_encrypted.remove(&c.peer_id());
        self.purge_own_items_for(&c.id)?;
        self.token_index_hour = i64::MIN;
        self.events.push(Event::IdentityChanged {
            contact_id: c.id.clone(),
        });
        Ok(())
    }

    fn contact_for(&self, p: &PeerId) -> Option<&Contact> {
        let id = self.contact_by_peer.get(p)?;
        self.contacts.get(id)
    }

    /// Índice destino → contacto para las horas recientes (los sobres viven ≤ 24 h).
    fn refresh_token_index(&mut self, now: i64) -> Fr<()> {
        let hour = tokens::epoch_hour(now);
        if hour == self.token_index_hour {
            return Ok(());
        }
        self.token_index.clear();
        let my_public = self.me.noise_public();
        for c in self.contacts.values() {
            let k = self
                .pair_keys
                .get(&c.id)
                .ok_or_else(|| Fail::npe("pairKey"))?;
            let mut h = hour.wrapping_sub(TOKEN_PAST_HOURS);
            let end = hour.wrapping_add(TOKEN_FUTURE_HOURS);
            while h <= end {
                self.token_index
                    .insert(hex::encode(&tokens::token(k, &my_public, h)), c.id.clone());
                h = h.wrapping_add(1);
            }
        }
        self.token_index_hour = hour;
        Ok(())
    }

    // ------------------------------------------------------------------ recepción

    fn handle_frame(&mut self, link_id: &str, frame: &[u8]) -> Fr<()> {
        let Some(p) = codec::try_decode(frame, self.cfg.unbound_extensions) else {
            return Ok(());
        };
        if p.sender == self.me.peer_id {
            return Ok(());
        }
        if self.dedup.should_drop(&p.packet_id()) {
            return Ok(());
        }
        let now = self.now();
        if !self.is_extension_frame(&p) && !protocol::timestamp_acceptable(p.timestamp, now) {
            return Ok(());
        }
        self.handle_packet(link_id, p, now, true)
    }

    /// Las tramas 0x30 (y sus fragmentos de un salto) no llevan reloj fiable: la
    /// caducidad del sobre la valida la política.
    fn is_extension_frame(&self, p: &Packet) -> bool {
        if !self.cfg.unbound_extensions {
            return false;
        }
        if p.ty == message_type::UNBOUND_ENVELOPE {
            return true;
        }
        if p.ty != message_type::FRAGMENT || p.ttl > 1 {
            return false;
        }
        FragmentPayload::decode(p.payload(), true)
            .map(|f| f.original_type == message_type::UNBOUND_ENVELOPE)
            .unwrap_or(false)
    }

    fn handle_packet(&mut self, link_id: &str, p: Packet, now: i64, may_relay: bool) -> Fr<()> {
        let for_me = p.recipient == Some(self.me.peer_id);
        let broadcast = p.recipient.is_none();
        if message_type::is_plain_content(p.ty) && !self.content_authentic(&p) {
            return Ok(());
        }
        match p.ty {
            message_type::ANNOUNCE => {
                if !self.handle_announce(&p, now)? {
                    return Ok(());
                }
            }
            message_type::LEAVE => {
                if !self.handle_leave(&p) {
                    return Ok(());
                }
            }
            message_type::MESSAGE => {
                if for_me || broadcast {
                    self.handle_public_message(&p);
                }
            }
            message_type::NOISE_HANDSHAKE => {
                if for_me {
                    self.handle_handshake(&p, now)?;
                }
            }
            message_type::NOISE_ENCRYPTED => {
                if for_me {
                    self.handle_encrypted(&p, now)?;
                }
            }
            message_type::FRAGMENT => {
                if for_me || broadcast {
                    self.handle_fragment(link_id, &p, now)?;
                }
            }
            message_type::UNBOUND_ENVELOPE => {
                self.handle_envelope_frame(link_id, &p, now)?;
                return Ok(()); // salto único: nunca se retransmite
            }
            _ => {} // REQUEST_SYNC y FILE_TRANSFER: no implementados (ver README)
        }
        if may_relay
            && self.policy.relay_allowed(now, &self.cfg)
            && relay_rule::should_relay(&p, &self.me.peer_id)
        {
            let relayed = relay_rule::decrement(&p);
            if relayed.ttl > 0 {
                self.send_on_wire(&relayed, Some(link_id))?;
            }
        }
        Ok(())
    }

    /// Contenido en claro (MESSAGE, FILE_TRANSFER): si el emisor anunció
    /// CAP_SIGNED_PUBLIC o es un contacto, la firma es obligatoria y debe verificar.
    fn content_authentic(&self, p: &Packet) -> bool {
        let c = self.contact_for(&p.sender);
        let pe = self.peers.get(&p.sender);
        let key = match (c, pe) {
            (Some(c), _) => Some(c.signing_key()),
            (None, Some(pe)) => Some(pe.signing_key),
            (None, None) => return true,
        };
        if p.signature().is_some() {
            return key.is_none_or(|k| signing::verify(p, &k));
        }
        let caps = pe.map_or(Announcement::CAP_SIGNED_PUBLIC, |pe| pe.capabilities);
        (caps & Announcement::CAP_SIGNED_PUBLIC) == 0
    }

    fn handle_announce(&mut self, p: &Packet, now: i64) -> Fr<bool> {
        let a = match Announcement::decode(p.payload()) {
            Ok(a) => a,
            Err(Error::Wire(_)) => return Ok(false),
            Err(e) => return Err(e.into()),
        };
        if PeerId::from_noise_key(&a.noise_key()) != p.sender {
            return Ok(false);
        }
        if !signing::verify(p, &a.signing_key()) {
            return Ok(false);
        }
        if let Some(c) = self.contact_for(&p.sender)
            && c.signing_key() != a.signing_key()
        {
            // Cualquiera puede copiar la clave Noise pública de un contacto y firmar con otra
            // clave: no prueba nada, así que no se marca el contacto (evita bloqueos ajenos).
            // El cambio de identidad solo se acepta por QR (add_contact).
            return Ok(false);
        }
        if let Some(pe) = self.peers.get(&p.sender)
            && pe.signing_key != a.signing_key()
        {
            return Ok(false);
        }
        if !self.peers.contains_key(&p.sender) {
            if self.peers.len() >= protocol::MAX_PEERS {
                self.evict_oldest_peer();
            }
            self.peers.insert(
                p.sender,
                PeerEntry {
                    nickname: String::new(),
                    noise_key: [0; 32],
                    signing_key: [0; 32],
                    capabilities: 0,
                    last_seen: 0,
                },
            );
        }
        let pe = self
            .peers
            .get_mut(&p.sender)
            .ok_or_else(|| Fail::npe("peer"))?;
        pe.nickname = a.display_nickname();
        pe.noise_key = a.noise_key();
        pe.signing_key = a.signing_key();
        pe.capabilities = a.capabilities;
        pe.last_seen = now;
        Ok(true)
    }

    fn evict_oldest_peer(&mut self) {
        let mut victim = None;
        let mut oldest = i64::MAX;
        for (k, pe) in self.peers.iter() {
            if pe.last_seen < oldest {
                oldest = pe.last_seen;
                victim = Some(*k);
            }
        }
        if let Some(v) = victim {
            self.peers.remove(&v);
        }
    }

    fn handle_leave(&mut self, p: &Packet) -> bool {
        let key = match (self.contact_for(&p.sender), self.peers.get(&p.sender)) {
            (Some(c), _) => Some(c.signing_key()),
            (None, Some(pe)) => Some(pe.signing_key),
            _ => None,
        };
        match key {
            Some(k) if signing::verify(p, &k) => {
                self.peers.remove(&p.sender);
                true
            }
            _ => false,
        }
    }

    fn handle_public_message(&mut self, p: &Packet) {
        let nickname = self.peers.get(&p.sender).map(|pe| pe.nickname.clone());
        let text = from_utf8(p.payload());
        let sender = p.sender.hex();
        self.events.push(Event::PublicMessage {
            sender,
            nickname,
            text,
        });
    }

    fn handle_fragment(&mut self, link_id: &str, p: &Packet, now: i64) -> Fr<()> {
        let f = match FragmentPayload::decode(p.payload(), self.cfg.unbound_extensions) {
            Ok(f) => f,
            Err(Error::Wire(_) | Error::InvalidArgument(_)) => return Ok(()),
            Err(e) => return Err(e.into()),
        };
        let Some(r) = self.reassembler.accept(&p.sender, &f, now) else {
            return Ok(());
        };
        let Some(orig) = codec::try_decode(&r.encoded, self.cfg.unbound_extensions) else {
            return Ok(());
        };
        if orig.ty != r.original_type || orig.sender != p.sender {
            return Ok(());
        }
        if orig.ty != message_type::UNBOUND_ENVELOPE
            && !protocol::timestamp_acceptable(orig.timestamp, now)
        {
            return Ok(());
        }
        if message_type::is_plain_content(orig.ty) && !self.content_authentic(&orig) {
            return Ok(());
        }
        if orig.ty == message_type::FRAGMENT {
            return Ok(());
        }
        if self.dedup.should_drop(&orig.packet_id()) {
            return Ok(());
        }
        // Los fragmentos ya se retransmiten por separado: el original no se reinunda.
        self.handle_packet(link_id, orig, now, false)
    }

    // ------------------------------------------------------------------ Noise XX (en vivo)

    fn handle_handshake(&mut self, p: &Packet, now: i64) -> Fr<()> {
        let sender = p.sender;
        let Some(c) = self.contact_for(&sender).cloned() else {
            return Ok(());
        };
        if c.status != Contact::VERIFIED {
            return Ok(()); // Unbound: solo contactos emparejados
        }
        let existing = self.sessions.get(&sender).map(|s| s.state());
        match existing {
            Some(SessionState::Established) => {
                self.sessions.remove(&sender);
                self.pending_encrypted.remove(&sender);
            }
            Some(SessionState::Initiating) if p.payload_length() < NOISE_MSG2_MIN_SIZE => {
                if self.me.peer_id < sender {
                    return Ok(()); // el PeerID menor conserva el papel de iniciador
                }
                self.sessions.remove(&sender);
                self.pending_encrypted.remove(&sender);
            }
            _ => {}
        }
        let step = self.sessions.get_or_create(&sender).process(p.payload());
        if step.failed {
            self.sessions.remove(&sender);
            return Ok(());
        }
        if step.established {
            let rs = self
                .sessions
                .peek_mut(&sender)
                .and_then(|s| s.remote_static());
            let ok =
                rs.is_some_and(|rs| PeerId::from_noise_key(&rs) == sender && rs == c.noise_key());
            if !ok {
                self.sessions.remove(&sender);
                self.pending_encrypted.remove(&sender);
                return Ok(());
            }
            if let Some(out) = step.outgoing {
                self.send_handshake(sender, out, now)?;
            }
            for pt in &step.flush {
                self.send_encrypted(sender, pt, now)?;
            }
            if let Some(buffered) = self.pending_encrypted.remove(&sender) {
                for b in buffered {
                    self.decrypt_and_dispatch(sender, &b.packet, false, now)?;
                }
            }
        } else if let Some(out) = step.outgoing {
            self.send_handshake(sender, out, now)?;
        }
        Ok(())
    }

    fn handle_encrypted(&mut self, p: &Packet, now: i64) -> Fr<()> {
        let sender = p.sender;
        if self.contact_for(&sender).is_none() {
            return Ok(());
        }
        let established = self
            .sessions
            .get(&sender)
            .is_some_and(|s| s.is_established());
        if !established {
            self.buffer_encrypted(sender, p.clone(), now);
            let cur = self.sessions.get(&sender).map(|s| s.state());
            if matches!(
                cur,
                None | Some(SessionState::None) | Some(SessionState::Failed)
            ) {
                self.sessions.remove(&sender);
                let m1 = self.sessions.get_or_create(&sender).initiate()?;
                self.send_handshake(sender, m1, now)?;
            }
            return Ok(());
        }
        self.decrypt_and_dispatch(sender, p, true, now)
    }

    fn buffer_encrypted(&mut self, sender: PeerId, p: Packet, now: i64) {
        if !self.pending_encrypted.contains_key(&sender)
            && self.pending_encrypted.len() >= MAX_PENDING_PEERS
        {
            self.pending_encrypted.pop_front();
        }
        if !self.pending_encrypted.contains_key(&sender) {
            self.pending_encrypted.insert(sender, Vec::new());
        }
        if let Some(list) = self.pending_encrypted.get_mut(&sender) {
            if list.len() >= MAX_BUFFERED_ENCRYPTED {
                list.remove(0);
            }
            list.push(Buffered { packet: p, at: now });
        }
    }

    fn decrypt_and_dispatch(
        &mut self,
        sender: PeerId,
        p: &Packet,
        reset_on_failure: bool,
        now: i64,
    ) -> Fr<()> {
        let s = self
            .sessions
            .peek_mut(&sender)
            .ok_or_else(|| Fail::npe("session"))?;
        let pt = match s.decrypt(p.payload()) {
            Ok(pt) => pt,
            Err(Error::Crypto(_)) => {
                if !reset_on_failure {
                    return Ok(());
                }
                self.sessions.remove(&sender);
                self.pending_encrypted.remove(&sender);
                let m1 = self.sessions.get_or_create(&sender).initiate()?;
                self.send_handshake(sender, m1, now)?;
                return Ok(());
            }
            Err(e) => return Err(e.into()),
        };
        let np = match NoisePayload::decode(&pt) {
            Ok(np) => np,
            Err(Error::Wire(_)) => return Ok(()),
            Err(e) => return Err(e.into()),
        };
        let Some(c) = self.contact_for(&sender).cloned() else {
            return Ok(());
        };
        match np.ty {
            NoisePayload::PRIVATE_MESSAGE => {
                let pm = match PrivateMessage::decode(np.body()) {
                    Ok(pm) => pm,
                    Err(Error::Wire(_)) => return Ok(()),
                    Err(e) => return Err(e.into()),
                };
                if self.first_live_delivery(&pm.message_id, now)? {
                    if self.cfg.unbound_extensions && hex::is_hex(&pm.message_id, 32) {
                        // Emisor Unbound: además del DELIVERED en vivo, recibo autenticado
                        // diferido por si la sesión cae antes de que llegue.
                        let ref_id = hex::decode_array::<16>(&pm.message_id)?;
                        self.queue_receipt(&c, &ref_id, now)?;
                    }
                    let body = utf8(&pm.content);
                    let sent_at = pm.original_timestamp.unwrap_or(p.timestamp);
                    self.events.push(Event::Message {
                        contact_id: c.id.clone(),
                        message_id: pm.message_id.clone(),
                        body,
                        sent_at,
                    });
                }
                let ack = NoisePayload::new(NoisePayload::DELIVERED, utf8(&pm.message_id)).encode();
                self.send_encrypted(sender, &ack, now)?;
            }
            NoisePayload::DELIVERED => {
                self.mark_delivered(&from_utf8(np.body()), &c.id, now)?;
            }
            _ => {} // READ_RECEIPT, FILE_TRANSFER y reservados: sin efecto en el núcleo
        }
        Ok(())
    }

    /// Un mensaje con ID de sobre (32 hex) comparte el conjunto persistente con la
    /// vía diferida; los de Neo Mambí (UUID) usan uno en memoria.
    fn first_live_delivery(&mut self, message_id: &str, now: i64) -> Fr<bool> {
        if hex::is_hex(message_id, 32) {
            let id = message_id.to_ascii_lowercase();
            if self.seen.contains(&id) {
                return Ok(false);
            }
            self.seen.add(
                &*self.store,
                &id,
                now.wrapping_add(envelope::MAX_LIFETIME_MS),
            )?;
            return Ok(true);
        }
        if self.live_seen.contains(message_id) {
            return Ok(false);
        }
        self.live_seen.insert(message_id.to_string());
        while self.live_seen.len() > protocol::DEDUP_CAPACITY {
            self.live_seen.pop_front();
        }
        Ok(true)
    }

    fn send_live(&mut self, c: &Contact, id_hex: &str, text: &str, now: i64) -> Fr<()> {
        let pid = c.peer_id();
        match self.peers.get(&pid) {
            Some(pe) if now.wrapping_sub(pe.last_seen) <= protocol::PEER_TIMEOUT_MS => {}
            _ => return Ok(()),
        }
        let pm = PrivateMessage::new(id_hex, text, Some(now)).encode();
        let pt = NoisePayload::new(NoisePayload::PRIVATE_MESSAGE, pm).encode();
        let state = self.sessions.get_or_create(&pid).state();
        match state {
            SessionState::Established => self.send_encrypted(pid, &pt, now)?,
            SessionState::Initiating | SessionState::Responding => {
                if let Some(s) = self.sessions.peek_mut(&pid) {
                    s.queue_pending(&pt);
                }
            }
            _ => {
                if state == SessionState::Failed {
                    self.sessions.remove(&pid);
                    self.sessions.get_or_create(&pid);
                }
                let s = self
                    .sessions
                    .peek_mut(&pid)
                    .ok_or_else(|| Fail::npe("session"))?;
                let m1 = s.initiate()?;
                s.queue_pending(&pt);
                self.send_handshake(pid, m1, now)?;
            }
        }
        Ok(())
    }

    fn send_handshake(&mut self, to: PeerId, msg: Vec<u8>, now: i64) -> Fr<()> {
        let p = Packet::directed(
            message_type::NOISE_HANDSHAKE,
            self.me.peer_id,
            to,
            msg,
            protocol::DEFAULT_TTL,
            now,
        );
        self.send_own(&p)
    }

    fn send_encrypted(&mut self, to: PeerId, plaintext: &[u8], now: i64) -> Fr<()> {
        let s = self
            .sessions
            .peek_mut(&to)
            .ok_or_else(|| Fail::npe("session"))?;
        let ct = s.encrypt(plaintext)?;
        let p = Packet::directed(
            message_type::NOISE_ENCRYPTED,
            self.me.peer_id,
            to,
            ct,
            protocol::DEFAULT_TTL,
            now,
        );
        self.send_own(&p)
    }

    fn announce(&mut self) -> Fr<()> {
        let now = self.now();
        let nick = match &self.cfg.nickname {
            Some(n) if !java::is_blank(n) => n.clone(),
            _ => protocol::FALLBACK_NICKNAME.to_string(),
        };
        let a = Announcement::new(
            &nick,
            &self.me.noise_public(),
            &self.me.signing_public(),
            Vec::new(),
            Announcement::CAP_SIGNED_PUBLIC,
        )?;
        let p = Packet::broadcast(
            message_type::ANNOUNCE,
            self.me.peer_id,
            a.encode(),
            protocol::DEFAULT_TTL,
            now,
        );
        let signed = signing::sign(&p, self.me.signing_seed());
        self.send_own(&signed)?;
        self.last_announce = now;
        Ok(())
    }

    fn discovery_active(&self, now: i64) -> bool {
        self.discovery_enabled && now < self.discovery_until
    }

    // ------------------------------------------------------------------ salida al cable

    fn send_own(&mut self, p: &Packet) -> Fr<()> {
        self.dedup.should_drop(&p.packet_id());
        self.send_on_wire(p, None)
    }

    /// Codifica una vez y fragmenta (una sola vez, con el mismo fragmentID) solo
    /// para los enlaces cuyo umbral lo exige.
    fn send_on_wire(&mut self, p: &Packet, exclude: Option<&str>) -> Fr<()> {
        let encoded: Arc<[u8]> = codec::encode(p)?.into();
        let mut fragments: Option<Vec<Arc<[u8]>>> = None;
        for ls in self.links.values() {
            if exclude.is_some_and(|x| ls.link.id() == x) {
                continue;
            }
            if encoded.len() as i64 <= i64::from(ls.threshold(&self.cfg)) {
                self.outbox.push((ls.link.clone(), encoded.clone()));
            } else {
                if fragments.is_none() {
                    let frames = fragmenter::wire_frames(p, 0, &*self.random)?;
                    fragments = Some(frames.into_iter().map(Arc::from).collect());
                }
                for f in fragments.iter().flatten() {
                    self.outbox.push((ls.link.clone(), f.clone()));
                }
            }
        }
        Ok(())
    }

    /// Trama de la extensión: un salto, TTL 1, emisor = ID de salto del enlace.
    fn send_extension(&mut self, ls: &LinkRef, payload: Vec<u8>) -> Fr<()> {
        let p = Packet::broadcast(
            message_type::UNBOUND_ENVELOPE,
            ls.hop_id,
            payload,
            1,
            self.now(),
        );
        self.dedup.should_drop(&p.packet_id());
        let threshold = self.cfg.fragment_threshold.min(ls.link.max_frame_size());
        for f in fragmenter::wire_frames(&p, threshold, &*self.random)? {
            self.outbox.push((ls.link.clone(), f.into()));
        }
        Ok(())
    }

    fn link_ref(&self, link_id: &str) -> Option<LinkRef> {
        self.links.get(link_id).map(|ls| LinkRef {
            link: ls.link.clone(),
            hop_id: ls.hop_id,
        })
    }

    // ------------------------------------------------------------------ extensión 0x30

    fn handle_envelope_frame(&mut self, link_id: &str, p: &Packet, now: i64) -> Fr<()> {
        let Some(ls) = self.link_ref(link_id) else {
            return Ok(());
        };
        if !self.cfg.unbound_extensions {
            return Ok(());
        }
        let f = match link_frame::decode(p.payload()) {
            Ok(f) => f,
            Err(Error::Wire(_) | Error::InvalidArgument(_)) => return Ok(()),
            Err(e) => return Err(e.into()),
        };
        match f.subtype {
            link_frame::OFFER => self.handle_offer(&ls, &f.offers, now)?,
            link_frame::REQUEST => {
                for id in &f.ids {
                    let id_hex = hex::encode(id);
                    let frame = match self.queue.get(&id_hex) {
                        Some(q) if self.eligible(q, &ls.link, now) => {
                            Some(link_frame::envelope(&q.envelope))
                        }
                        _ => None,
                    };
                    if let Some(frame) = frame {
                        self.send_extension(&ls, frame)?;
                    }
                }
            }
            link_frame::ENVELOPE => {
                let env = f.envelope.ok_or_else(|| Fail::npe("envelope"))?;
                let id = env.id();
                let code = self.accept_envelope(link_id, env, now)?;
                self.send_extension(&ls, link_frame::hop_ack(&[id], &[code])?)?;
            }
            link_frame::HOP_ACK => {
                for (id, code) in f.ids.iter().zip(&f.ack_codes) {
                    self.handle_hop_ack(link_id, &hex::encode(id), *code, now)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn handle_offer(&mut self, ls: &LinkRef, offers: &[OfferEntry], now: i64) -> Fr<()> {
        self.refresh_token_index(now)?;
        let mut request = Vec::new();
        let mut ack_ids = Vec::new();
        let mut ack_codes = Vec::new();
        for e in offers {
            let id_hex = hex::encode(&e.id);
            // None: se pide el sobre (es para nosotros o lo aceptaríamos como relé).
            let code = if self.seen.contains(&id_hex) || self.queue.get(&id_hex).is_some() {
                Some(link_frame::ACK_DUPLICATE)
            } else if !self.valid_lifetime(e.expires_at, now)
                || e.hops_left < 1
                || e.hops_left > envelope::MAX_HOPS
                || usize::from(e.ciphertext_length) > envelope::MAX_CIPHERTEXT
            {
                Some(link_frame::ACK_REJECTED_INVALID)
            } else if self.token_index.contains_key(&hex::encode(&e.token))
                || (self.policy.relay_allowed(now, &self.cfg)
                    && e.hops_left > 1
                    && self.queue.can_accept_relay(
                        (envelope::HEADER_SIZE + 3 + usize::from(e.ciphertext_length)) as i64,
                        &ls.link.id(),
                        &self.cfg,
                        self.policy.quota_bytes,
                    ) == Admission::Accepted)
            {
                None
            } else {
                Some(link_frame::ACK_REJECTED_POLICY)
            };
            match code {
                None => request.push(e.id),
                Some(code) => {
                    ack_ids.push(e.id);
                    ack_codes.push(code);
                }
            }
        }
        if !request.is_empty() {
            self.send_extension(ls, link_frame::request(&request)?)?;
        }
        if !ack_ids.is_empty() {
            self.send_extension(ls, link_frame::hop_ack(&ack_ids, &ack_codes)?)?;
        }
        Ok(())
    }

    fn valid_lifetime(&self, expires_at: i64, now: i64) -> bool {
        expires_at > now
            && expires_at.wrapping_sub(now)
                <= envelope::MAX_LIFETIME_MS.wrapping_add(self.cfg.max_clock_skew_ms)
    }

    /// Validación estructural y de política (§6, §7.1) antes de guardar nada.
    fn accept_envelope(&mut self, link_id: &str, env: Envelope, now: i64) -> Fr<u8> {
        if !self.valid_lifetime(env.expires_at, now) {
            return Ok(link_frame::ACK_REJECTED_INVALID);
        }
        if env.hops_left < 1 || env.hops_left > env.max_hops {
            return Ok(link_frame::ACK_REJECTED_INVALID);
        }
        let id_hex = env.id_hex();
        if self.seen.contains(&id_hex) || self.queue.get(&id_hex).is_some() {
            return Ok(link_frame::ACK_DUPLICATE);
        }
        self.refresh_token_index(now)?;
        if let Some(contact_id) = self.token_index.get(&hex::encode(&env.token())).cloned() {
            let c = self
                .contacts
                .get(&contact_id)
                .cloned()
                .ok_or_else(|| Fail::npe("contact"))?;
            return self.accept_for_me(&c, &env, now);
        }
        if !self.policy.relay_allowed(now, &self.cfg) || env.hops_left <= 1 {
            return Ok(link_frame::ACK_REJECTED_POLICY);
        }
        let expires_at = env.expires_at;
        let item = QueueItem::new(
            QueueItem::RELAY,
            env.with_hops_left(env.hops_left - 1),
            link_id,
            "",
            now,
        );
        let (key, encoded) = (item.key(), item.encode()?);
        let mut evicted = Vec::new();
        if self
            .queue
            .admit(item, &self.cfg, self.policy.quota_bytes, &mut evicted)
            != Admission::Accepted
        {
            return Ok(link_frame::ACK_REJECTED_POLICY);
        }
        let persisted = (|| -> Fr<()> {
            self.store.write(&key, &encoded)?;
            self.seen.add(&*self.store, &id_hex, expires_at)?;
            Ok(())
        })();
        if let Err(e) = persisted {
            if matches!(e, Fail::Io(_)) {
                self.queue.remove(&id_hex);
            }
            return Err(e);
        }
        if let Some(q) = self.queue.get_mut(&id_hex) {
            q.answered_by.insert(link_id.to_string());
        }
        self.offer_all()?;
        Ok(link_frame::ACK_ACCEPTED)
    }

    fn accept_for_me(&mut self, c: &Contact, env: &Envelope, now: i64) -> Fr<u8> {
        let o = match sealing::open(self.me.noise_key_pair(), env) {
            Ok(o) => o,
            // Byte alterado, cabecera manipulada o clave equivocada: se descarta sin
            // marcarlo como visto (una copia falsa no debe bloquear la auténtica).
            Err(Error::Crypto(_)) => return Ok(link_frame::ACK_REJECTED_INVALID),
            Err(e) => return Err(e.into()),
        };
        if c.status != Contact::VERIFIED || o.sender_static != c.noise_key() {
            // El token de destino es observable: un tercero puede reutilizarlo con su propia
            // clave. Noise X autentica la clave del emisor y no coincide con la fijada:
            // se rechaza sin marcar el ID como visto.
            return Ok(link_frame::ACK_REJECTED_INVALID);
        }
        let id_hex = env.id_hex();
        // Persistido antes de entregar: una sola copia aunque reiniciemos.
        self.seen.add(&*self.store, &id_hex, env.expires_at)?;
        if o.kind == sealing::KIND_MESSAGE {
            self.events.push(Event::Message {
                contact_id: c.id.clone(),
                message_id: id_hex,
                body: o.body.unwrap_or_default(),
                sent_at: o.time,
            });
            self.queue_receipt(c, &env.id(), now)?;
            self.offer_all()?;
        } else if o.kind == sealing::KIND_RECEIPT {
            let ref_id = o.ref_id.ok_or_else(|| Fail::npe("refId"))?;
            self.mark_delivered(&hex::encode(&ref_id), &c.id, now)?;
        }
        Ok(link_frame::ACK_ACCEPTED)
    }

    fn handle_hop_ack(&mut self, link_id: &str, id_hex: &str, code: u8, now: i64) -> Fr<()> {
        if self.queue.get(id_hex).is_none() {
            return Ok(());
        }
        if code == link_frame::ACK_REJECTED_POLICY {
            // Sin consentimiento, sin cuota o con batería baja: se reintenta mucho más tarde.
            let retry = now.wrapping_add(self.cfg.policy_retry_ms);
            if let Some(ls) = self.links.get_mut(link_id) {
                ls.offered_at.insert(id_hex.to_string(), retry);
            }
            return Ok(());
        }
        let kind = match self.queue.get_mut(id_hex) {
            Some(q) => {
                q.answered_by.insert(link_id.to_string());
                q.kind
            }
            None => return Ok(()),
        };
        let accepted = code == link_frame::ACK_ACCEPTED || code == link_frame::ACK_DUPLICATE;
        if accepted && kind == QueueItem::OWN_MESSAGE {
            self.set_state(id_hex, message_state::RELAY_ACCEPTED, now)?;
        }
        Ok(())
    }

    fn mark_delivered(&mut self, id_hex: &str, contact_id: &str, now: i64) -> Fr<()> {
        match self.outbound.get(id_hex) {
            Some(r) if r.contact_id == contact_id => {}
            _ => return Ok(()),
        }
        self.set_state(id_hex, message_state::DELIVERED, now)?;
        if let Some(q) = self.queue.remove(id_hex) {
            self.store.delete(&q.key())?;
        }
        Ok(())
    }

    /// Transiciones monótonas: DELIVERED es final; RELAY_ACCEPTED solo desde QUEUED.
    fn set_state(&mut self, id_hex: &str, state: i32, now: i64) -> Fr<()> {
        let Some(r) = self.outbound.get_mut(id_hex) else {
            return Ok(());
        };
        if r.state == state || r.state == message_state::DELIVERED {
            return Ok(());
        }
        if state == message_state::RELAY_ACCEPTED && r.state != message_state::QUEUED {
            return Ok(());
        }
        if r.state == message_state::REJECTED && state != message_state::DELIVERED {
            return Ok(());
        }
        r.state = state;
        r.updated_at = now;
        let (key, encoded) = (r.key(), r.encode()?);
        self.store.write(&key, &encoded)?;
        self.events.push(Event::MessageState {
            message_id: id_hex.to_string(),
            state,
        });
        Ok(())
    }

    // ------------------------------------------------------------------ ofertas y caducidad

    fn eligible(&self, q: &QueueItem, link: &Arc<dyn Link>, now: i64) -> bool {
        if q.envelope.expires_at <= now || q.envelope.hops_left < 1 {
            return false;
        }
        if q.kind == QueueItem::RELAY {
            return self.policy.relay_allowed(now, &self.cfg) && q.neighbour != link.id();
        }
        true
    }

    fn offer_all(&mut self) -> Fr<()> {
        if !self.cfg.unbound_extensions {
            return Ok(());
        }
        let now = self.now();
        let link_ids: Vec<String> = self.links.keys().cloned().collect();
        for link_id in link_ids {
            let Some(ls) = self.link_ref(&link_id) else {
                continue;
            };
            let link_name = ls.link.id();
            let mut batches: Vec<Vec<OfferEntry>> = Vec::new();
            let mut batch = Vec::new();
            let mut offered = Vec::new();
            {
                let offered_at = &self
                    .links
                    .get(&link_id)
                    .ok_or_else(|| Fail::npe("link"))?
                    .offered_at;
                for q in self.queue.values() {
                    if !self.eligible(q, &ls.link, now) || q.answered_by.contains(&link_name) {
                        continue;
                    }
                    let id_hex = q.envelope.id_hex();
                    if let Some(last) = offered_at.get(&id_hex)
                        && now.wrapping_sub(*last) < self.cfg.offer_retry_ms
                    {
                        continue;
                    }
                    offered.push(id_hex);
                    let e = &q.envelope;
                    batch.push(OfferEntry {
                        id: e.id(),
                        token: e.token(),
                        ciphertext_length: e.ciphertext_length() as u16,
                        expires_at: e.expires_at,
                        hops_left: e.hops_left,
                    });
                    if batch.len() == link_frame::MAX_ITEMS {
                        batches.push(std::mem::take(&mut batch));
                    }
                }
            }
            if let Some(state) = self.links.get_mut(&link_id) {
                for id in offered {
                    state.offered_at.insert(id, now);
                }
            }
            if !batch.is_empty() {
                batches.push(batch);
            }
            for b in batches {
                self.send_extension(&ls, link_frame::offer(&b)?)?;
            }
        }
        Ok(())
    }

    fn expire(&mut self, now: i64) -> Fr<()> {
        for id in self.queue.ids() {
            if self
                .queue
                .get(&id)
                .is_some_and(|q| q.envelope.expires_at <= now)
            {
                self.drop_item(&id, message_state::EXPIRED)?;
            }
        }
        if !self.policy.consent_active(now) {
            self.purge_relay_items()?;
        }
        for key in self.outbound.keys() {
            let Some(r) = self.outbound.get(&key) else {
                continue;
            };
            let (expires_at, state, rid) = (r.expires_at, r.state, r.id.clone());
            if expires_at <= now
                && (state == message_state::QUEUED || state == message_state::RELAY_ACCEPTED)
            {
                self.set_state(&rid, message_state::EXPIRED, now)?;
            }
            if expires_at.wrapping_add(self.cfg.state_retention_ms) <= now {
                self.store.delete(&format!("o.{rid}"))?;
                self.outbound.remove(&key);
            }
        }
        self.seen.purge(&*self.store, now)?;
        self.reassembler.cleanup(now);
        self.pending_encrypted.retain_with_order(|_, list| {
            list.retain(|b| now.wrapping_sub(b.at) <= BUFFERED_TTL_MS);
            !list.is_empty()
        });
        self.peers
            .retain_with_order(|_, pe| now.wrapping_sub(pe.last_seen) <= protocol::PEER_TIMEOUT_MS);
        let queue = &self.queue;
        for ls in self.links.values_mut() {
            ls.offered_at.retain(|k, _| queue.get(k).is_some());
        }
        Ok(())
    }

    /// `dropItem` sobre el elemento con ese ID (si sigue en la cola).
    fn drop_item(&mut self, id_hex: &str, own_state: i32) -> Fr<()> {
        let Some(q) = self.queue.remove(id_hex) else {
            return Ok(());
        };
        self.store.delete(&q.key())?;
        if q.kind == QueueItem::OWN_MESSAGE {
            let now = self.now();
            self.set_state(id_hex, own_state, now)?;
        }
        Ok(())
    }

    fn purge_relay_items(&mut self) -> Fr<()> {
        for id in self.queue.ids() {
            if self.queue.get(&id).is_some_and(|q| !q.is_own()) {
                self.drop_item(&id, message_state::REJECTED)?;
            }
        }
        Ok(())
    }

    /// Bajar la cuota descarta lo ajeno que sobra, primero lo que antes caduca.
    fn shrink_relay_items(&mut self, quota: i64) -> Fr<()> {
        if self.queue.relay_bytes() <= quota {
            return Ok(());
        }
        let mut relays: Vec<(String, i64)> = self
            .queue
            .values()
            .filter(|q| !q.is_own())
            .map(|q| (q.envelope.id_hex(), q.envelope.expires_at))
            .collect();
        relays.sort_by_key(|r| r.1);
        for (id, _) in relays {
            if self.queue.relay_bytes() <= quota {
                break;
            }
            self.drop_item(&id, message_state::REJECTED)?;
        }
        Ok(())
    }

    fn purge_own_items_for(&mut self, contact_id: &str) -> Fr<()> {
        for id in self.queue.ids() {
            if self
                .queue
                .get(&id)
                .is_some_and(|q| q.is_own() && q.contact_id == contact_id)
            {
                self.drop_item(&id, message_state::REJECTED)?;
            }
        }
        let records: Vec<(String, String, i32)> = self
            .outbound
            .values()
            .map(|r| (r.id.clone(), r.contact_id.clone(), r.state))
            .collect();
        for (rid, cid, state) in records {
            if cid == contact_id
                && (state == message_state::QUEUED || state == message_state::RELAY_ACCEPTED)
            {
                let now = self.now();
                self.set_state(&rid, message_state::REJECTED, now)?;
            }
        }
        Ok(())
    }
}
