// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
//! Salida a Internet por la malla ([docs/SALIDA-MALLA.md]): canales cifrados de un
//! salto entre un teléfono sin red (cliente) y un contacto que comparte su conexión
//! (pasarela). Por cada canal viaja una sola conexión TCP de Tor hacia un relé.
//!
//! No es parte de meshcore ni del cable de Neo Mambí: las tramas empiezan por
//! [`MAGIC`] y el servicio de malla las desvía antes de que lleguen al nodo.
//!
//! Sin E/S: quien lo usa entrega tramas, órdenes y la hora, y ejecuta las
//! [`Action`]es que devuelve cada llamada (enviar una trama, conectar con un relé,
//! entregar datos al socket local…).
//!
//! [docs/SALIDA-MALLA.md]: ../../../../docs/SALIDA-MALLA.md

use std::collections::{BTreeMap, HashMap};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Arc;

use crate::crypto::{RandomSource, X25519KeyPair};

use crate::noise::{CipherState, HandshakePattern, HandshakeState};

#[cfg(unix)]
pub mod driver;

/// Primer byte de toda trama de salida. Los paquetes de Neo Mambí empiezan por
/// su versión (1 o 2).
pub const MAGIC: u8 = 0xE6;
/// Tamaño máximo de una trama: el de una escritura BLE de la malla.
pub const MAX_FRAME: usize = 512;
/// Enlaces con tramas más pequeñas no se usan: el apretón (INIT, 102 bytes) no
/// cabría. Por encima, los datos se trocean al tamaño de cada enlace
/// ([`Egress::set_link_frame`]); un enlace Bluetooth con MTU 512 admite 509.
pub const MIN_FRAME: usize = 128;
/// Prólogo de Noise: separa estos canales de las sesiones de chat, que usan las
/// mismas claves estáticas.
pub const PROLOGUE: &[u8] = b"unbound-egress/1";
const HEADER: usize = 6;
const TAG: usize = 16;
/// Datos de Tor por trama: lo que dejan la cabecera, la etiqueta y el tipo interior.
pub const MAX_CHUNK: usize = MAX_FRAME - HEADER - TAG - 1;
/// Lo que cada lado puede recibir sin haber devuelto crédito.
pub const WINDOW: u32 = 64 * 1024;
/// Se devuelve crédito cuando lo entregado al socket local llega a esto.
const CREDIT_STEP: u32 = 16 * 1024;
/// Crédito máximo acumulado: más indica un otro lado roto.
const MAX_CREDIT: u32 = 4 * WINDOW;
/// Tiempo para completar el apretón de manos y la apertura.
pub const SETUP_TIMEOUT_MS: i64 = 15_000;
/// Canales abiertos o abriéndose por contacto, en la pasarela.
pub const MAX_PER_PEER: usize = 8;
/// Canales en total, en la pasarela.
pub const MAX_CHANNELS: usize = 32;
/// Canales que una apertura del cliente prueba a la vez (enlaces × contactos).
pub const MAX_CANDIDATES: usize = 64;

const INIT: u8 = 1;
const RESP: u8 = 2;
const DATA: u8 = 3;
const ABORT: u8 = 4;

const OPEN: u8 = 1;
const OPENED: u8 = 2;
const BYTES: u8 = 3;
const CREDIT: u8 = 4;
const CLOSE: u8 = 5;

/// Códigos de OPENED, CLOSE y ABORT. Los de 9 en adelante no viajan: los pone
/// este lado.
pub mod code {
    pub const OK: u8 = 0;
    /// La pasarela no comparte con ese contacto (apagado o vencido).
    pub const DENIED: u8 = 1;
    /// El destino no es un relé de Tor del consenso de la pasarela.
    pub const NOT_RELAY: u8 = 2;
    /// La pasarela no pudo conectar con el relé.
    pub const UNREACHABLE: u8 = 3;
    /// La pasarela no tiene Tor listo.
    pub const NO_TOR: u8 = 4;
    /// Demasiados canales.
    pub const BUSY: u8 = 5;
    /// Cuota agotada.
    pub const QUOTA: u8 = 6;
    pub const TIMEOUT: u8 = 7;
    pub const PROTOCOL: u8 = 8;
    /// Local: el enlace cayó.
    pub const LINK_DOWN: u8 = 9;
    /// Local: ningún contacto respondió como pasarela.
    pub const NO_GATEWAY: u8 = 10;
    /// Local: se cerró desde este lado.
    pub const LOCAL: u8 = 11;
}

