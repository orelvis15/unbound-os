// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
//! Las decisiones del transporte Bluetooth LE, sin Android: a qué vecinos
//! conectarse y cuándo reintentar, los pasos de cada conexión, las colas de
//! envío, los plazos, y qué hacer cuando Bluetooth se apaga y se enciende.
//!
//! `BleTransport` (app de la malla) traduce cada aviso de Android a un
//! [`Event`] y ejecuta, en orden, las [`Command`] que salen. El reloj entra
//! como argumento. `BleLinkTable.java` es el oráculo: con los mismos eventos,
//! las mismas órdenes en el mismo orden y el mismo plazo siguiente.
//!
//! Un vecino puede tener dos enlaces: `c:` + dirección, donde este teléfono
//! es el central (escribe en RX), y `p:` + dirección, donde es el periférico
//! (notifica por TX).

use std::collections::{BTreeMap, VecDeque};
use std::ops::Bound;

/// Conexiones que este teléfono abre a la vez.
pub const MAX_CENTRAL_LINKS: usize = 7;
/// Desde que se pide la conexión hasta que el enlace sirve.
pub const CONNECT_TIMEOUT_MS: i64 = 8_000;
/// Lo que se espera el acuse de una escritura o de una notificación.
pub const ACK_TIMEOUT_MS: i64 = 3_000;
/// Android detiene los escaneos largos; Neo Mambí los reinicia cada 30 s.
pub const SCAN_RESTART_MS: i64 = 30_000;
/// Si el servidor GATT no abre con Bluetooth encendido, se prueba otra vez.
pub const REOPEN_MS: i64 = 5_000;
/// Pasado este tiempo desde su último plazo, un vecino vuelve a la primera espera.
pub const RETRY_FORGET_MS: i64 = 60_000;
/// Vecinos fallidos que se recuerdan: las direcciones cambian cada pocos
/// minutos y sin tope la lista crecería siempre.
pub const MAX_RETRIES: usize = 256;
/// Octetos en cola por enlace: más de veinte mensajes del tamaño máximo.
pub const MAX_QUEUED_BYTES: usize = 512 * 1024;
/// MTU que se pide: 509 octetos por trama, como Neo Mambí.
pub const REQUESTED_MTU: i32 = 512;
/// MTU de una conexión que no la negocia.
pub const DEFAULT_MTU: i32 = 23;
/// Tamaño máximo de un atributo GATT. Desde Android 14 la MTU es siempre 517
/// y escribir 514 octetos lanzaría `IllegalArgumentException`.
pub const MAX_FRAME: i32 = 512;

/// Esperas antes de volver a un vecino que falló.
const BACKOFF_MS: [i64; 4] = [1_000, 2_000, 4_000, 5_000];

/// Lo que le pasa al transporte (`BleEvent`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event<'a> {
    /// El nodo pide el transporte; `ready`: Bluetooth encendido y con permisos.
    Start {
        ready: bool,
    },
    Stop,
    /// Bluetooth se enciende o se apaga.
    Radio {
        ready: bool,
    },
    /// Resultado de [`Command::Open`].
    Opened {
        ok: bool,
        scanning: bool,
    },
    /// El escaneo ve un vecino con el servicio de la malla.
    ScanHit {
        addr: &'a str,
    },
    /// Conectado, o desconectado o imposible de conectar.
    ClientState {
        conn: i64,
        connected: bool,
    },
    /// Servicios descubiertos; `ok`: está el de la malla, con TX y RX.
    Services {
        conn: i64,
        ok: bool,
    },
    ClientMtu {
        conn: i64,
        mtu: i32,
        ok: bool,
    },
    /// Notificaciones de TX activadas en el vecino.
    Subscribed {
        conn: i64,
        ok: bool,
    },
    /// Acuse de [`Command::Write`], o `false` si no se pudo escribir.
    Written {
        conn: i64,
        ok: bool,
    },
    ClientFrame {
        conn: i64,
        frame: &'a [u8],
    },
    /// Un central se desconecta del servidor GATT.
    ServerGone {
        addr: &'a str,
    },
    ServerMtu {
        addr: &'a str,
        mtu: i32,
    },
    /// Un central activa o desactiva las notificaciones de TX.
    ServerSubscribed {
        addr: &'a str,
        enable: bool,
    },
    /// Un central escribe en RX.
    ServerFrame {
        addr: &'a str,
        frame: &'a [u8],
    },
    /// Acuse de [`Command::Notify`], o que no se pudo notificar.
    Notified,
    /// El nodo envía una trama por un enlace.
    Send {
        link: &'a str,
        frame: &'a [u8],
    },
    /// Vence [`BleLinks::deadline`].
    Tick,
}

