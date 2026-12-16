//! Modo Tor: Arti en proceso detrás de una pila TCP/IP de usuario.
//!
//! - DNS virtual (`tun.dns_v4`/`dns_v6`, UDP y TCP 53): A → IP ficticia de
//!   198.18.0.0/15; AAAA y demás → NOERROR sin respuestas. Nada se resuelve
//!   localmente.
//! - TCP: `ipstack` reconstruye cada flujo; el motor conecta por Tor al
//!   nombre asociado a la IP ficticia (resolución en el nodo de salida) o a
//!   la IP literal, y copia en ambos sentidos.
//! - UDP genérico, QUIC, STUN e ICMP se descartan y se cuentan (§5.3).
//! - Aislamiento: con `isolate_by_uid`, un `IsolationToken` por UID; si el
//!   UID no se puede atribuir (-1) se usa un token compartido «sin atribuir»
//!   y las estadísticas dejan de declarar aislamiento por aplicación.
//!
//! El acceso a Tor está detrás de [`TorBackend`] para poder probar todo el
//! camino de paquetes en el anfitrión sin red.

pub mod arti;
pub mod clock;
pub mod egress;
pub(crate) mod guards;
pub mod pt;
pub mod runtime;

use std::io;
use std::net::{IpAddr, SocketAddr};
use std::pin::Pin;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::Duration;

use async_trait::async_trait;
use ipstack::{IpStack, IpStackConfig, IpStackStream, IpStackTcpStream};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf};
use tokio::sync::{mpsc, watch};
use tokio_util::sync::CancellationToken;
use unbound_policy::packet::{classify, Class, VirtualDns};
use unbound_policy::{Route, State};

pub use arti::ArtiFactory;

use crate::callbacks::Callbacks;
use crate::config::{TorConfig, Transport};
use crate::dns::{answer_virtual, FakeIpPool};
use crate::engine::{drop_all, Ctx, Shared, TunWriter};
use crate::stats::{FlowGuard, Stats};
use crate::wire;

/// Máximo de flujos TCP simultáneos.
const MAX_FLOWS: i64 = 2048;
/// Máximo con el perfil de poca memoria (teléfonos de 2–3 GB).
const MAX_FLOWS_LOW_MEMORY: i64 = 256;
/// Plazo para abrir un flujo por Tor.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(45);
/// Tiempo total de reintentos de la sonda con puentes (mismo cliente Tor).
/// Con puentes nuevos, Arti tarda en tener descriptores de puente utilizables
/// (medido: hasta unos 3 minutos con dos de cuatro puentes caídos).
const BRIDGE_VERIFY_BUDGET: Duration = Duration::from_secs(300);
/// Pausa entre intentos de la sonda con puentes.
const VERIFY_RETRY_PAUSE: Duration = Duration::from_secs(2);

/// Destino de un flujo.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum TorTarget {
    /// Nombre (resuelto por el nodo de salida) y puerto.
    Host(String, u16),
    /// Dirección IP literal elegida por la aplicación.
    Ip(SocketAddr),
}

/// Grupo de aislamiento de circuitos.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IsolationKey {
    /// Sin aislamiento por aplicación (configuración).
    Shared,
    /// Un UID atribuido de forma fiable.
    Uid(i32),
    /// Flujos que no se pudieron atribuir.
    Unattributed,
}

/// Flujo bidireccional (tokio).
pub trait TorStream: AsyncRead + AsyncWrite + Send + Unpin {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin> TorStream for T {}

/// Flujo en caja.
pub type BoxedStream = Box<dyn TorStream>;

/// Progreso del arranque, en porcentaje.
pub type Progress = Box<dyn Fn(u8) + Send + Sync>;

/// Acceso a la red Tor.
#[async_trait]
pub trait TorBackend: Send + Sync + 'static {
    /// Arranca (o comprueba que ya arrancó) e informa del progreso.
    async fn bootstrap(&self, progress: Progress) -> Result<(), &'static str>;
    /// Abre y cierra un flujo de prueba hacia `host:port`.
    async fn verify(&self, host: &str, port: u16) -> Result<(), &'static str>;
    /// Si el arranque no avanza por algo que la persona puede arreglar, su
    /// causa: `tor-clock` cuando Arti ve los certificados de los relés fuera
    /// de fecha (`BlockageKind::ClockSkewed`, reloj adelantado). Se consulta
    /// al fallar, después de [`clock::cause`] (reloj atrasado).
    fn blockage(&self) -> Option<&'static str> {
        None
    }
    /// Abre un flujo de aplicación.
    async fn connect(&self, target: TorTarget, isolation: IsolationKey) -> io::Result<BoxedStream>;
    /// La red subyacente cambió.
    fn network_changed(&self) {}
    /// ¿Es `addr` el ORPort de un relé del consenso vigente? (pasarela de la
    /// salida por la malla, [`egress`]). Sin consenso, no.
    fn is_relay(&self, _addr: SocketAddr) -> bool {
        false
    }
}

