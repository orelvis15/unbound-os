// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
//! Une [`Egress`] (sin E/S) con sockets locales y con los enlaces de la malla.
//!
//! - Cliente: [`Driver::open`] devuelve un extremo de un socket local ya unido con
//!   una pasarela. Lo que se escribe en él viaja cifrado por la malla.
//! - Pasarela: cada petición de un contacto va a [`Host::relay`] con el otro
//!   extremo de un socket local; quien conecta con el relé es el túnel.
//!
//! Hilos: uno envía las tramas en el orden en que se cifraron (los nonces de Noise
//! son consecutivos y una trama fuera de orden cerraría el canal), otro marca el
//! tiempo, y cada flujo tiene un lector y un escritor de su socket. El crédito se
//! devuelve después de escribir en el socket, así que en memoria no se acumula más
//! que la ventana de cada canal.

use std::collections::{BTreeSet, HashMap};
use std::io::{Read, Write};
use std::net::{Shutdown, SocketAddr};
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use super::{Action, Egress, MIN_FRAME, SETUP_TIMEOUT_MS, Share, code, is_egress_frame};
use crate::util::Clock;

/// Lo que el conductor necesita de fuera.
pub trait Host: Send + Sync + 'static {
    /// Envía una trama por un enlace. Se llama desde un solo hilo y en orden.
    fn send(&self, link: &str, frame: Vec<u8>);
    /// Pasarela: conecta `fd` (pasa a quien lo recibe) con el relé `target` y copia
    /// bytes en los dos sentidos. Puede bloquear. Devuelve uno de [`code`].
    fn relay(&self, fd: OwnedFd, target: SocketAddr) -> u8;
}

/// Cada cuánto se revisan los vencimientos.
const TICK: Duration = Duration::from_millis(500);
/// Lectura del socket local.
const READ_BUF: usize = 16 * 1024;
/// Plazo total de [`Driver::open`]: varias pasarelas, una tras otra.
const OPEN_LIMIT: Duration = Duration::from_millis(4 * SETUP_TIMEOUT_MS as u64);

struct Stream {
    /// Para despertar al lector al cerrar.
    socket: UnixStream,
    /// Datos hacia el socket local. Al soltarlo, el escritor vacía lo pendiente y
    /// cierra la escritura.
    writer: Option<Sender<Vec<u8>>>,
    /// Se puede enviar: abierto, o llegó crédito.
    ready: bool,
}

struct State {
    egress: Egress,
    links: BTreeSet<String>,
    streams: HashMap<u64, Stream>,
    /// Aperturas del cliente en espera: `None` hasta saber el resultado.
    pending: HashMap<u64, Option<u8>>,
    /// Hacia el hilo que envía las tramas; `None` al parar.
    frames: Option<Sender<(String, Vec<u8>)>>,
}

struct Inner {
    state: Mutex<State>,
    changed: Condvar,
    host: Arc<dyn Host>,
    clock: Arc<dyn Clock>,
    stop: AtomicBool,
}

/// Salida por la malla en marcha: protocolo, sockets e hilos.
pub struct Driver {
    inner: Arc<Inner>,
    threads: Mutex<Vec<JoinHandle<()>>>,
}

impl Inner {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn wait<'a>(&self, st: MutexGuard<'a, State>) -> MutexGuard<'a, State> {
        match self.changed.wait_timeout(st, TICK) {
            Ok((g, _)) => g,
            Err(e) => e.into_inner().0,
        }
    }

    fn now(&self) -> i64 {
        self.clock.now_millis()
    }
}

/// Quita un flujo: el lector se despierta y el escritor termina tras vaciar lo
/// pendiente.
fn remove_stream(st: &mut State, stream: u64) {
    if let Some(s) = st.streams.remove(&stream) {
        let _ = s.socket.shutdown(Shutdown::Read);
    }
}