/// Lo que el servicio debe hacer tras una llamada.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Enviar esta trama por ese enlace.
    Send { link: String, frame: Vec<u8> },
    /// Cliente: la pasarela conectó con el relé; ya se puede escribir.
    Opened { stream: u64, gateway: [u8; 32] },
    /// Pasarela: un contacto pide conectar con `target`. Responder con
    /// [`Egress::connect_result`].
    Connect {
        stream: u64,
        peer: [u8; 32],
        target: SocketAddr,
    },
    /// Datos para el socket local. Avisar con [`Egress::consumed`] al entregarlos.
    Data { stream: u64, bytes: Vec<u8> },
    /// Hay crédito otra vez: [`Egress::send`] acepta más.
    Writable { stream: u64 },
    /// El flujo terminó, también si no llegó a abrirse. Uno de [`code`].
    Closed { stream: u64, code: u8 },
}

/// Contactos verificados de la malla (sus claves Noise).
pub trait Peers: Send {
    fn verified(&self) -> Vec<[u8; 32]>;
}

impl<F: Fn() -> Vec<[u8; 32]> + Send> Peers for F {
    fn verified(&self) -> Vec<[u8; 32]> {
        self()
    }
}

/// Lo que la pasarela comparte: como `allowRelay`, con cuota y vencimiento.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Share {
    pub enabled: bool,
    /// Bytes de Tor, en los dos sentidos, desde que se activó.
    pub quota_bytes: u64,
    /// Milisegundos de época; vencido, es como apagado.
    pub expires_at: i64,
}

type Key = (String, u32);

enum Phase {
    /// Cliente: INIT enviado.
    AwaitResp(Box<HandshakeState>),
    /// Cliente: apretón completo, de reserva por si falla el que abre.
    Standby,
    /// Cliente: OPEN enviado.
    AwaitOpened,
    /// Pasarela: RESP enviado; nada se hace hasta el primer DATA.
    AwaitOpen,
    /// Pasarela: esperando [`Egress::connect_result`].
    Connecting,
    Established,
}

struct Channel {
    stream: u64,
    initiator: bool,
    /// Cliente: la pasarela a la que va. Pasarela: el cliente.
    peer: [u8; 32],
    phase: Phase,
    send: Option<CipherState>,
    recv: Option<CipherState>,
    send_credit: u32,
    recv_left: u32,
    recv_pending: u32,
    deadline: i64,
}

impl Channel {
    fn established(&self) -> bool {
        matches!(self.phase, Phase::Established)
    }
}

/// Apertura del cliente: un destino y los canales que lo intentan.
struct Opening {
    target: SocketAddr,
    candidates: Vec<Key>,
    active: Option<Key>,
    last_code: u8,
}

/// Extremo de salida de un teléfono: cliente y pasarela a la vez.
pub struct Egress {
    identity: X25519KeyPair,
    random: Arc<dyn RandomSource>,
    peers: Box<dyn Peers>,
    share: Share,
    used: u64,
    channels: BTreeMap<Key, Channel>,
    /// Flujo → canal que lo lleva, una vez abierto (y en la pasarela, desde OPEN).
    streams: HashMap<u64, Key>,
    openings: HashMap<u64, Opening>,
    next_stream: u64,
    /// Tamaño de trama de cada enlace; [`MAX_FRAME`] si no se dijo.
    frame_limits: HashMap<String, usize>,
}

/// ¿Es una trama de salida? (y no un paquete de Neo Mambí).
pub fn is_egress_frame(frame: &[u8]) -> bool {
    frame.first() == Some(&MAGIC)
}

fn frame(kind: u8, id: u32, body: &[u8]) -> Vec<u8> {
    let mut f = Vec::with_capacity(HEADER + body.len());
    f.push(MAGIC);
    f.push(kind);
    f.extend_from_slice(&id.to_be_bytes());
    f.extend_from_slice(body);
    f
}

fn encode_target(t: SocketAddr) -> Vec<u8> {
    let mut b = vec![OPEN];
    match t.ip() {
        IpAddr::V4(ip) => {
            b.push(4);
            b.extend_from_slice(&ip.octets());
        }
        IpAddr::V6(ip) => {
            b.push(6);
            b.extend_from_slice(&ip.octets());
        }
    }
    b.extend_from_slice(&t.port().to_be_bytes());
    b
}