/// Lo que tiene que hacer el transporte (`BleCommand`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    /// Abrir el servidor GATT, anunciarse y escanear; se contesta con `Opened`.
    Open,
    /// Cerrar servidor, anuncio y escaneo.
    Close,
    RestartScan,
    Connect {
        conn: i64,
        addr: String,
    },
    Discover {
        conn: i64,
    },
    RequestMtu {
        conn: i64,
        mtu: i32,
    },
    /// Activar las notificaciones de TX del vecino.
    Subscribe {
        conn: i64,
    },
    /// Escribir en RX.
    Write {
        conn: i64,
        frame: Vec<u8>,
    },
    Disconnect {
        conn: i64,
    },
    /// Notificar por TX.
    Notify {
        addr: String,
        frame: Vec<u8>,
    },
    /// El enlace sirve. `conn` es 0 si este teléfono es el periférico.
    LinkUp {
        conn: i64,
        id: String,
        max_frame: i32,
    },
    LinkDown {
        id: String,
    },
    LinkMtu {
        id: String,
        max_frame: i32,
    },
    /// Entregar la trama al nodo.
    Frame {
        id: String,
        frame: Vec<u8>,
    },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Radio {
    Closed,
    Opening,
    Open,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    Connecting,
    Discovering,
    Negotiating,
    Subscribing,
    Linked,
}

/// Tramas pendientes de un enlace, con tope de octetos.
#[derive(Default)]
struct Queue {
    frames: VecDeque<Vec<u8>>,
    bytes: usize,
}

impl Queue {
    fn push(&mut self, frame: &[u8]) {
        if self.bytes + frame.len() <= MAX_QUEUED_BYTES {
            self.bytes += frame.len();
            self.frames.push_back(frame.to_vec());
        }
    }

    fn pop(&mut self) -> Option<Vec<u8>> {
        let frame = self.frames.pop_front()?;
        self.bytes -= frame.len();
        Some(frame)
    }
}

struct Central {
    addr: String,
    step: Step,
    max_frame: i32,
    queue: Queue,
    writing: bool,
    /// De la conexión hasta que hay enlace; después, de la escritura en curso.
    deadline: Option<i64>,
}

impl Central {
    fn id(&self) -> String {
        format!("c:{}", self.addr)
    }

    /// La siguiente escritura, si no hay otra en curso.
    fn write_next(&mut self, conn: i64, now: i64, out: &mut Vec<Command>) {
        if self.step != Step::Linked || self.writing {
            return;
        }
        if let Some(frame) = self.queue.pop() {
            self.writing = true;
            self.deadline = Some(now + ACK_TIMEOUT_MS);
            out.push(Command::Write { conn, frame });
        }
    }
}

struct Peripheral {
    max_frame: i32,
    queue: Queue,
}

struct Retry {
    until: i64,
    attempt: usize,
}

/// Estado de los enlaces Bluetooth LE. Los mapas van ordenados para dar
/// siempre las mismas órdenes en el mismo orden.
pub struct BleLinks {
    wanted: bool,
    radio: Radio,
    next_conn: i64,
    centrals: BTreeMap<i64, Central>,
    peripherals: BTreeMap<String, Peripheral>,
    server_mtu: BTreeMap<String, i32>,
    retries: BTreeMap<String, Retry>,
    /// Central al que se notifica ahora y cuándo se deja de esperar su acuse:
    /// el servidor va de una en una para todos.
    notifying: Option<(String, i64)>,
    last_notified: String,
    scan_deadline: Option<i64>,
    reopen_deadline: Option<i64>,
}

impl Default for BleLinks {
    fn default() -> Self {
        Self::new()
    }
}

impl BleLinks {
    pub fn new() -> Self {
        BleLinks {
            wanted: false,
            radio: Radio::Closed,
            next_conn: 1,
            centrals: BTreeMap::new(),
            peripherals: BTreeMap::new(),
            server_mtu: BTreeMap::new(),
            retries: BTreeMap::new(),
            notifying: None,
            last_notified: String::new(),
            scan_deadline: None,
            reopen_deadline: None,
        }
    }

