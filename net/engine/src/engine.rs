//! Ciclo de vida del motor: arranque, estado compartido, hilos de E/S y
//! parada.
//!
//! Arquitectura:
//!
//! ```text
//!  TUN ──► hilo tun-rx ──► canal ──► tarea del modo (BLOCK / VPN / TOR)
//!  TUN ◄── hilo tun-tx ◄── canal ◄── TunWriter (DNS virtual, pila TCP, WG)
//! ```
//!
//! Los dos hilos de E/S son los únicos que tocan el descriptor TUN. `stop`
//! los detiene y espera a que terminen (`join`) antes de volver.

use std::io;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc as std_mpsc, Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use tokio::sync::{mpsc, watch};
use tokio_util::sync::CancellationToken;
use unbound_policy::packet::{classify, Class, PacketInfo, ParseError};
use unbound_policy::{Controller, Generation, Mode, Proto, Route, State};

use crate::callbacks::Callbacks;
use crate::config::{self, EngineConfig, Parsed, Timeouts, Transport, TunConfig};
use crate::io::PacketIo;
use crate::stats::{Counters, Stats, StatsReport};
use crate::tor::{ArtiFactory, TorBackendFactory};

/// Tiempo máximo que `stop` espera a que el motor suelte el descriptor.
pub const STOP_TIMEOUT: Duration = Duration::from_secs(5);
/// Espera de cada `poll` en los hilos de E/S (cota del retardo de parada).
const IO_POLL: Duration = Duration::from_millis(100);
/// Capacidad de los canales de paquetes.
const QUEUE: usize = 1024;
/// Tamaño del búfer de lectura de la TUN.
const READ_BUF: usize = 65_535;

// ---------------------------------------------------------------------------
// Generaciones a nivel de proceso (NET-08).

/// Registro de la generación más reciente arrancada en un ámbito (el proceso
/// en producción). Una instancia de una generación anterior nunca puede
/// declarar READY aunque siga viva.
#[derive(Debug, Default)]
pub struct GenerationGate {
    latest: AtomicU64,
    seen_any: AtomicBool,
}

impl GenerationGate {
    /// Registro vacío (las pruebas crean el suyo).
    pub fn new() -> GenerationGate {
        GenerationGate::default()
    }

    /// Registro global del proceso (usado por la capa JNI).
    pub fn global() -> Arc<GenerationGate> {
        static GLOBAL: std::sync::OnceLock<Arc<GenerationGate>> = std::sync::OnceLock::new();
        GLOBAL
            .get_or_init(|| Arc::new(GenerationGate::new()))
            .clone()
    }

    /// Registra una generación arrancada. Devuelve `false` si es anterior a
    /// otra ya vista.
    pub fn register(&self, generation: u64) -> bool {
        let first = !self.seen_any.swap(true, Ordering::SeqCst);
        let prev = self.latest.fetch_max(generation, Ordering::SeqCst);
        first || generation >= prev
    }

    /// `true` si `generation` es la vigente.
    pub fn is_current(&self, generation: u64) -> bool {
        self.latest.load(Ordering::SeqCst) == generation
    }
}

// ---------------------------------------------------------------------------
// Estado compartido.

struct CtrlState {
    controller: Controller,
    last_cause: String,
}

/// Estado de una instancia del motor compartido por sus tareas.
pub(crate) struct Shared {
    pub generation: u64,
    pub mode: Mode,
    pub stats: Stats,
    pub callbacks: Arc<dyn Callbacks>,
    gate: Arc<GenerationGate>,
    ctrl: Mutex<CtrlState>,
    /// Serializa las llamadas a `on_state` sin retener `ctrl`: así Java puede
    /// llamar a `stats()` desde `onState` sin interbloqueo.
    notify: Mutex<()>,
    state_tx: watch::Sender<State>,
    /// La configuración pide aislamiento por UID (modo Tor).
    pub isolation_requested: AtomicBool,
    /// Motor Tor de esta instancia, para la pasarela de la malla.
    tor_backend: Mutex<Option<Arc<dyn crate::tor::TorBackend>>>,
    /// Puede hacer de pasarela: Tor sale por la red, no por la malla.
    relay_allowed: AtomicBool,
}