/// Protege sockets del motor y cuenta los fallos.
#[derive(Clone)]
pub struct Protector {
    callbacks: Arc<dyn Callbacks>,
    shared: Option<Arc<Shared>>,
}

impl Protector {
    /// Protector sobre unas llamadas arbitrarias (pruebas).
    pub fn new(callbacks: Arc<dyn Callbacks>) -> Protector {
        Protector {
            callbacks,
            shared: None,
        }
    }

    pub(crate) fn for_engine(shared: &Arc<Shared>) -> Protector {
        Protector {
            callbacks: shared.callbacks.clone(),
            shared: Some(shared.clone()),
        }
    }

    /// `VpnService.protect(fd)`.
    pub fn protect(&self, fd: std::os::fd::RawFd) -> bool {
        let ok = self.callbacks.protect(fd);
        if !ok {
            if let Some(s) = &self.shared {
                Stats::inc(&s.stats.protect_failures);
            }
        }
        ok
    }

    /// Socket local unido con una pasarela de la malla que llega a `target`
    /// (ver [`Callbacks::egress_dial`]). Pasa a ser de quien lo pide.
    pub fn egress_dial(&self, target: std::net::SocketAddr) -> Option<std::os::fd::OwnedFd> {
        let fd = self.callbacks.egress_dial(target)?;
        if fd < 0 {
            return None;
        }
        // SAFETY: el contrato de egress_dial entrega la propiedad del descriptor.
        #[allow(unsafe_code)]
        Some(unsafe { <std::os::fd::OwnedFd as std::os::fd::FromRawFd>::from_raw_fd(fd) })
    }

    /// Direcciones del servidor de un puente (ver [`Callbacks::resolve`]).
    pub fn resolve(&self, host: &str) -> Vec<std::net::IpAddr> {
        self.callbacks.resolve(host)
    }
}

/// Crea el motor Tor de una instancia.
pub trait TorBackendFactory: Send + Sync + 'static {
    /// Se llama dentro del runtime del motor.
    fn create(
        &self,
        config: &TorConfig,
        protector: Protector,
    ) -> Result<Arc<dyn TorBackend>, &'static str>;
}