    /// Anota el evento, ocurrido en `now`, y dice qué hacer, en orden.
    pub fn on(&mut self, event: Event<'_>, now: i64) -> Vec<Command> {
        let mut out = Vec::new();
        let o = &mut out;
        match event {
            Event::Start { ready } => {
                self.wanted = true;
                if ready {
                    self.open(o);
                }
            }
            Event::Stop => {
                self.wanted = false;
                self.teardown(o);
            }
            Event::Radio { .. } if !self.wanted => {}
            Event::Radio { ready: true } => self.open(o),
            Event::Radio { ready: false } => self.teardown(o),
            Event::Opened { ok, scanning } => self.opened(ok, scanning, now, o),
            Event::ScanHit { addr } => self.scan_hit(addr, now, o),
            Event::ClientState { conn, connected } => self.client_state(conn, connected, now, o),
            Event::Services { conn, ok } => {
                if self.step(conn) == Some(Step::Discovering) {
                    let next = Command::RequestMtu {
                        conn,
                        mtu: REQUESTED_MTU,
                    };
                    self.advance(conn, ok, Step::Negotiating, next, now, o);
                }
            }
            Event::ClientMtu { conn, mtu, ok } => self.client_mtu(conn, mtu, ok, o),
            Event::Subscribed { conn, ok } => self.subscribed(conn, ok, now, o),
            Event::Written { conn, ok } => self.written(conn, ok, now, o),
            Event::ClientFrame { conn, frame } => {
                if let Some(c) = self.centrals.get(&conn)
                    && c.step == Step::Linked
                {
                    o.push(Command::Frame {
                        id: c.id(),
                        frame: frame.to_vec(),
                    });
                }
            }
            Event::ServerGone { addr } => {
                self.server_mtu.remove(addr);
                self.drop_peripheral(addr, now, o);
            }
            Event::ServerMtu { addr, mtu } => self.server_mtu(addr, mtu, o),
            Event::ServerSubscribed { addr, enable: true } => self.add_peripheral(addr, o),
            Event::ServerSubscribed {
                addr,
                enable: false,
            } => self.drop_peripheral(addr, now, o),
            Event::ServerFrame { addr, frame } => {
                if self.peripherals.contains_key(addr) {
                    o.push(Command::Frame {
                        id: format!("p:{addr}"),
                        frame: frame.to_vec(),
                    });
                }
            }
            Event::Notified => {
                if self.notifying.take().is_some() {
                    self.notify_next(now, o);
                }
            }
            Event::Send { link, frame } => self.send(link, frame, now, o),
            Event::Tick => self.tick(now, o),
        }
        out
    }

    /// Cuándo hay que entregar el próximo [`Event::Tick`].
    pub fn deadline(&self) -> Option<i64> {
        self.centrals
            .values()
            .filter_map(|c| c.deadline)
            .chain(self.notifying.as_ref().map(|(_, at)| *at))
            .chain(self.scan_deadline)
            .chain(self.reopen_deadline)
            .min()
    }

    // ------------------------------------------------------------- radio

    fn open(&mut self, out: &mut Vec<Command>) {
        if self.radio == Radio::Closed {
            self.radio = Radio::Opening;
            self.reopen_deadline = None;
            out.push(Command::Open);
        }
    }

    fn opened(&mut self, ok: bool, scanning: bool, now: i64, out: &mut Vec<Command>) {
        if self.radio != Radio::Opening {
            return;
        }
        if ok {
            self.radio = Radio::Open;
            self.scan_deadline = scanning.then_some(now + SCAN_RESTART_MS);
        } else {
            self.radio = Radio::Closed;
            self.reopen_deadline = Some(now + REOPEN_MS);
            out.push(Command::Close);
        }
    }

    /// Todos los enlaces abajo y la radio cerrada. No quedan plazos.
    fn teardown(&mut self, out: &mut Vec<Command>) {
        self.reopen_deadline = None;
        if self.radio == Radio::Closed {
            return;
        }
        for (conn, c) in std::mem::take(&mut self.centrals) {
            hang_up(conn, &c, out);
        }
        for addr in std::mem::take(&mut self.peripherals).into_keys() {
            out.push(Command::LinkDown {
                id: format!("p:{addr}"),
            });
        }
        self.server_mtu.clear();
        self.retries.clear();
        self.notifying = None;
        self.scan_deadline = None;
        self.radio = Radio::Closed;
        out.push(Command::Close);
    }