impl Shared {
    fn new(
        generation: u64,
        mode: Mode,
        callbacks: Arc<dyn Callbacks>,
        gate: Arc<GenerationGate>,
    ) -> Shared {
        let (state_tx, _) = watch::channel(State::Blocked);
        Shared {
            generation,
            mode,
            stats: Stats::default(),
            callbacks,
            gate,
            ctrl: Mutex::new(CtrlState {
                controller: Controller::new(Generation(generation), mode),
                last_cause: "starting".to_string(),
            }),
            notify: Mutex::new(()),
            state_tx,
            isolation_requested: AtomicBool::new(false),
            tor_backend: Mutex::new(None),
            relay_allowed: AtomicBool::new(false),
        }
    }

    pub(crate) fn set_tor_backend(&self, b: Arc<dyn crate::tor::TorBackend>, relay_allowed: bool) {
        *self.tor_backend.lock().unwrap_or_else(|e| e.into_inner()) = Some(b);
        self.relay_allowed.store(relay_allowed, Ordering::SeqCst);
    }

    pub(crate) fn tor_backend(&self) -> Option<Arc<dyn crate::tor::TorBackend>> {
        self.tor_backend
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub(crate) fn relay_allowed(&self) -> bool {
        self.relay_allowed.load(Ordering::SeqCst)
    }

    /// Notifica un cambio de estado si la tabla de transiciones lo permite.
    ///
    /// Un READY solo se acepta si esta instancia pertenece a la generación
    /// vigente del proceso; en caso contrario pasa a BLOCKED con la causa
    /// `superseded`. Devuelve `true` si se aplicó el estado pedido.
    pub fn report(&self, to: State, cause: &str) -> bool {
        let mut g = match self.ctrl.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        let (to, cause, accepted) = if to.is_ready() && !self.gate.is_current(self.generation) {
            (State::Blocked, "superseded", false)
        } else {
            (to, cause, true)
        };
        match g.controller.apply(Generation(self.generation), to) {
            Ok(_) => {
                g.last_cause.clear();
                g.last_cause.push_str(cause);
                self.state_tx.send_replace(to);
                // Orden garantizado: el cerrojo de notificación se toma antes de
                // soltar el de control, y `on_state` corre solo con el de notificación.
                let n = match self.notify.lock() {
                    Ok(n) => n,
                    Err(p) => p.into_inner(),
                };
                drop(g);
                self.callbacks.on_state(self.generation, to, cause);
                drop(n);
                accepted
            }
            Err(_) => false,
        }
    }

    /// Estado actual.
    pub fn state(&self) -> State {
        *self.state_tx.borrow()
    }

    /// Suscripción a cambios de estado.
    pub fn subscribe(&self) -> watch::Receiver<State> {
        self.state_tx.subscribe()
    }

    /// Decisión de política con el estado actual.
    pub fn route(&self, proto: Proto) -> Route {
        let s = self.state();
        unbound_policy::route(self.mode, s.active_mode(), s.is_ready(), proto)
    }

    /// Cuenta un paquete descartado según su clase (exactamente un contador).
    pub fn count_drop(&self, info: Result<&PacketInfo, &ParseError>) {
        let s = &self.stats;
        let c = match info {
            Ok(i) => match i.class {
                Class::Icmp => &s.dropped_icmp,
                Class::Udp | Class::Quic | Class::Stun => &s.dropped_udp,
                _ => &s.dropped_by_policy,
            },
            Err(_) => &s.dropped_by_policy,
        };
        Stats::inc(c);
    }

    pub fn last_cause(&self) -> String {
        match self.ctrl.lock() {
            Ok(g) => g.last_cause.clone(),
            Err(p) => p.into_inner().last_cause.clone(),
        }
    }

    pub fn report_json(&self) -> StatsReport {
        let state = self.state();
        let per_app = self.mode == Mode::Tor
            && self.isolation_requested.load(Ordering::Relaxed)
            && !self.stats.attribution_failed.load(Ordering::Relaxed);
        StatsReport {
            mode: self.mode.name(),
            state: state.name(),
            generation: self.generation,
            counters: self.stats.snapshot(),
            per_app_isolation: per_app,
            last_cause: self.last_cause(),
        }
    }
}

// ---------------------------------------------------------------------------
// Escritura hacia la TUN.

/// Cola hacia el hilo `tun-tx`. Nunca bloquea: si está llena se descarta.
#[derive(Clone)]
pub(crate) struct TunWriter {
    tx: std_mpsc::SyncSender<Vec<u8>>,
    shared: Arc<Shared>,
}

impl TunWriter {
    pub fn send(&self, packet: Vec<u8>) {
        if self.tx.try_send(packet).is_err() {
            Stats::inc(&self.shared.stats.dropped_overflow);
        }
    }
}

/// Todo lo que necesita la tarea de un modo.
pub(crate) struct Ctx {
    pub shared: Arc<Shared>,
    pub config: EngineConfig,
    pub inbound: mpsc::Receiver<Vec<u8>>,
    pub writer: TunWriter,
    pub cancel: CancellationToken,
    pub net_changed: watch::Receiver<u64>,
    pub tor_factory: Arc<dyn TorBackendFactory>,
}

impl Ctx {
    pub fn tun(&self) -> &TunConfig {
        &self.config.tun
    }