fn decode_target(b: &[u8]) -> Option<SocketAddr> {
    let (ip, rest): (IpAddr, &[u8]) = match b.first()? {
        4 if b.len() == 1 + 4 + 2 => {
            let o: [u8; 4] = b[1..5].try_into().ok()?;
            (Ipv4Addr::from(o).into(), &b[5..])
        }
        6 if b.len() == 1 + 16 + 2 => {
            let o: [u8; 16] = b[1..17].try_into().ok()?;
            (Ipv6Addr::from(o).into(), &b[17..])
        }
        _ => return None,
    };
    let port = u16::from_be_bytes([rest[0], rest[1]]);
    (port != 0).then_some(SocketAddr::new(ip, port))
}

impl Egress {
    pub fn new(
        identity: X25519KeyPair,
        random: Arc<dyn RandomSource>,
        peers: Box<dyn Peers>,
    ) -> Egress {
        Egress {
            identity,
            random,
            peers,
            share: Share::default(),
            used: 0,
            channels: BTreeMap::new(),
            streams: HashMap::new(),
            openings: HashMap::new(),
            next_stream: 1,
            frame_limits: HashMap::new(),
        }
    }

    /// Tamaño de trama de un enlace (entre [`MIN_FRAME`] y [`MAX_FRAME`]): los
    /// datos que salen por él se trocean para caber.
    pub fn set_link_frame(&mut self, link: &str, max_frame: usize) {
        self.frame_limits
            .insert(link.to_string(), max_frame.clamp(MIN_FRAME, MAX_FRAME));
    }

    /// Datos de Tor que caben en una trama del enlace.
    fn chunk_for(&self, link: &str) -> usize {
        self.frame_limits.get(link).copied().unwrap_or(MAX_FRAME) - HEADER - TAG - 1
    }

    /// Clave Noise propia (la de la tarjeta de contacto).
    pub fn public_key(&self) -> [u8; 32] {
        self.identity.public_key()
    }

    pub fn share(&self) -> Share {
        self.share
    }

    /// Bytes reenviados como pasarela desde el último [`Egress::set_share`].
    pub fn used(&self) -> u64 {
        self.used
    }

    /// Canales vivos (para pruebas y estadísticas).
    pub fn channel_count(&self) -> usize {
        self.channels.len()
    }

    /// Cambia lo que se comparte y pone a cero lo usado. Apagarlo cierra lo que
    /// ya pasaba por aquí como pasarela.
    pub fn set_share(&mut self, share: Share, now: i64) -> Vec<Action> {
        self.share = share;
        self.used = 0;
        let mut out = Vec::new();
        if !self.sharing(now) {
            let keys: Vec<Key> = self
                .channels
                .iter()
                .filter(|(_, c)| !c.initiator)
                .map(|(k, _)| k.clone())
                .collect();
            for k in keys {
                self.close_channel(&k, code::DENIED, true, &mut out);
            }
        }
        out
    }

    /// Comparte ahora: activado y sin vencer (la cuota se comprueba por canal).
    pub fn sharing(&self, now: i64) -> bool {
        self.share.enabled && now < self.share.expires_at
    }

    fn new_stream(&mut self) -> u64 {
        let s = self.next_stream;
        self.next_stream += 1;
        s
    }

    fn fresh_id(&self, link: &str) -> u32 {
        loop {
            let b = self.random.bytes(4);
            let id = u32::from_be_bytes([b[0], b[1], b[2], b[3]]);
            if !self.channels.contains_key(&(link.to_string(), id)) {
                return id;
            }
        }
    }

    // ----------------------------------------------------------------- cliente