    // ------------------------------------------------------------- central

    fn scan_hit(&mut self, addr: &str, now: i64, out: &mut Vec<Command>) {
        if self.radio != Radio::Open
            || self.centrals.len() >= MAX_CENTRAL_LINKS
            || self.centrals.values().any(|c| c.addr == addr)
            || self.retries.get(addr).is_some_and(|r| now < r.until)
        {
            return;
        }
        let conn = self.next_conn;
        self.next_conn += 1;
        self.centrals.insert(
            conn,
            Central {
                addr: addr.to_string(),
                step: Step::Connecting,
                max_frame: frame_for(DEFAULT_MTU),
                queue: Queue::default(),
                writing: false,
                deadline: Some(now + CONNECT_TIMEOUT_MS),
            },
        );
        out.push(Command::Connect {
            conn,
            addr: addr.to_string(),
        });
    }

    /// Paso de una conexión propia. Los avisos de una ya cerrada llegan con
    /// un número que no está y no hacen nada.
    fn step(&self, conn: i64) -> Option<Step> {
        self.centrals.get(&conn).map(|c| c.step)
    }

    /// Pasa a `step` con la orden `next`, o cierra si el paso anterior falló.
    fn advance(
        &mut self,
        conn: i64,
        ok: bool,
        step: Step,
        next: Command,
        now: i64,
        out: &mut Vec<Command>,
    ) {
        if !ok {
            self.fail(conn, now, out);
        } else if let Some(c) = self.centrals.get_mut(&conn) {
            c.step = step;
            out.push(next);
        }
    }

    fn client_state(&mut self, conn: i64, connected: bool, now: i64, out: &mut Vec<Command>) {
        if !connected || self.step(conn) == Some(Step::Connecting) {
            let next = Command::Discover { conn };
            self.advance(conn, connected, Step::Discovering, next, now, out);
        }
    }

    /// La MTU es de la conexión física, que comparten los dos sentidos: el
    /// aviso puede llegar sin haberla pedido, antes de descubrir los servicios
    /// o con el enlace en uso. Solo la respuesta a la petición hace avanzar.
    fn client_mtu(&mut self, conn: i64, mtu: i32, ok: bool, out: &mut Vec<Command>) {
        let Some(c) = self.centrals.get_mut(&conn) else {
            return;
        };
        if c.step == Step::Negotiating {
            c.max_frame = frame_for(if ok { mtu } else { DEFAULT_MTU });
            c.step = Step::Subscribing;
            out.push(Command::Subscribe { conn });
        } else if ok && c.max_frame != frame_for(mtu) {
            c.max_frame = frame_for(mtu);
            if c.step == Step::Linked {
                out.push(Command::LinkMtu {
                    id: c.id(),
                    max_frame: c.max_frame,
                });
            }
        }
    }

    fn subscribed(&mut self, conn: i64, ok: bool, now: i64, out: &mut Vec<Command>) {
        let Some(c) = self.centrals.get_mut(&conn) else {
            return;
        };
        if c.step != Step::Subscribing {
            return;
        }
        if !ok {
            self.fail(conn, now, out);
            return;
        }
        c.step = Step::Linked;
        c.deadline = None;
        self.retries.remove(&c.addr);
        out.push(Command::LinkUp {
            conn,
            id: c.id(),
            max_frame: c.max_frame,
        });
    }

    fn written(&mut self, conn: i64, ok: bool, now: i64, out: &mut Vec<Command>) {
        let Some(c) = self.centrals.get_mut(&conn) else {
            return;
        };
        if !c.writing {
            return;
        }
        c.writing = false;
        c.deadline = None;
        if ok {
            c.write_next(conn, now, out);
        } else {
            self.fail(conn, now, out);
        }
    }

    /// Cierra la conexión y apunta cuándo volver: 1, 2, 4 y 5 s.
    fn fail(&mut self, conn: i64, now: i64, out: &mut Vec<Command>) {
        let Some(c) = self.centrals.remove(&conn) else {
            return;
        };
        self.retries.retain(|_, r| r.until + RETRY_FORGET_MS > now);
        let attempt = match self.retries.get(&c.addr) {
            None => 0,
            Some(r) => (r.attempt + 1).min(BACKOFF_MS.len() - 1),
        };
        if self.retries.len() >= MAX_RETRIES && !self.retries.contains_key(&c.addr) {
            let oldest = self.retries.iter().min_by_key(|(_, r)| r.until);
            if let Some(addr) = oldest.map(|(a, _)| a.clone()) {
                self.retries.remove(&addr);
            }
        }
        let until = now + BACKOFF_MS[attempt];
        self.retries
            .insert(c.addr.clone(), Retry { until, attempt });
        hang_up(conn, &c, out);
    }