enum Outcome {
    Ready,
    NetworkChanged,
    Failed(&'static str),
}

/// Punto de entrada del modo Tor.
pub(crate) async fn run(mut ctx: Ctx) {
    let Transport::Tor(tcfg) = ctx.config.transport.clone() else {
        return;
    };
    let shared = ctx.shared.clone();
    shared
        .isolation_requested
        .store(tcfg.isolate_by_uid, Ordering::Relaxed);

    // Transportes conectables: en proceso (pt.rs), con sus sockets protegidos.
    // Sin la biblioteca o con un transporte que no ejecuta, se queda
    // bloqueado: nunca se conecta a Tor directo en su lugar.
    let mut tcfg = tcfg;
    let mut _pt_running = None;
    if tcfg.bridges.iter().any(|b| b.transport.is_some()) {
        match pt::launch(&tcfg, Protector::for_engine(&shared)) {
            Ok((running, with_pt)) => {
                tcfg = with_pt;
                _pt_running = Some(running);
            }
            Err(cause) => {
                shared.report(State::Blocked, cause);
                drop_all(&mut ctx).await;
                return;
            }
        }
    }

    let backend = match ctx
        .tor_factory
        .create(&tcfg, Protector::for_engine(&shared))
    {
        Ok(b) => b,
        Err(cause) => {
            shared.report(State::Blocked, cause);
            drop_all(&mut ctx).await;
            return;
        }
    };

    // Pasarela de la malla: solo con salida por la red (un salto).
    shared.set_tor_backend(
        backend.clone(),
        tcfg.egress == crate::config::Egress::Network,
    );

    let vdns = ctx.tun().virtual_dns();
    let pool = Arc::new(Mutex::new(FakeIpPool::new(FakeIpPool::DEFAULT_CAPACITY)));

    // Pila TCP/IP de usuario alimentada solo con los paquetes autorizados.
    let (stack_tx, stack_rx) = mpsc::channel::<Vec<u8>>(1024);
    let mut stack_cfg = IpStackConfig::default();
    if stack_cfg.mtu(ctx.config.mtu).is_err() {
        stack_cfg.mtu_unchecked(ctx.config.mtu);
    }
    let stack = IpStack::new(
        stack_cfg,
        StackDevice {
            rx: stack_rx,
            writer: ctx.writer.clone(),
        },
    );

    let flows = FlowCtx {
        shared: shared.clone(),
        backend: backend.clone(),
        pool: pool.clone(),
        isolate_by_uid: tcfg.isolate_by_uid,
        max_flows: if tcfg.low_memory {
            MAX_FLOWS_LOW_MEMORY
        } else {
            MAX_FLOWS
        },
        vdns,
        cancel: ctx.cancel.clone(),
    };
    let accept = tokio::spawn(accept_loop(stack, flows));
    let inbound = std::mem::replace(&mut ctx.inbound, mpsc::channel(1).1);
    let reader = tokio::spawn(tun_reader(
        inbound,
        shared.clone(),
        pool,
        stack_tx,
        ctx.writer.clone(),
        vdns,
    ));

    let mut net_rx = ctx.net_changed.clone();
    loop {
        let outcome = tokio::select! {
            _ = ctx.cancel.cancelled() => break,
            _ = net_rx.changed() => Outcome::NetworkChanged,
            o = establish(&ctx, &backend, &tcfg) => o,
        };
        match outcome {
            Outcome::Ready => {
                tokio::select! {
                    _ = ctx.cancel.cancelled() => break,
                    _ = net_rx.changed() => {
                        shared.report(State::Blocked, "network-changed");
                        backend.network_changed();
                    }
                }
            }
            Outcome::NetworkChanged => {
                shared.report(State::Blocked, "network-changed");
                backend.network_changed();
            }
            Outcome::Failed(cause) => {
                shared.report(State::Blocked, cause);
                tokio::select! {
                    _ = ctx.cancel.cancelled() => break,
                    _ = net_rx.changed() => backend.network_changed(),
                }
            }
        }
    }
    accept.abort();
    reader.abort();
}

async fn establish(ctx: &Ctx, backend: &Arc<dyn TorBackend>, tcfg: &TorConfig) -> Outcome {
    let shared = ctx.shared.clone();
    let timeouts = ctx.timeouts();
    shared.report(State::Connecting, "bootstrap 0%");
    let last = Arc::new(std::sync::atomic::AtomicU8::new(0));
    let progress: Progress = {
        let shared = shared.clone();
        Box::new(move |pct: u8| {
            let pct = pct.min(100);
            if last.swap(pct, Ordering::Relaxed) != pct {
                shared.report(State::Connecting, &format!("bootstrap {pct}%"));
            }
        })
    };
    // Si no arranca, la causa que la persona puede arreglar va primero: un
    // reloj por debajo del suelo (seguro) o el atasco que declare el backend.
    let fixable = || clock::cause().or_else(|| backend.blockage());
    // Con el reloj por debajo del suelo, Tor solo podría arrancar con un
    // consenso guardado aún válido para esa hora, y eso es cuestión de
    // segundos: no se hace esperar a la persona el plazo entero.
    let budget = if clock::cause().is_some() {
        timeouts.bootstrap.min(clock::BOOTSTRAP_BUDGET)
    } else {
        timeouts.bootstrap
    };
    match tokio::time::timeout(budget, backend.bootstrap(progress)).await {
        Err(_) => return Outcome::Failed(fixable().unwrap_or("bootstrap-timeout")),
        Ok(Err(c)) => return Outcome::Failed(fixable().unwrap_or(c)),
        Ok(Ok(())) => {}
    }
    shared.report(State::Verifying, "tor-probe");
    // Con puentes, el arranque puede marcar 100 % con el directorio en caché
    // mientras Arti aún descarga los descriptores de los puentes a través del
    // transporte. Se reintenta la sonda con el mismo cliente hasta
    // BRIDGE_VERIFY_BUDGET: descartarlo en cada fallo hacía empezar de cero y,
    // en redes lentas, no llegar nunca a READY. Sin puentes, un fallo basta.
    let budget = if tcfg.bridges.is_empty() {
        Duration::ZERO
    } else {
        BRIDGE_VERIFY_BUDGET
    };
    let started = tokio::time::Instant::now();
    loop {
        let cause = match tokio::time::timeout(
            timeouts.verify,
            backend.verify(&tcfg.verify_host, tcfg.verify_port),
        )
        .await
        {
            Ok(Ok(())) => break,
            Ok(Err(c)) => c,
            Err(_) => "verify-timeout",
        };
        if started.elapsed() + VERIFY_RETRY_PAUSE >= budget {
            return Outcome::Failed(cause);
        }
        tokio::time::sleep(VERIFY_RETRY_PAUSE).await;
    }
    if shared.report(State::ReadyTor, "verified") {
        Outcome::Ready
    } else {
        Outcome::Failed("superseded")
    }
}

/// Clasifica cada paquete de la TUN y aplica la política.
async fn tun_reader(
    mut inbound: mpsc::Receiver<Vec<u8>>,
    shared: Arc<Shared>,
    pool: Arc<Mutex<FakeIpPool>>,
    stack: mpsc::Sender<Vec<u8>>,
    writer: TunWriter,
    vdns: VirtualDns,
) {
    while let Some(pkt) = inbound.recv().await {
        let info = classify(&pkt, &vdns);
        let Ok(info) = info else {
            shared.count_drop(info.as_ref());
            continue;
        };
        let Some(proto) = info.proto() else {
            shared.count_drop(Ok(&info));
            continue;
        };
        if shared.route(proto) != Route::Tor {
            shared.count_drop(Ok(&info));
            continue;
        }
        match info.class {
            Class::Dns if info.is_udp() => {
                Stats::inc(&shared.stats.dns_queries);
                let Some(udp) = wire::parse_udp(&pkt) else {
                    Stats::inc(&shared.stats.dropped_by_policy);
                    continue;
                };
                let reply = {
                    let mut p = match pool.lock() {
                        Ok(p) => p,
                        Err(e) => e.into_inner(),
                    };
                    answer_virtual(udp.payload, &mut p)
                };
                match reply.and_then(|r| wire::build_udp(udp.dst, udp.src, &r)) {
                    Some(out) => writer.send(out),
                    None => Stats::inc(&shared.stats.dropped_by_policy),
                }
            }
            Class::Dns | Class::Tcp if info.is_tcp() => {
                if stack.try_send(pkt).is_err() {
                    Stats::inc(&shared.stats.dropped_overflow);
                }
            }
            _ => shared.count_drop(Ok(&info)),
        }
    }
}

/// Dispositivo virtual entre el lector y `ipstack`.
struct StackDevice {
    rx: mpsc::Receiver<Vec<u8>>,
    writer: TunWriter,
}

impl AsyncRead for StackDevice {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        match self.rx.poll_recv(cx) {
            Poll::Ready(Some(p)) => {
                let n = p.len().min(buf.remaining());
                buf.put_slice(&p[..n]);
                Poll::Ready(Ok(()))
            }
            Poll::Ready(None) => Poll::Ready(Ok(())),
            Poll::Pending => Poll::Pending,
        }
    }
}