fn dispatch(inner: &Arc<Inner>, st: &mut State, actions: Vec<Action>) {
    let mut queue = std::collections::VecDeque::from(actions);
    while let Some(a) = queue.pop_front() {
        match a {
            Action::Send { link, frame } => {
                if let Some(tx) = &st.frames {
                    let _ = tx.send((link, frame));
                }
            }
            Action::Opened { stream, .. } => {
                if let Some(p) = st.pending.get_mut(&stream) {
                    *p = Some(code::OK);
                }
                if let Some(s) = st.streams.get_mut(&stream) {
                    s.ready = true;
                }
                inner.changed.notify_all();
            }
            Action::Connect { stream, target, .. } => {
                queue.extend(start_relay(inner, st, stream, target));
            }
            Action::Data { stream, bytes } => {
                if let Some(w) = st.streams.get(&stream).and_then(|s| s.writer.as_ref()) {
                    let _ = w.send(bytes);
                }
            }
            Action::Writable { stream } => {
                if let Some(s) = st.streams.get_mut(&stream) {
                    s.ready = true;
                }
                inner.changed.notify_all();
            }
            Action::Closed { stream, code } => {
                if let Some(p) = st.pending.get_mut(&stream) {
                    p.get_or_insert(code);
                }
                remove_stream(st, stream);
                inner.changed.notify_all();
            }
        }
    }
}

/// Registra el socket de un flujo y arranca su lector y su escritor.
fn register(inner: &Arc<Inner>, st: &mut State, stream: u64, ours: UnixStream) -> bool {
    let (Ok(r), Ok(w)) = (ours.try_clone(), ours.try_clone()) else {
        return false;
    };
    let (tx, rx) = mpsc::channel();
    st.streams.insert(
        stream,
        Stream {
            socket: ours,
            writer: Some(tx),
            ready: false,
        },
    );
    let i = inner.clone();
    let spawned_r = thread::Builder::new()
        .name("egress-read".into())
        .spawn(move || reader(i, stream, r))
        .is_ok();
    let i = inner.clone();
    let spawned_w = thread::Builder::new()
        .name("egress-write".into())
        .spawn(move || writer(i, stream, w, rx))
        .is_ok();
    spawned_r && spawned_w
}

/// Pasarela: un contacto pide un relé. El túnel conecta en otro hilo.
fn start_relay(inner: &Arc<Inner>, st: &mut State, stream: u64, target: SocketAddr) -> Vec<Action> {
    let Ok((ours, theirs)) = UnixStream::pair() else {
        return st.egress.connect_result(stream, code::UNREACHABLE);
    };
    if !register(inner, st, stream, ours) {
        remove_stream(st, stream);
        return st.egress.connect_result(stream, code::UNREACHABLE);
    }
    let i = inner.clone();
    let spawned = thread::Builder::new()
        .name("egress-relay".into())
        .spawn(move || {
            let result = i.host.relay(theirs.into(), target);
            let mut st = i.lock();
            let actions = st.egress.connect_result(stream, result);
            if result == code::OK
                && let Some(s) = st.streams.get_mut(&stream)
            {
                s.ready = true;
            }
            dispatch(&i, &mut st, actions);
            i.changed.notify_all();
        })
        .is_ok();
    if spawned {
        Vec::new()
    } else {
        remove_stream(st, stream);
        st.egress.connect_result(stream, code::UNREACHABLE)
    }
}