    // ------------------------------------------------------------- periférico

    fn server_mtu(&mut self, addr: &str, mtu: i32, out: &mut Vec<Command>) {
        if self.radio != Radio::Open {
            return;
        }
        self.server_mtu.insert(addr.to_string(), mtu);
        if let Some(p) = self.peripherals.get_mut(addr)
            && p.max_frame != frame_for(mtu)
        {
            p.max_frame = frame_for(mtu);
            out.push(Command::LinkMtu {
                id: format!("p:{addr}"),
                max_frame: p.max_frame,
            });
        }
    }

    fn add_peripheral(&mut self, addr: &str, out: &mut Vec<Command>) {
        if self.radio != Radio::Open || self.peripherals.contains_key(addr) {
            return;
        }
        let max_frame = frame_for(self.server_mtu.get(addr).copied().unwrap_or(DEFAULT_MTU));
        self.peripherals.insert(
            addr.to_string(),
            Peripheral {
                max_frame,
                queue: Queue::default(),
            },
        );
        out.push(Command::LinkUp {
            conn: 0,
            id: format!("p:{addr}"),
            max_frame,
        });
    }

    fn drop_peripheral(&mut self, addr: &str, now: i64, out: &mut Vec<Command>) {
        if self.peripherals.remove(addr).is_none() {
            return;
        }
        out.push(Command::LinkDown {
            id: format!("p:{addr}"),
        });
        // Su acuse ya no llegará: los demás no tienen por qué esperarlo.
        if self.notifying.take_if(|(to, _)| to == addr).is_some() {
            self.notify_next(now, out);
        }
    }

    /// Una trama por central y vuelta, para que uno lento no pare a los demás.
    fn notify_next(&mut self, now: i64, out: &mut Vec<Command>) {
        if self.notifying.is_some() {
            return;
        }
        let after = (
            Bound::Excluded(self.last_notified.as_str()),
            Bound::Unbounded,
        );
        let waiting = |(_, p): &(&String, &Peripheral)| !p.queue.frames.is_empty();
        let next = self
            .peripherals
            .range::<str, _>(after)
            .find(waiting)
            .or_else(|| self.peripherals.iter().find(waiting))
            .map(|(addr, _)| addr.clone());
        let Some(addr) = next else { return };
        let Some(frame) = self.peripherals.get_mut(&addr).and_then(|p| p.queue.pop()) else {
            return;
        };
        self.last_notified.clone_from(&addr);
        self.notifying = Some((addr.clone(), now + ACK_TIMEOUT_MS));
        out.push(Command::Notify { addr, frame });
    }

    // ------------------------------------------------------------- los dos

    fn send(&mut self, link: &str, frame: &[u8], now: i64, out: &mut Vec<Command>) {
        let fits = |max: i32| i32::try_from(frame.len()).is_ok_and(|n| n <= max);
        if let Some(addr) = link.strip_prefix("p:") {
            if let Some(p) = self.peripherals.get_mut(addr)
                && fits(p.max_frame)
            {
                p.queue.push(frame);
                self.notify_next(now, out);
            }
        } else if let Some(addr) = link.strip_prefix("c:")
            && let Some((conn, c)) = self.centrals.iter_mut().find(|(_, c)| c.addr == addr)
            && c.step == Step::Linked
            && fits(c.max_frame)
        {
            c.queue.push(frame);
            c.write_next(*conn, now, out);
        }
    }

    fn tick(&mut self, now: i64, out: &mut Vec<Command>) {
        let due = |at: Option<i64>| at.is_some_and(|at| at <= now);
        let late: Vec<i64> = self
            .centrals
            .iter()
            .filter(|(_, c)| due(c.deadline))
            .map(|(conn, _)| *conn)
            .collect();
        for conn in late {
            self.fail(conn, now, out);
        }
        if self.notifying.take_if(|(_, at)| *at <= now).is_some() {
            self.notify_next(now, out);
        }
        if due(self.scan_deadline) {
            self.scan_deadline = Some(now + SCAN_RESTART_MS);
            out.push(Command::RestartScan);
        }
        if due(self.reopen_deadline) {
            self.open(out);
        }
    }
}