    /// Pide una conexión con `target` a través de cualquier contacto que comparta.
    /// Prueba cada contacto en cada enlace: quien no es esa pasarela no puede
    /// descifrar el INIT y lo descarta en silencio.
    pub fn open(&mut self, target: SocketAddr, links: &[String], now: i64) -> (u64, Vec<Action>) {
        let stream = self.new_stream();
        let mut out = Vec::new();
        let mut candidates = Vec::new();
        let gateways = self.peers.verified();
        'all: for link in links {
            for g in &gateways {
                if candidates.len() >= MAX_CANDIDATES {
                    break 'all;
                }
                let Ok(mut hs) = HandshakeState::initiator(
                    HandshakePattern::IK,
                    PROLOGUE,
                    self.identity.clone(),
                    Some(*g),
                    Some(self.random.clone()),
                ) else {
                    continue;
                };
                let Ok(m1) = hs.write_message(&[]) else {
                    continue;
                };
                let id = self.fresh_id(link);
                out.push(Action::Send {
                    link: link.clone(),
                    frame: frame(INIT, id, &m1),
                });
                let key = (link.clone(), id);
                self.channels.insert(
                    key.clone(),
                    Channel {
                        stream,
                        initiator: true,
                        peer: *g,
                        phase: Phase::AwaitResp(Box::new(hs)),
                        send: None,
                        recv: None,
                        send_credit: 0,
                        recv_left: 0,
                        recv_pending: 0,
                        deadline: now + SETUP_TIMEOUT_MS,
                    },
                );
                candidates.push(key);
            }
        }
        if candidates.is_empty() {
            out.push(Action::Closed {
                stream,
                code: code::NO_GATEWAY,
            });
            return (stream, out);
        }
        self.openings.insert(
            stream,
            Opening {
                target,
                candidates,
                active: None,
                last_code: code::NO_GATEWAY,
            },
        );
        (stream, out)
    }

    /// Un candidato de una apertura dejó de servir. Si no queda ninguno, la
    /// apertura falla; si no hay uno abriendo, se intenta con uno de reserva.
    fn drop_candidate(&mut self, key: &Key, why: Option<u8>, out: &mut Vec<Action>) {
        let Some(c) = self.channels.remove(key) else {
            return;
        };
        let stream = c.stream;
        let Some(o) = self.openings.get_mut(&stream) else {
            return;
        };
        o.candidates.retain(|k| k != key);
        if let Some(why) = why {
            o.last_code = why;
        }
        if o.active.as_ref() == Some(key) {
            o.active = None;
        }
        self.advance(stream, out);
    }

    /// Pone a abrir un candidato de reserva o da la apertura por fallida.
    fn advance(&mut self, stream: u64, out: &mut Vec<Action>) {
        let Some(o) = self.openings.get(&stream) else {
            return;
        };
        if o.active.is_some() {
            return;
        }
        let target = o.target;
        let standby = o
            .candidates
            .iter()
            .find(|k| {
                matches!(
                    self.channels.get(*k).map(|c| &c.phase),
                    Some(Phase::Standby)
                )
            })
            .cloned();
        if let Some(k) = standby {
            if self.send_inner(&k, &encode_target(target), out) {
                let c = self.channels.get_mut(&k).expect("candidato");
                c.phase = Phase::AwaitOpened;
                if let Some(o) = self.openings.get_mut(&stream) {
                    o.active = Some(k);
                }
            }
            return;
        }
        if o.candidates.is_empty() {
            let code = o.last_code;
            self.openings.remove(&stream);
            out.push(Action::Closed { stream, code });
        }
    }

    fn on_resp(&mut self, key: &Key, body: &[u8], now: i64, out: &mut Vec<Action>) {
        let Some(c) = self.channels.get_mut(key) else {
            return;
        };
        let Phase::AwaitResp(hs) = &mut c.phase else {
            return;
        };
        let pair = hs.read_message(body).and_then(|_| hs.transport());
        let Ok(pair) = pair else {
            self.drop_candidate(key, None, out);
            return;
        };
        c.send = Some(pair.send);
        c.recv = Some(pair.receive);
        c.phase = Phase::Standby;
        c.deadline = now + SETUP_TIMEOUT_MS;
        let stream = c.stream;
        self.advance(stream, out);
    }

    // ---------------------------------------------------------------- pasarela

    fn on_init(&mut self, key: Key, body: &[u8], now: i64, out: &mut Vec<Action>) {
        if self.channels.contains_key(&key) || self.channels.len() >= MAX_CHANNELS {
            return;
        }
        let Ok(mut hs) = HandshakeState::responder(
            HandshakePattern::IK,
            PROLOGUE,
            self.identity.clone(),
            Some(self.random.clone()),
        ) else {
            return;
        };
        // Un INIT para otra clave no se descifra: se descarta sin responder.
        if hs.read_message(body).is_err() {
            return;
        }
        let Some(peer) = hs.remote_static() else {
            return;
        };
        if !self.peers.verified().contains(&peer) {
            return;
        }
        let pending = self
            .channels
            .values()
            .filter(|c| !c.initiator && c.peer == peer && matches!(c.phase, Phase::AwaitOpen))
            .count();
        if pending >= MAX_PER_PEER {
            return;
        }
        let Ok(m2) = hs.write_message(&[]) else {
            return;
        };
        let Ok(pair) = hs.transport() else {
            return;
        };
        out.push(Action::Send {
            link: key.0.clone(),
            frame: frame(RESP, key.1, &m2),
        });
        let stream = self.new_stream();
        self.channels.insert(
            key,
            Channel {
                stream,
                initiator: false,
                peer,
                phase: Phase::AwaitOpen,
                send: Some(pair.send),
                recv: Some(pair.receive),
                send_credit: 0,
                recv_left: 0,
                recv_pending: 0,
                deadline: now + SETUP_TIMEOUT_MS,
            },
        );
    }

    fn on_open(&mut self, key: &Key, target: Option<SocketAddr>, now: i64, out: &mut Vec<Action>) {
        let Some(target) = target else {
            self.close_channel(key, code::PROTOCOL, true, out);
            return;
        };
        let peer = self.channels[key].peer;
        let busy = self
            .channels
            .values()
            .filter(|c| {
                !c.initiator
                    && c.peer == peer
                    && matches!(c.phase, Phase::Connecting | Phase::Established)
            })
            .count()
            >= MAX_PER_PEER;
        let refuse = if !self.sharing(now) {
            Some(code::DENIED)
        } else if self.used >= self.share.quota_bytes {
            Some(code::QUOTA)
        } else if busy {
            Some(code::BUSY)
        } else {
            None
        };
        if let Some(why) = refuse {
            self.send_inner(key, &[OPENED, why], out);
            self.channels.remove(key);
            return;
        }
        let c = self.channels.get_mut(key).expect("canal");
        c.phase = Phase::Connecting;
        c.deadline = now + SETUP_TIMEOUT_MS;
        let stream = c.stream;
        self.streams.insert(stream, key.clone());
        out.push(Action::Connect {
            stream,
            peer,
            target,
        });
    }

    /// Resultado de conectar con el relé ([`Action::Connect`]): [`code::OK`] o
    /// el motivo del fallo.
    pub fn connect_result(&mut self, stream: u64, result: u8) -> Vec<Action> {
        let mut out = Vec::new();
        let Some(key) = self.streams.get(&stream).cloned() else {
            return out;
        };
        let connecting = matches!(
            self.channels.get(&key).map(|c| &c.phase),
            Some(Phase::Connecting)
        );
        if !connecting {
            return out;
        }
        if !self.send_inner(&key, &[OPENED, result], &mut out) {
            return out;
        }
        if result == code::OK {
            let c = self.channels.get_mut(&key).expect("canal");
            c.phase = Phase::Established;
            c.send_credit = WINDOW;
            c.recv_left = WINDOW;
        } else {
            self.channels.remove(&key);
            self.streams.remove(&stream);
            out.push(Action::Closed {
                stream,
                code: result,
            });
        }
        out
    }

    // ------------------------------------------------------------------- datos

    /// Cifra un mensaje interior y lo pone en cola. false si el canal ya no sirve.
    fn send_inner(&mut self, key: &Key, inner: &[u8], out: &mut Vec<Action>) -> bool {
        let Some(c) = self.channels.get_mut(key) else {
            return false;
        };
        let Some(cs) = c.send.as_mut() else {
            return false;
        };
        match cs.encrypt_with_ad(&[], inner) {
            Ok(ct) => {
                out.push(Action::Send {
                    link: key.0.clone(),
                    frame: frame(DATA, key.1, &ct),
                });
                true
            }
            Err(_) => false,
        }
    }

    /// Escribe datos de Tor. Devuelve cuántos bytes aceptó (lo que permite el
    /// crédito); el resto, tras [`Action::Writable`].
    pub fn send(&mut self, stream: u64, data: &[u8], now: i64) -> (usize, Vec<Action>) {
        let mut out = Vec::new();
        let Some(key) = self.streams.get(&stream).cloned() else {
            return (0, out);
        };
        let Some(c) = self.channels.get(&key) else {
            return (0, out);
        };
        if !c.established() {
            return (0, out);
        }
        let gateway = !c.initiator;
        let n = data.len().min(c.send_credit as usize);
        if gateway && !self.charge(&key, n, now, &mut out) {
            return (0, out);
        }
        let chunk_size = self.chunk_for(&key.0);
        for chunk in data[..n].chunks(chunk_size) {
            let mut inner = Vec::with_capacity(1 + chunk.len());
            inner.push(BYTES);
            inner.extend_from_slice(chunk);
            if !self.send_inner(&key, &inner, &mut out) {
                return (0, out);
            }
        }
        if let Some(c) = self.channels.get_mut(&key) {
            c.send_credit -= n as u32;
        }
        (n, out)
    }

    /// Cuenta bytes reenviados como pasarela. Si se acaba la cuota o se dejó de
    /// compartir, cierra el canal y devuelve false.
    fn charge(&mut self, key: &Key, n: usize, now: i64, out: &mut Vec<Action>) -> bool {
        if !self.sharing(now) {
            self.close_channel(key, code::DENIED, true, out);
            return false;
        }
        if self.used.saturating_add(n as u64) > self.share.quota_bytes {
            self.used = self.share.quota_bytes;
            self.close_channel(key, code::QUOTA, true, out);
            return false;
        }
        self.used += n as u64;
        true
    }

    /// El servicio entregó `n` bytes de [`Action::Data`] al socket local.
    pub fn consumed(&mut self, stream: u64, n: usize) -> Vec<Action> {
        let mut out = Vec::new();
        let Some(key) = self.streams.get(&stream).cloned() else {
            return out;
        };
        let Some(c) = self.channels.get_mut(&key) else {
            return out;
        };
        c.recv_pending = c.recv_pending.saturating_add(n as u32);
        if c.recv_pending < CREDIT_STEP {
            return out;
        }
        let grant = c.recv_pending;
        c.recv_pending = 0;
        c.recv_left = c.recv_left.saturating_add(grant);
        let mut inner = vec![CREDIT];
        inner.extend_from_slice(&grant.to_be_bytes());
        self.send_inner(&key, &inner, &mut out);
        out
    }

    /// Cierra un flujo desde este lado (el socket local se cerró).
    pub fn close(&mut self, stream: u64) -> Vec<Action> {
        let mut out = Vec::new();
        if let Some(key) = self.streams.get(&stream).cloned() {
            self.send_inner(&key, &[CLOSE, code::OK], &mut out);
            self.channels.remove(&key);
            self.streams.remove(&stream);
        } else if let Some(o) = self.openings.remove(&stream) {
            for k in o.candidates {
                if self.channels.get(&k).is_some_and(|c| c.send.is_some()) {
                    self.send_inner(&k, &[CLOSE, code::LOCAL], &mut out);
                }
                self.channels.remove(&k);
            }
        }
        out
    }

    /// Cierra un canal con el código dado, avisando al otro lado si se puede, y
    /// al servicio si el flujo ya era suyo.
    fn close_channel(&mut self, key: &Key, why: u8, notify_peer: bool, out: &mut Vec<Action>) {
        let Some(c) = self.channels.get(key) else {
            return;
        };
        let stream = c.stream;
        let known = self.streams.get(&stream) == Some(key);
        if self.openings.contains_key(&stream) {
            if notify_peer && c.send.is_some() {
                self.send_inner(key, &[CLOSE, why], out);
            }
            // Un cierre «normal» antes de OPENED no es una apertura: la pasarela
            // soltó el flujo sin llegar a conectar.
            let why = if why == code::OK {
                code::UNREACHABLE
            } else {
                why
            };
            self.drop_candidate(key, Some(why), out);
            return;
        }
        if notify_peer && c.send.is_some() {
            self.send_inner(key, &[CLOSE, why], out);
        }
        self.channels.remove(key);
        if known {
            self.streams.remove(&stream);
            out.push(Action::Closed { stream, code: why });
        }
    }

    fn on_data(&mut self, key: Key, body: &[u8], now: i64, out: &mut Vec<Action>) {
        let Some(c) = self.channels.get_mut(&key) else {
            // Canal desconocido (quizá este lado se reinició): que el otro lo cierre ya.
            out.push(Action::Send {
                link: key.0.clone(),
                frame: frame(ABORT, key.1, &[code::PROTOCOL]),
            });
            return;
        };
        let decrypted = c.recv.as_mut().map(|r| r.decrypt_with_ad(&[], body));
        let has_send = c.send.is_some();
        let initiator = c.initiator;
        let stream = c.stream;
        let phase = match c.phase {
            Phase::AwaitResp(_) => 0,
            Phase::Standby => 1,
            Phase::AwaitOpened => 2,
            Phase::AwaitOpen => 3,
            Phase::Connecting => 4,
            Phase::Established => 5,
        };
        let plain = match decrypted {
            Some(Ok(p)) if !p.is_empty() => p,
            _ => {
                if has_send {
                    out.push(Action::Send {
                        link: key.0.clone(),
                        frame: frame(ABORT, key.1, &[code::PROTOCOL]),
                    });
                }
                self.close_channel(&key, code::PROTOCOL, false, out);
                return;
            }
        };
        let (kind, rest) = (plain[0], &plain[1..]);
        match (phase, kind) {
            (3, OPEN) => self.on_open(&key, decode_target(rest), now, out),
            (2, OPENED) if rest.len() == 1 => self.on_opened(&key, rest[0], out),
            (5, BYTES) if !rest.is_empty() => {
                let c = self.channels.get_mut(&key).expect("canal");
                if rest.len() > c.recv_left as usize {
                    self.close_channel(&key, code::PROTOCOL, true, out);
                    return;
                }
                c.recv_left -= rest.len() as u32;
                if !initiator && !self.charge(&key, rest.len(), now, out) {
                    return;
                }
                out.push(Action::Data {
                    stream,
                    bytes: rest.to_vec(),
                });
            }
            (5, CREDIT) if rest.len() == 4 => {
                let n = u32::from_be_bytes([rest[0], rest[1], rest[2], rest[3]]);
                let c = self.channels.get_mut(&key).expect("canal");
                match c.send_credit.checked_add(n) {
                    Some(v) if v <= MAX_CREDIT && n > 0 => {
                        c.send_credit = v;
                        out.push(Action::Writable { stream });
                    }
                    _ => self.close_channel(&key, code::PROTOCOL, true, out),
                }
            }
            (_, CLOSE) if rest.len() == 1 => self.close_channel(&key, rest[0], false, out),
            _ => self.close_channel(&key, code::PROTOCOL, true, out),
        }
    }

    fn on_opened(&mut self, key: &Key, result: u8, out: &mut Vec<Action>) {
        let c = self.channels.get_mut(key).expect("canal");
        let stream = c.stream;
        if result != code::OK {
            self.drop_candidate(key, Some(result), out);
            return;
        }
        c.phase = Phase::Established;
        c.send_credit = WINDOW;
        c.recv_left = WINDOW;
        let gateway = c.peer;
        let Some(o) = self.openings.remove(&stream) else {
            return;
        };
        for k in o.candidates.iter().filter(|k| *k != key) {
            let established_handshake = self.channels.get(k).is_some_and(|c| c.send.is_some());
            if established_handshake {
                self.send_inner(k, &[CLOSE, code::LOCAL], out);
            }
            self.channels.remove(k);
        }
        self.streams.insert(stream, key.clone());
        out.push(Action::Opened { stream, gateway });
    }

    // ------------------------------------------------------------- entrada común

    /// Trama recibida por un enlace. Las que no son de salida se ignoran.
    pub fn on_frame(&mut self, link: &str, frame: &[u8], now: i64) -> Vec<Action> {
        let mut out = Vec::new();
        if frame.len() < HEADER || frame[0] != MAGIC || frame.len() > MAX_FRAME {
            return out;
        }
        let id = u32::from_be_bytes([frame[2], frame[3], frame[4], frame[5]]);
        let key = (link.to_string(), id);
        let body = &frame[HEADER..];
        match frame[1] {
            INIT => self.on_init(key, body, now, &mut out),
            RESP => self.on_resp(&key, body, now, &mut out),
            DATA => self.on_data(key, body, now, &mut out),
            ABORT => {
                let why = body.first().copied().unwrap_or(code::PROTOCOL);
                self.close_channel(&key, why, false, &mut out);
            }
            _ => {}
        }
        out
    }

    /// El enlace cayó: sus canales se cierran.
    pub fn link_down(&mut self, link: &str) -> Vec<Action> {
        let mut out = Vec::new();
        self.frame_limits.remove(link);
        let keys: Vec<Key> = self
            .channels
            .keys()
            .filter(|(l, _)| l == link)
            .cloned()
            .collect();
        for k in keys {
            self.close_channel(&k, code::LINK_DOWN, false, &mut out);
        }
        out
    }

    /// Vencimientos de apertura. Llamar cada pocos segundos.
    pub fn tick(&mut self, now: i64) -> Vec<Action> {
        let mut out = Vec::new();
        let expired: Vec<Key> = self
            .channels
            .iter()
            .filter(|(_, c)| !c.established() && now >= c.deadline)
            .map(|(k, _)| k.clone())
            .collect();
        for k in expired {
            let Some(c) = self.channels.get(&k) else {
                continue;
            };
            match c.phase {
                // Nadie respondió por ahí: no era la pasarela.
                Phase::AwaitResp(_) | Phase::Standby => self.drop_candidate(&k, None, &mut out),
                Phase::AwaitOpened => self.close_channel(&k, code::TIMEOUT, true, &mut out),
                Phase::AwaitOpen => {
                    self.channels.remove(&k);
                }
                Phase::Connecting => {
                    self.send_inner(&k, &[OPENED, code::TIMEOUT], &mut out);
                    self.close_channel(&k, code::TIMEOUT, false, &mut out);
                }
                Phase::Established => {}
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn targets_round_trip_and_reject_garbage() {
        for t in ["192.0.2.1:9001", "[2001:db8::1]:443"] {
            let t: SocketAddr = t.parse().unwrap();
            let enc = encode_target(t);
            assert_eq!(Some(t), decode_target(&enc[1..]));
        }
        assert_eq!(None, decode_target(&[4, 1, 2, 3, 4, 0, 0]));
        assert_eq!(None, decode_target(&[4, 1, 2, 3]));
        assert_eq!(None, decode_target(&[5, 1, 2, 3, 4, 0, 1]));
        assert_eq!(None, decode_target(&[]));
    }

    /// Dos extremos enlazados por "L": el cliente 1 y la pasarela 2, que comparte.
    fn established() -> (Egress, Egress, u64, u64) {
        use crate::crypto::OsRandom;
        let k1 = X25519KeyPair::from_private(&[1; 32]);
        let k2 = X25519KeyPair::from_private(&[2; 32]);
        let (p1, p2) = (k1.public_key(), k2.public_key());
        let mut c = Egress::new(k1, Arc::new(OsRandom), Box::new(move || vec![p2]));
        let mut g = Egress::new(k2, Arc::new(OsRandom), Box::new(move || vec![p1]));
        g.set_share(
            Share {
                enabled: true,
                quota_bytes: u64::MAX,
                expires_at: i64::MAX,
            },
            0,
        );
        let (s, first) = c.open("192.0.2.1:443".parse().unwrap(), &["L".into()], 0);
        // (true si la acción la produjo el cliente, acción)
        let mut q: Vec<(bool, Action)> = first.into_iter().map(|a| (true, a)).collect();
        let mut gs = 0;
        while let Some((from_client, a)) = q.pop() {
            let produced: Vec<(bool, Action)> = match a {
                Action::Send { frame, .. } if from_client => g
                    .on_frame("L", &frame, 0)
                    .into_iter()
                    .map(|a| (false, a))
                    .collect(),
                Action::Send { frame, .. } => c
                    .on_frame("L", &frame, 0)
                    .into_iter()
                    .map(|a| (true, a))
                    .collect(),
                Action::Connect { stream, .. } => {
                    gs = stream;
                    g.connect_result(stream, code::OK)
                        .into_iter()
                        .map(|a| (false, a))
                        .collect()
                }
                _ => Vec::new(),
            };
            q.extend(produced);
        }
        assert!(c.channels.values().all(|ch| ch.established()));
        (c, g, s, gs)
    }

    #[test]
    fn peer_ignoring_credit_is_cut_off() {
        let (mut c, mut g, s, gs) = established();
        // Un cliente roto que se salta el crédito.
        c.channels
            .values_mut()
            .for_each(|ch| ch.send_credit = 2 * WINDOW);
        let (n, acts) = c.send(s, &vec![0u8; WINDOW as usize + 1], 0);
        assert_eq!(WINDOW as usize + 1, n);
        let mut got = Vec::new();
        for a in acts {
            if let Action::Send { frame, .. } = a {
                got.extend(g.on_frame("L", &frame, 0));
            }
        }
        assert!(got.contains(&Action::Closed {
            stream: gs,
            code: code::PROTOCOL
        }));
        assert_eq!(0, g.channel_count());
    }

    #[test]
    fn credit_beyond_the_limit_is_a_protocol_error() {
        let (mut c, mut g, s, gs) = established();
        let key = g.streams[&gs].clone();
        let mut out = Vec::new();
        let mut inner = vec![CREDIT];
        inner.extend_from_slice(&(MAX_CREDIT).to_be_bytes());
        assert!(g.send_inner(&key, &inner, &mut out));
        let mut got = Vec::new();
        for a in out {
            if let Action::Send { frame, .. } = a {
                got.extend(c.on_frame("L", &frame, 0));
            }
        }
        assert!(got.contains(&Action::Closed {
            stream: s,
            code: code::PROTOCOL
        }));
    }

    #[test]
    fn largest_data_frame_fits() {
        assert_eq!(MAX_FRAME, HEADER + TAG + 1 + MAX_CHUNK);
    }
}