/// Socket local → canal, al ritmo del crédito.
fn reader(inner: Arc<Inner>, stream: u64, mut sock: UnixStream) {
    // No se lee hasta que el canal está abierto: en la pasarela, un cierre del
    // túnel no debe adelantarse a su respuesta.
    {
        let mut st = inner.lock();
        loop {
            match st.streams.get(&stream) {
                None => return,
                Some(s) if s.ready => break,
                Some(_) if inner.stop.load(Ordering::SeqCst) => return,
                Some(_) => st = inner.wait(st),
            }
        }
    }
    let mut buf = vec![0u8; READ_BUF];
    loop {
        let n = sock.read(&mut buf).unwrap_or(0);
        let mut st = inner.lock();
        if n == 0 {
            // Se cerró el socket local, o lo cerramos al terminar el canal.
            if st.streams.contains_key(&stream) {
                let actions = st.egress.close(stream);
                remove_stream(&mut st, stream);
                if let Some(p) = st.pending.get_mut(&stream) {
                    p.get_or_insert(code::LOCAL);
                }
                dispatch(&inner, &mut st, actions);
                inner.changed.notify_all();
            }
            return;
        }
        let mut off = 0;
        while off < n {
            match st.streams.get(&stream) {
                None => return,
                Some(s) if !s.ready => {
                    if inner.stop.load(Ordering::SeqCst) {
                        return;
                    }
                    st = inner.wait(st);
                    continue;
                }
                Some(_) => {}
            }
            let now = inner.now();
            let (accepted, actions) = st.egress.send(stream, &buf[off..n], now);
            dispatch(&inner, &mut st, actions);
            off += accepted;
            if accepted == 0
                && let Some(s) = st.streams.get_mut(&stream)
            {
                s.ready = false;
            }
        }
    }
}

/// Canal → socket local. El crédito vuelve cuando los datos ya están escritos.
fn writer(inner: Arc<Inner>, stream: u64, mut sock: UnixStream, rx: Receiver<Vec<u8>>) {
    for bytes in rx {
        if sock.write_all(&bytes).is_err() {
            let mut st = inner.lock();
            if st.streams.contains_key(&stream) {
                let actions = st.egress.close(stream);
                remove_stream(&mut st, stream);
                dispatch(&inner, &mut st, actions);
            }
            return;
        }
        let mut st = inner.lock();
        let actions = st.egress.consumed(stream, bytes.len());
        dispatch(&inner, &mut st, actions);
    }
    let _ = sock.shutdown(Shutdown::Write);
}

impl Driver {
    /// Arranca el conductor. `egress` ya trae la identidad y los contactos.
    pub fn new(egress: Egress, host: Arc<dyn Host>, clock: Arc<dyn Clock>) -> Driver {
        let (tx, rx) = mpsc::channel::<(String, Vec<u8>)>();
        let inner = Arc::new(Inner {
            state: Mutex::new(State {
                egress,
                links: BTreeSet::new(),
                streams: HashMap::new(),
                pending: HashMap::new(),
                frames: Some(tx),
            }),
            changed: Condvar::new(),
            host,
            clock,
            stop: AtomicBool::new(false),
        });
        let mut threads = Vec::new();
        let i = inner.clone();
        if let Ok(t) = thread::Builder::new()
            .name("egress-frames".into())
            .spawn(move || {
                for (link, frame) in rx {
                    i.host.send(&link, frame);
                }
            })
        {
            threads.push(t);
        }
        let i = inner.clone();
        if let Ok(t) = thread::Builder::new()
            .name("egress-tick".into())
            .spawn(move || {
                let mut st = i.lock();
                while !i.stop.load(Ordering::SeqCst) {
                    let now = i.now();
                    let actions = st.egress.tick(now);
                    dispatch(&i, &mut st, actions);
                    st = i.wait(st);
                }
            })
        {
            threads.push(t);
        }
        Driver {
            inner,
            threads: Mutex::new(threads),
        }
    }

    /// Un enlace de la malla está disponible, con su tamaño de trama. No se usa
    /// si no llega a [`MIN_FRAME`] bytes; los datos se trocean a su medida.
    pub fn link_up(&self, link: &str, max_frame: usize) -> bool {
        if max_frame < MIN_FRAME {
            return false;
        }
        let mut st = self.inner.lock();
        st.egress.set_link_frame(link, max_frame);
        st.links.insert(link.to_string());
        true
    }