impl AsyncWrite for StackDevice {
    fn poll_write(
        self: Pin<&mut Self>,
        _cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        // Hacia las aplicaciones: no es una fuga; si la cola está llena se
        // descarta y TCP retransmite.
        self.writer.send(buf.to_vec());
        Poll::Ready(Ok(buf.len()))
    }

    fn poll_flush(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }

    fn poll_shutdown(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }
}

#[derive(Clone)]
struct FlowCtx {
    shared: Arc<Shared>,
    backend: Arc<dyn TorBackend>,
    pool: Arc<Mutex<FakeIpPool>>,
    isolate_by_uid: bool,
    max_flows: i64,
    vdns: VirtualDns,
    cancel: CancellationToken,
}

async fn accept_loop(mut stack: IpStack, ctx: FlowCtx) {
    loop {
        match stack.accept().await {
            Ok(IpStackStream::Tcp(tcp)) => {
                if ctx.shared.stats.flows_active.load(Ordering::Relaxed) >= ctx.max_flows {
                    Stats::inc(&ctx.shared.stats.dropped_overflow);
                    continue; // se descarta: ipstack envía RST
                }
                tokio::spawn(flow(tcp, ctx.clone()));
            }
            Ok(_) => {}
            Err(_) => return,
        }
    }
}