    pub fn timeouts(&self) -> Timeouts {
        self.config.timeouts
    }
}

/// Lee y descarta todo lo que llega de la TUN (modo BLOCK y estado final
/// tras un fallo).
pub(crate) async fn drop_all(ctx: &mut Ctx) {
    // Se clasifica con las direcciones reales de la TUN para que el DNS
    // descartado cuente como política y no como UDP genérico.
    let vdns = ctx.tun().virtual_dns();
    let shared = ctx.shared.clone();
    let cancel = ctx.cancel.clone();
    loop {
        let pkt = tokio::select! {
            _ = cancel.cancelled() => return,
            p = ctx.inbound.recv() => p,
        };
        let Some(pkt) = pkt else { return };
        let info = classify(&pkt, &vdns);
        shared.count_drop(info.as_ref());
    }
}

// ---------------------------------------------------------------------------
// Arranque y parada.

/// Opciones de arranque (las pruebas sustituyen el ámbito de generaciones y
/// el motor Tor).
#[derive(Clone)]
pub struct StartOptions {
    /// Ámbito de generaciones.
    pub gate: Arc<GenerationGate>,
    /// Fábrica del motor Tor (Arti por defecto).
    pub tor_factory: Arc<dyn TorBackendFactory>,
}

impl Default for StartOptions {
    fn default() -> StartOptions {
        StartOptions {
            gate: GenerationGate::global(),
            tor_factory: Arc::new(ArtiFactory),
        }
    }
}

/// Instancia en marcha del motor.
pub struct EngineHandle {
    shared: Arc<Shared>,
    runtime: Option<tokio::runtime::Runtime>,
    cancel: CancellationToken,
    net_tx: watch::Sender<u64>,
    io_stop: Arc<AtomicBool>,
    io_threads: Vec<JoinHandle<()>>,
}

/// Arranca el motor sobre `io`.
///
/// Una configuración inválida no es un error: el motor arranca en BLOCK,
/// notifica BLOCKED con la causa `invalid-config:<campo>` y descarta todo.
/// Solo devuelve error si no puede crear su runtime o sus hilos.
pub fn start<I: PacketIo>(
    io: I,
    config_json: &str,
    callbacks: Arc<dyn Callbacks>,
    options: StartOptions,
) -> io::Result<EngineHandle> {
    let (config, initial_cause) = match config::parse(config_json) {
        Parsed::Ok(cfg) => (cfg, None),
        Parsed::Invalid { generation, error } => (
            EngineConfig {
                generation: generation.unwrap_or(0),
                mode: Mode::Block,
                mtu: config::MIN_MTU,
                tun: TunConfig::default(),
                timeouts: Timeouts::default(),
                transport: Transport::Block,
            },
            Some(error.cause()),
        ),
    };
    let fresh = options.gate.register(config.generation);
    let initial_cause = match (initial_cause, fresh) {
        (Some(c), _) => Some(c),
        (None, false) => Some("stale-generation".to_string()),
        (None, true) => None,
    };
    // Una generación antigua no puede llegar a READY: se arranca en BLOCK.
    let (config, mode) = if fresh {
        let m = config.mode;
        (config, m)
    } else {
        (
            EngineConfig {
                transport: Transport::Block,
                mode: Mode::Block,
                ..config
            },
            Mode::Block,
        )
    };

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .max_blocking_threads(16)
        .thread_name("unboundnet-rt")
        .enable_all()
        .build()?;

    let shared = Arc::new(Shared::new(
        config.generation,
        mode,
        callbacks,
        options.gate.clone(),
    ));

    let (in_tx, in_rx) = mpsc::channel::<Vec<u8>>(QUEUE);
    let (out_tx, out_rx) = std_mpsc::sync_channel::<Vec<u8>>(QUEUE);
    let io = Arc::new(io);
    let io_stop = Arc::new(AtomicBool::new(false));

    let mut io_threads = Vec::with_capacity(2);
    {
        let io = io.clone();
        let stop = io_stop.clone();
        let shared = shared.clone();
        io_threads.push(
            std::thread::Builder::new()
                .name("unboundnet-tun-rx".into())
                .spawn(move || tun_rx_loop(&*io, &in_tx, &stop, &shared))?,
        );
    }
    {
        let io = io.clone();
        let stop = io_stop.clone();
        let shared = shared.clone();
        let spawned = std::thread::Builder::new()
            .name("unboundnet-tun-tx".into())
            .spawn(move || tun_tx_loop(&*io, &out_rx, &stop, &shared));
        match spawned {
            Ok(h) => io_threads.push(h),
            Err(e) => {
                io_stop.store(true, Ordering::SeqCst);
                for t in io_threads {
                    let _ = t.join();
                }
                return Err(e);
            }
        }
    }
    drop(io);

    let cancel = CancellationToken::new();
    let (net_tx, net_rx) = watch::channel(0u64);
    let ctx = Ctx {
        shared: shared.clone(),
        config,
        inbound: in_rx,
        writer: TunWriter {
            tx: out_tx,
            shared: shared.clone(),
        },
        cancel: cancel.clone(),
        net_changed: net_rx,
        tor_factory: options.tor_factory,
    };
    runtime.spawn(run_mode(ctx, initial_cause));

    Ok(EngineHandle {
        shared,
        runtime: Some(runtime),
        cancel,
        net_tx,
        io_stop,
        io_threads,
    })
}

async fn run_mode(mut ctx: Ctx, initial_cause: Option<String>) {
    if let Some(cause) = initial_cause {
        ctx.shared.report(State::Blocked, &cause);
        drop_all(&mut ctx).await;
        return;
    }
    match ctx.config.transport {
        Transport::Block => {
            ctx.shared.report(State::Blocked, "mode-block");
            drop_all(&mut ctx).await;
        }
        Transport::Vpn(_) => crate::vpn::run(ctx).await,
        Transport::Tor(_) => crate::tor::run(ctx).await,
    }
}

fn tun_rx_loop(io: &dyn PacketIo, tx: &mpsc::Sender<Vec<u8>>, stop: &AtomicBool, shared: &Shared) {
    let mut buf = vec![0u8; READ_BUF];
    let mut errors = 0u32;
    while !stop.load(Ordering::SeqCst) {
        match io.recv_timeout(&mut buf, IO_POLL) {
            Ok(Some(n)) => {
                errors = 0;
                Stats::inc(&shared.stats.packets_in);
                Stats::add(&shared.stats.bytes_in, n as u64);
                let mut pkt = buf[..n].to_vec();
                // Contrapresión hacia la TUN, sin perder la capacidad de parar.
                loop {
                    match tx.try_send(pkt) {
                        Ok(()) => break,
                        Err(mpsc::error::TrySendError::Full(p)) => {
                            if stop.load(Ordering::SeqCst) {
                                return;
                            }
                            pkt = p;
                            std::thread::sleep(Duration::from_millis(1));
                        }
                        Err(mpsc::error::TrySendError::Closed(_)) => return,
                    }
                }
            }
            Ok(None) => {}
            Err(_) => {
                errors += 1;
                if errors == 1 {
                    shared.report(State::Blocked, "tun-error");
                }
                if errors > 50 {
                    return;
                }
                std::thread::sleep(IO_POLL);
            }
        }
    }
}

fn tun_tx_loop(
    io: &dyn PacketIo,
    rx: &std_mpsc::Receiver<Vec<u8>>,
    stop: &AtomicBool,
    shared: &Shared,
) {
    while !stop.load(Ordering::SeqCst) {
        match rx.recv_timeout(IO_POLL) {
            Ok(p) => {
                if io.send(&p).is_ok() {
                    Stats::inc(&shared.stats.packets_out);
                    Stats::add(&shared.stats.bytes_out, p.len() as u64);
                } else {
                    Stats::inc(&shared.stats.dropped_overflow);
                }
            }
            Err(std_mpsc::RecvTimeoutError::Timeout) => {}
            Err(std_mpsc::RecvTimeoutError::Disconnected) => return,
        }
    }
}

impl EngineHandle {
    /// Generación de esta instancia.
    pub fn generation(&self) -> u64 {
        self.shared.generation
    }