    /// El enlace cayó: sus canales se cierran.
    pub fn link_down(&self, link: &str) {
        let mut st = self.inner.lock();
        st.links.remove(link);
        let actions = st.egress.link_down(link);
        dispatch(&self.inner, &mut st, actions);
    }

    /// Una trama llegó por `link`. Devuelve false si no es de la salida por la
    /// malla (es para el nodo).
    pub fn on_frame(&self, link: &str, frame: &[u8]) -> bool {
        if !is_egress_frame(frame) {
            return false;
        }
        let mut st = self.inner.lock();
        let now = self.inner.now();
        let actions = st.egress.on_frame(link, frame, now);
        dispatch(&self.inner, &mut st, actions);
        true
    }

    /// Qué comparte este teléfono como pasarela.
    pub fn set_share(&self, share: Share) {
        let mut st = self.inner.lock();
        let now = self.inner.now();
        let actions = st.egress.set_share(share, now);
        dispatch(&self.inner, &mut st, actions);
    }

    /// Cliente: conexión con `target` a través de una pasarela. Bloquea hasta que
    /// abre o falla; el error es uno de [`code`].
    pub fn open(&self, target: SocketAddr) -> Result<OwnedFd, u8> {
        let (ours, theirs) = UnixStream::pair().map_err(|_| code::LOCAL)?;
        let mut st = self.inner.lock();
        if self.inner.stop.load(Ordering::SeqCst) {
            return Err(code::LOCAL);
        }
        let links: Vec<String> = st.links.iter().cloned().collect();
        let now = self.inner.now();
        let (stream, actions) = st.egress.open(target, &links, now);
        st.pending.insert(stream, None);
        if !register(&self.inner, &mut st, stream, ours) {
            remove_stream(&mut st, stream);
            st.pending.remove(&stream);
            let actions = st.egress.close(stream);
            dispatch(&self.inner, &mut st, actions);
            return Err(code::LOCAL);
        }
        dispatch(&self.inner, &mut st, actions);
        let deadline = Instant::now() + OPEN_LIMIT;
        loop {
            if let Some(Some(result)) = st.pending.get(&stream).copied() {
                st.pending.remove(&stream);
                return if result == code::OK {
                    Ok(theirs.into())
                } else {
                    Err(result)
                };
            }
            if self.inner.stop.load(Ordering::SeqCst) || Instant::now() >= deadline {
                st.pending.remove(&stream);
                let actions = st.egress.close(stream);
                remove_stream(&mut st, stream);
                dispatch(&self.inner, &mut st, actions);
                return Err(code::TIMEOUT);
            }
            st = self.inner.wait(st);
        }
    }

    /// Estado para la interfaz y las pruebas (sin claves ni direcciones).
    pub fn stats_json(&self) -> String {
        let st = self.inner.lock();
        let share = st.egress.share();
        serde_json::json!({
            "sharing": share.enabled,
            "active": st.egress.sharing(self.inner.now()),
            "quota_bytes": share.quota_bytes,
            "expires_at": share.expires_at,
            "used_bytes": st.egress.used(),
            "channels": st.egress.channel_count(),
            "streams": st.streams.len(),
            "links": st.links.len(),
        })
        .to_string()
    }

    /// Cierra todos los flujos y para los hilos. Se puede llamar más de una vez.
    pub fn shutdown(&self) {
        {
            let mut st = self.inner.lock();
            self.inner.stop.store(true, Ordering::SeqCst);
            let streams: Vec<u64> = st.streams.keys().copied().collect();
            for s in streams {
                let actions = st.egress.close(s);
                remove_stream(&mut st, s);
                dispatch(&self.inner, &mut st, actions);
            }
            // El hilo de tramas termina al vaciar la cola.
            st.frames = None;
            self.inner.changed.notify_all();
        }
        let threads: Vec<JoinHandle<()>> = self
            .threads
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .drain(..)
            .collect();
        for t in threads {
            let _ = t.join();
        }
    }
}

impl Drop for Driver {
    fn drop(&mut self) {
        self.shutdown();
    }
}