async fn wait_not_ready(rx: &mut watch::Receiver<State>) {
    loop {
        if !rx.borrow_and_update().is_ready() {
            return;
        }
        if rx.changed().await.is_err() {
            return;
        }
    }
}

async fn flow(mut tcp: IpStackTcpStream, ctx: FlowCtx) {
    let shared = ctx.shared.clone();
    let _guard = FlowGuard::new(&shared.stats.flows_active);
    let local = tcp.local_addr();
    let peer = tcp.peer_addr();
    let mut state = shared.subscribe();

    // DNS por TCP al resolvedor virtual.
    if ctx.vdns.contains(peer.ip()) {
        if peer.port() == 53 {
            tokio::select! {
                _ = serve_dns_tcp(&mut tcp, &ctx) => {}
                _ = wait_not_ready(&mut state) => {}
                _ = ctx.cancel.cancelled() => {}
            }
        }
        return;
    }

    let target = match peer.ip() {
        IpAddr::V4(ip) if FakeIpPool::in_range(ip) => {
            let name = match ctx.pool.lock() {
                Ok(p) => p.lookup(ip).map(str::to_owned),
                Err(e) => e.into_inner().lookup(ip).map(str::to_owned),
            };
            match name {
                Some(n) => TorTarget::Host(n, peer.port()),
                // IP ficticia caducada: no hay a dónde ir.
                None => return,
            }
        }
        ip => TorTarget::Ip(SocketAddr::new(ip, peer.port())),
    };

    let isolation = if ctx.isolate_by_uid {
        let cb = shared.callbacks.clone();
        let uid = tokio::task::spawn_blocking(move || cb.owner_uid(6, local, peer))
            .await
            .unwrap_or(-1);
        if uid < 0 {
            shared
                .stats
                .attribution_failed
                .store(true, Ordering::Relaxed);
            IsolationKey::Unattributed
        } else {
            IsolationKey::Uid(uid)
        }
    } else {
        IsolationKey::Shared
    };

    if !state.borrow().is_ready() {
        return;
    }
    let remote = tokio::select! {
        r = tokio::time::timeout(CONNECT_TIMEOUT, ctx.backend.connect(target, isolation)) => r,
        _ = wait_not_ready(&mut state) => return,
        _ = ctx.cancel.cancelled() => return,
    };
    let Ok(Ok(mut remote)) = remote else {
        return;
    };
    tokio::select! {
        _ = tokio::io::copy_bidirectional(&mut tcp, &mut remote) => {}
        _ = wait_not_ready(&mut state) => {}
        _ = ctx.cancel.cancelled() => {}
    }
}

async fn serve_dns_tcp(tcp: &mut IpStackTcpStream, ctx: &FlowCtx) {
    loop {
        let mut len = [0u8; 2];
        if tcp.read_exact(&mut len).await.is_err() {
            return;
        }
        let len = usize::from(u16::from_be_bytes(len));
        if len == 0 || len > 4096 {
            return;
        }
        let mut msg = vec![0u8; len];
        if tcp.read_exact(&mut msg).await.is_err() {
            return;
        }
        Stats::inc(&ctx.shared.stats.dns_queries);
        let reply = {
            let mut p = match ctx.pool.lock() {
                Ok(p) => p,
                Err(e) => e.into_inner(),
            };
            answer_virtual(&msg, &mut p)
        };
        let Some(reply) = reply else { return };
        let mut out = Vec::with_capacity(reply.len() + 2);
        out.extend_from_slice(&(reply.len() as u16).to_be_bytes());
        out.extend_from_slice(&reply);
        if tcp.write_all(&out).await.is_err() {
            return;
        }
    }
}