    /// Modo efectivo.
    pub fn mode(&self) -> Mode {
        self.shared.mode
    }

    /// Estado actual.
    pub fn state(&self) -> State {
        self.shared.state()
    }

    /// Contadores.
    pub fn counters(&self) -> Counters {
        self.shared.stats.snapshot()
    }

    /// Documento de estadísticas.
    pub fn stats(&self) -> StatsReport {
        self.shared.report_json()
    }

    /// JSON de `NativeEngine.stats`.
    pub fn stats_json(&self) -> String {
        serde_json::to_string(&self.shared.report_json()).unwrap_or_else(|_| "{}".to_string())
    }

    /// Lo necesario para hacer de pasarela de la malla sin retener el motor
    /// (ver [`crate::tor::egress`]). `None` si ya se detuvo.
    pub fn relay_context(&self) -> Option<crate::tor::egress::RelayContext> {
        Some(crate::tor::egress::RelayContext {
            runtime: self.runtime.as_ref()?.handle().clone(),
            shared: self.shared.clone(),
            cancel: self.cancel.clone(),
        })
    }

    /// La red subyacente cambió: se recrean los sockets protegidos.
    pub fn network_changed(&self) {
        self.net_tx.send_modify(|v| *v = v.wrapping_add(1));
    }

    /// Detiene el motor. Al volver, ningún hilo del motor usa el descriptor.
    pub fn stop(mut self) {
        self.shutdown();
    }

    fn shutdown(&mut self) {
        let deadline = Instant::now() + STOP_TIMEOUT;
        self.cancel.cancel();
        self.io_stop.store(true, Ordering::SeqCst);
        for t in self.io_threads.drain(..) {
            // Los hilos de E/S vuelven en ≤ IO_POLL; se espera con plazo.
            while !t.is_finished() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(5));
            }
            if t.is_finished() {
                let _ = t.join();
            }
        }
        if let Some(rt) = self.runtime.take() {
            let left = deadline.saturating_duration_since(Instant::now());
            rt.shutdown_timeout(left.max(Duration::from_millis(100)));
        }
    }
}

impl Drop for EngineHandle {
    fn drop(&mut self) {
        if self.runtime.is_some() || !self.io_threads.is_empty() {
            self.shutdown();
        }
    }
}