fn hang_up(conn: i64, c: &Central, out: &mut Vec<Command>) {
    if c.step == Step::Linked {
        out.push(Command::LinkDown { id: c.id() });
    }
    out.push(Command::Disconnect { conn });
}

/// Una escritura o notificación gasta 3 octetos de la MTU.
fn frame_for(mtu: i32) -> i32 {
    (mtu.max(DEFAULT_MTU) - 3).min(MAX_FRAME)
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "AA:00:00:00:00:01";
    const B: &str = "BB:00:00:00:00:02";

    fn opened() -> BleLinks {
        let mut l = BleLinks::new();
        assert_eq!(l.on(Event::Start { ready: true }, 0), [Command::Open]);
        let ok = Event::Opened {
            ok: true,
            scanning: true,
        };
        assert!(l.on(ok, 0).is_empty());
        l
    }

    /// Enlace como central ya en uso; devuelve su número.
    fn linked(l: &mut BleLinks, addr: &str, now: i64) -> i64 {
        let Some(Command::Connect { conn, .. }) = l.on(Event::ScanHit { addr }, now).pop() else {
            panic!("no conecta con {addr}");
        };
        let connected = true;
        l.on(Event::ClientState { conn, connected }, now);
        l.on(Event::Services { conn, ok: true }, now);
        let mtu = 517;
        l.on(
            Event::ClientMtu {
                conn,
                mtu,
                ok: true,
            },
            now,
        );
        let up = l.on(Event::Subscribed { conn, ok: true }, now);
        let id = format!("c:{addr}");
        let max_frame = MAX_FRAME;
        assert_eq!(
            up,
            [Command::LinkUp {
                conn,
                id,
                max_frame
            }]
        );
        conn
    }

    #[test]
    fn radio_off_and_on_brings_the_transport_back() {
        let mut l = opened();
        let conn = linked(&mut l, A, 10);
        assert_eq!(
            l.on(Event::Radio { ready: false }, 20),
            [
                Command::LinkDown {
                    id: format!("c:{A}")
                },
                Command::Disconnect { conn },
                Command::Close,
            ]
        );
        assert_eq!(l.deadline(), None);
        assert_eq!(l.on(Event::Radio { ready: true }, 30), [Command::Open]);
    }

    #[test]
    fn a_whole_message_fits_in_the_queue() {
        let mut l = opened();
        let conn = linked(&mut l, A, 0);
        let link = format!("c:{A}");
        let frame = [7u8; 190];
        let mut sent = 0;
        for _ in 0..120 {
            sent += l
                .on(
                    Event::Send {
                        link: &link,
                        frame: &frame,
                    },
                    0,
                )
                .len();
        }
        while !l.on(Event::Written { conn, ok: true }, 1).is_empty() {
            sent += 1;
        }
        assert_eq!(sent, 120);
    }

    #[test]
    fn slow_central_does_not_block_the_others() {
        let mut l = opened();
        for addr in [A, B] {
            l.on(Event::ServerMtu { addr, mtu: 517 }, 0);
            l.on(Event::ServerSubscribed { addr, enable: true }, 0);
        }
        let mut order = Vec::new();
        for (link, n) in [(A, 1), (A, 2), (B, 3)] {
            let link = format!("p:{link}");
            order.extend(l.on(
                Event::Send {
                    link: &link,
                    frame: &[n],
                },
                0,
            ));
        }
        order.extend(l.on(Event::Notified, 1));
        order.extend(l.on(Event::Notified, 2));
        let to = |addr: &str, n| Command::Notify {
            addr: addr.to_string(),
            frame: vec![n],
        };
        assert_eq!(order, [to(A, 1), to(B, 3), to(A, 2)]);
    }

    #[test]
    fn forgotten_neighbours_do_not_pile_up() {
        let mut l = opened();
        for i in 0..1_000 {
            let addr = format!("{i:017}");
            let hit = l.on(Event::ScanHit { addr: &addr }, i);
            let Some(Command::Connect { conn, .. }) = hit.first() else {
                panic!("no conecta");
            };
            let (conn, connected) = (*conn, false);
            l.on(Event::ClientState { conn, connected }, i);
        }
        assert_eq!(l.retries.len(), MAX_RETRIES);
    }
}
