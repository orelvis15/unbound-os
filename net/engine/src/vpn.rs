//! Modo VPN: WireGuard con gotatun (fork mantenido de boringtun).
//!
//! Secuencia por intento:
//!
//! 1. CONNECTING: socket UDP propio → `protect(fd)` → `connect` → handshake.
//!    Si `protect` falla, se cierra el socket sin enviar nada.
//! 2. VERIFYING: consulta DNS real por el túnel (paquete IP/UDP construido
//!    aquí, con la dirección WireGuard como origen) al primer DNS
//!    configurado; se espera una respuesta válida.
//! 3. READY_VPN: TUN ⇄ WireGuard en ambos sentidos.
//! 4. Vigilancia en READY_VPN, como la comprobación de conectividad que
//!    Mullvad pone sobre gotatun (`talpid-wireguard`): si se envía y no
//!    llega nada del servidor en `silence` (5 s), o si hay tráfico saliente
//!    y la última prueba de vida tiene más de `liveness` (30 s), se repite
//!    la sonda DNS cada 3 s; sin respuesta en `liveness_probe` (15 s), el
//!    intento falla con `wg-no-reply`. La segunda regla cubre el bloqueo en
//!    un solo sentido: lo que el servidor sigue enviando (retransmisiones)
//!    reinicia los temporizadores de WireGuard y la sesión solo caducaba a
//!    los ~5 min, con el túnel en READY sin que saliera nada (NET-05).
//!
//! Antes de READY ningún paquete de aplicación entra en el túnel
//! (`unbound_policy::route`). Un fallo deja el motor en BLOCKED (Java
//! decide los reintentos); `networkChanged` crea y protege un socket nuevo y
//! repite la secuencia.
//!
//! Traducción de direcciones (sin estado): la TUN usa sus propias
//! direcciones (`tun.ipv4`, `tun.dns_v4`…) y WireGuard las del proveedor
//! (`wireguard.addresses`, `wireguard.dns`). El motor reescribe origen y
//! destino en ambos sentidos.

use std::net::{IpAddr, SocketAddr};
use std::os::fd::AsRawFd;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bytes::BytesMut;
use gotatun::noise::errors::WireGuardError;
use gotatun::noise::index_table::IndexTable;
use gotatun::noise::rate_limiter::RateLimiter;
use gotatun::noise::{PresharedKey, Tunn, TunnResult};
use gotatun::packet::{Packet, WgKind};
use gotatun::x25519::{PublicKey, StaticSecret};
use socket2::{Domain, Protocol, Socket, Type};
use tokio::net::UdpSocket;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use unbound_policy::packet::{classify, Class, IpVersion, PacketInfo, VirtualDns};
use unbound_policy::{Proto, Route, State};

use crate::cidr::any_contains;
use crate::config::{Transport, TunConfig, WgConfig};
use crate::dns;
use crate::engine::{Ctx, Shared, TunWriter};
use crate::stats::Stats;
use crate::wire;

/// Intervalo de los temporizadores de WireGuard.
const TIMER_TICK: Duration = Duration::from_millis(250);
/// Reenvío de la sonda DNS mientras se verifica.
const PROBE_RETRY: Duration = Duration::from_secs(2);
/// Cadencia de la vigilancia en READY_VPN.
const LIVENESS_TICK: Duration = Duration::from_secs(1);
/// Reenvío de la sonda de vida (`SECONDS_PER_PING` de Mullvad).
const LIVENESS_RESEND: Duration = Duration::from_secs(3);

/// Eventos del receptor UDP y los temporizadores hacia el supervisor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WgEvent {
    HandshakeDone,
    ProbeAnswered(u16),
    Expired,
}

enum Outcome {
    NetworkChanged,
    Failed(&'static str),
    Cancelled,
}

/// Señales de vida del túnel, en milisegundos desde `base` más uno
/// (0 = nunca).
struct Liveness {
    base: Instant,
    /// Último paquete de las apps enviado al servidor.
    last_tx: AtomicU64,
    /// Primer envío sin nada recibido del servidor desde entonces.
    unanswered_since: AtomicU64,
}

impl Liveness {
    fn new() -> Liveness {
        Liveness {
            base: Instant::now(),
            last_tx: AtomicU64::new(0),
            unanswered_since: AtomicU64::new(0),
        }
    }

    fn now_ms(&self) -> u64 {
        u64::try_from(self.base.elapsed().as_millis()).unwrap_or(u64::MAX - 1) + 1
    }

    fn sent(&self) {
        let t = self.now_ms();
        self.last_tx.store(t, Ordering::Relaxed);
        let _ = self
            .unanswered_since
            .compare_exchange(0, t, Ordering::Relaxed, Ordering::Relaxed);
    }

    /// Cualquier paquete autenticado del servidor.
    fn received(&self) {
        self.unanswered_since.store(0, Ordering::Relaxed);
    }

    fn reset(&self) {
        self.last_tx.store(0, Ordering::Relaxed);
        self.unanswered_since.store(0, Ordering::Relaxed);
    }

    fn since(&self, t: u64) -> Option<Duration> {
        (t != 0).then(|| Duration::from_millis(self.now_ms().saturating_sub(t)))
    }

    /// Tiempo enviando sin recibir nada.
    fn unanswered_for(&self) -> Option<Duration> {
        self.since(self.unanswered_since.load(Ordering::Relaxed))
    }

    /// Tiempo desde el último envío de las apps.
    fn since_tx(&self) -> Option<Duration> {
        self.since(self.last_tx.load(Ordering::Relaxed))
    }
}

/// Sonda de vida en curso.
#[derive(Clone, Copy)]
struct LiveProbe {
    started: Instant,
    sent: Instant,
}

/// Aborta una tarea al salir de ámbito.
struct AbortOnDrop(JoinHandle<()>);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Sonda DNS en curso.
#[derive(Debug, Clone)]
struct Probe {
    id: u16,
    src: SocketAddr,
    server: SocketAddr,
    name: String,
}

impl Probe {
    fn matches(&self, packet: &[u8]) -> bool {
        let Some(v) = wire::parse_udp(packet) else {
            return false;
        };
        v.src == self.server
            && v.dst == self.src
            && dns::is_valid_answer(v.payload, self.id, &self.name, dns::TYPE_A)
    }
}

/// Mapa de direcciones TUN ⇄ WireGuard.
#[derive(Debug, Clone)]
struct Nat {
    tun: TunConfig,
    wg_v4: Option<std::net::Ipv4Addr>,
    wg_v6: Option<std::net::Ipv6Addr>,
    dns_v4: Option<IpAddr>,
    dns_v6: Option<IpAddr>,
}

impl Nat {
    fn new(tun: &TunConfig, wg: &WgConfig) -> Nat {
        Nat {
            tun: *tun,
            wg_v4: wg.ipv4(),
            wg_v6: wg.ipv6(),
            dns_v4: wg.dns_for(true),
            dns_v6: wg.dns_for(false),
        }
    }

    /// Dirección WireGuard para el origen `src` de un paquete de la TUN.
    fn outbound_src(&self, src: IpAddr) -> Option<IpAddr> {
        match src {
            IpAddr::V4(a) => {
                let wg = self.wg_v4?;
                (a == self.tun.ipv4 || a == wg).then_some(IpAddr::V4(wg))
            }
            IpAddr::V6(a) => {
                let wg = self.wg_v6?;
                (Some(a) == self.tun.ipv6 || a == wg).then_some(IpAddr::V6(wg))
            }
        }
    }

    /// Servidor DNS del túnel para una consulta al resolvedor virtual.
    fn dns_target(&self, v: IpVersion) -> Option<IpAddr> {
        match v {
            IpVersion::V4 => self.dns_v4,
            IpVersion::V6 => self.dns_v6,
        }
    }

    /// Dirección TUN para un paquete que llega por WireGuard con destino
    /// `dst`, o `None` si no va dirigido a esta interfaz.
    fn inbound_dst(&self, dst: IpAddr) -> Option<IpAddr> {
        match dst {
            IpAddr::V4(a) if Some(a) == self.wg_v4 => Some(IpAddr::V4(self.tun.ipv4)),
            IpAddr::V6(a) if Some(a) == self.wg_v6 => self.tun.ipv6.map(IpAddr::V6),
            _ => None,
        }
    }

    /// Origen visible para la aplicación (el DNS del túnel se presenta como
    /// el resolvedor virtual).
    fn inbound_src(&self, info: &PacketInfo) -> Option<IpAddr> {
        if info.src_port != Some(53) {
            return None;
        }
        match info.src {
            a @ IpAddr::V4(_) if Some(a) == self.dns_v4 => Some(IpAddr::V4(self.tun.dns_v4)),
            a @ IpAddr::V6(_) if Some(a) == self.dns_v6 => self.tun.dns_v6.map(IpAddr::V6),
            _ => None,
        }
    }
}

/// Túnel WireGuard (un par).
struct WgDevice {
    tunn: Mutex<Tunn>,
    mtu: u16,
}

fn to_bytes(kind: WgKind) -> Vec<u8> {
    let p: Packet = kind.into();
    p.as_ref().to_vec()
}

impl WgDevice {
    fn new(wg: &WgConfig, mtu: u16) -> WgDevice {
        let secret = StaticSecret::from(*wg.private_key);
        let ours = PublicKey::from(&secret);
        let peer = PublicKey::from(wg.peer.public_key);
        let psk = wg
            .peer
            .preshared_key
            .as_ref()
            .map(|k| PresharedKey::new(**k));
        let limiter = Arc::new(RateLimiter::new(&ours, 100));
        let tunn = Tunn::new(
            secret,
            peer,
            psk,
            wg.peer.persistent_keepalive,
            IndexTable::from_os_rng(),
            limiter,
        );
        WgDevice {
            tunn: Mutex::new(tunn),
            mtu,
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Tunn> {
        match self.tunn.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        }
    }

    fn reset(&self) {
        self.lock().reset();
    }

    fn handshake_init(&self) -> Option<Vec<u8>> {
        self.lock()
            .format_handshake_initiation(false)
            .map(|p| to_bytes(WgKind::from(p)))
    }

    fn encapsulate(&self, packet: &[u8]) -> Option<Vec<u8>> {
        let mtu = self.mtu;
        let p = Packet::from_bytes(BytesMut::from(packet));
        self.lock().handle_outgoing_packet(p, || mtu).map(to_bytes)
    }

    fn update_timers(&self) -> Result<Option<Vec<u8>>, WireGuardError> {
        self.lock().update_timers().map(|o| o.map(to_bytes))
    }
}

/// Crea el socket UDP del motor y lo protege antes de cualquier envío.
async fn make_socket(
    endpoint: SocketAddr,
    shared: &Arc<Shared>,
) -> Result<Arc<UdpSocket>, &'static str> {
    let sock = Socket::new(
        Domain::for_address(endpoint),
        Type::DGRAM,
        Some(Protocol::UDP),
    )
    .map_err(|_| "socket-error")?;
    sock.set_nonblocking(true).map_err(|_| "socket-error")?;
    let fd = sock.as_raw_fd();
    let cb = shared.callbacks.clone();
    let (sock, ok) = tokio::task::spawn_blocking(move || {
        let ok = cb.protect(fd);
        (sock, ok)
    })
    .await
    .map_err(|_| "protect-failed")?;
    if !ok {
        Stats::inc(&shared.stats.protect_failures);
        drop(sock); // se cierra sin haber enviado nada
        return Err("protect-failed");
    }
    // `connect` en UDP no envía paquetes: fija el destino y el origen.
    sock.connect(&endpoint.into()).map_err(|_| "socket-error")?;
    let std_sock: std::net::UdpSocket = sock.into();
    let tokio_sock = UdpSocket::from_std(std_sock).map_err(|_| "socket-error")?;
    Ok(Arc::new(tokio_sock))
}

type SocketSlot = Arc<Mutex<Option<Arc<UdpSocket>>>>;

fn current_socket(slot: &SocketSlot) -> Option<Arc<UdpSocket>> {
    match slot.lock() {
        Ok(g) => g.clone(),
        Err(p) => p.into_inner().clone(),
    }
}

fn set_socket(slot: &SocketSlot, s: Option<Arc<UdpSocket>>) {
    match slot.lock() {
        Ok(mut g) => *g = s,
        Err(p) => *p.into_inner() = s,
    }
}

/// Punto de entrada del modo VPN.
pub(crate) async fn run(mut ctx: Ctx) {
    let Transport::Vpn(wg) = ctx.config.transport.clone() else {
        return;
    };
    let shared = ctx.shared.clone();
    let wg = Arc::new(wg);
    let nat = Arc::new(Nat::new(&ctx.config.tun, &wg));
    let dev = Arc::new(WgDevice::new(&wg, ctx.config.mtu));
    let slot: SocketSlot = Arc::new(Mutex::new(None));
    let probe: Arc<Mutex<Option<Probe>>> = Arc::new(Mutex::new(None));
    let (ev_tx, mut ev_rx) = mpsc::unbounded_channel::<WgEvent>();
    let live = Arc::new(Liveness::new());

    // TUN → WireGuard (con la política aplicada a cada paquete).
    let inbound = std::mem::replace(&mut ctx.inbound, mpsc::channel(1).1);
    let _tun_task = AbortOnDrop(tokio::spawn(tun_to_wg(
        inbound,
        shared.clone(),
        dev.clone(),
        slot.clone(),
        nat.clone(),
        wg.clone(),
        ctx.tun().virtual_dns(),
        live.clone(),
    )));

    let mut net_rx = ctx.net_changed.clone();
    let mut first = true;
    loop {
        if !first {
            shared.report(State::Blocked, "network-changed");
        }
        first = false;
        let outcome = tokio::select! {
            _ = ctx.cancel.cancelled() => Outcome::Cancelled,
            _ = net_rx.changed() => Outcome::NetworkChanged,
            o = attempt(&ctx, &dev, &slot, &probe, &nat, &wg, &live, &ev_tx, &mut ev_rx) => o,
        };
        // Cierra el socket del intento anterior (las tareas ya se abortaron).
        set_socket(&slot, None);
        match outcome {
            Outcome::Cancelled => return,
            Outcome::NetworkChanged => continue,
            Outcome::Failed(cause) => {
                shared.report(State::Blocked, cause);
                tokio::select! {
                    _ = ctx.cancel.cancelled() => return,
                    _ = net_rx.changed() => continue,
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn attempt(
    ctx: &Ctx,
    dev: &Arc<WgDevice>,
    slot: &SocketSlot,
    probe: &Arc<Mutex<Option<Probe>>>,
    nat: &Arc<Nat>,
    wg: &Arc<WgConfig>,
    live: &Arc<Liveness>,
    ev_tx: &mpsc::UnboundedSender<WgEvent>,
    ev_rx: &mut mpsc::UnboundedReceiver<WgEvent>,
) -> Outcome {
    let shared = &ctx.shared;
    let timeouts = ctx.timeouts();
    while ev_rx.try_recv().is_ok() {}
    set_probe(probe, None);

    shared.report(State::Connecting, "handshake");
    let sock = match make_socket(wg.peer.endpoint, shared).await {
        Ok(s) => s,
        Err(cause) => return Outcome::Failed(cause),
    };
    set_socket(slot, Some(sock.clone()));
    dev.reset();

    let _rx = AbortOnDrop(tokio::spawn(udp_rx(
        sock.clone(),
        dev.clone(),
        ctx.writer.clone(),
        shared.clone(),
        nat.clone(),
        wg.clone(),
        probe.clone(),
        live.clone(),
        ev_tx.clone(),
    )));
    let _timers = AbortOnDrop(tokio::spawn(timers(
        sock.clone(),
        dev.clone(),
        ev_tx.clone(),
    )));

    if let Some(init) = dev.handshake_init() {
        let _ = sock.send(&init).await;
    }

    // 1. Handshake.
    let hs = tokio::time::timeout(timeouts.handshake, async {
        loop {
            match ev_rx.recv().await {
                Some(WgEvent::HandshakeDone) => return Ok(()),
                Some(WgEvent::Expired) | None => return Err("wg-expired"),
                Some(_) => {}
            }
        }
    })
    .await;
    match hs {
        Err(_) => return Outcome::Failed("handshake-timeout"),
        Ok(Err(c)) => return Outcome::Failed(c),
        Ok(Ok(())) => {}
    }

    // 2. Verificación: DNS real por el túnel.
    shared.report(State::Verifying, "dns-probe");
    let Some(server) = wg.dns.first().copied() else {
        return Outcome::Failed("verify-config");
    };
    let src_ip = match server {
        IpAddr::V4(_) => wg.ipv4().map(IpAddr::V4),
        IpAddr::V6(_) => wg.ipv6().map(IpAddr::V6),
    };
    let Some(src_ip) = src_ip else {
        return Outcome::Failed("verify-config");
    };
    let verified = tokio::time::timeout(timeouts.verify, async {
        loop {
            let id = send_probe(dev, &sock, probe, wg, src_ip, server).await?;
            let wait = tokio::time::timeout(PROBE_RETRY, async {
                loop {
                    match ev_rx.recv().await {
                        Some(WgEvent::ProbeAnswered(a)) if a == id => return Ok(()),
                        Some(WgEvent::Expired) | None => return Err("wg-expired"),
                        Some(_) => {}
                    }
                }
            })
            .await;
            match wait {
                Ok(r) => return r,
                Err(_) => continue, // reintento con otro id
            }
        }
    })
    .await;
    set_probe(probe, None);
    match verified {
        Err(_) => return Outcome::Failed("verify-timeout"),
        Ok(Err(c)) => return Outcome::Failed(c),
        Ok(Ok(())) => {}
    }

    // 3. READY (solo si la generación sigue vigente).
    live.reset();
    if !shared.report(State::ReadyVpn, "verified") {
        return Outcome::Failed("superseded");
    }

    // 4. Vigilancia (ver el comentario del módulo).
    let mut last_proof = Instant::now();
    let mut live_probe: Option<LiveProbe> = None;
    let mut tick = tokio::time::interval(LIVENESS_TICK);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            ev = ev_rx.recv() => match ev {
                Some(WgEvent::Expired) | None => {
                    set_probe(probe, None);
                    return Outcome::Failed("wg-expired");
                }
                // Solo se emite para la sonda vigente; un handshake
                // completo también prueba que el servidor contesta.
                Some(WgEvent::ProbeAnswered(_)) | Some(WgEvent::HandshakeDone) => {
                    if live_probe.take().is_some() {
                        set_probe(probe, None);
                    }
                    last_proof = Instant::now();
                }
            },
            _ = tick.tick() => {
                let now = Instant::now();
                match live_probe {
                    Some(lp) if now - lp.started >= timeouts.liveness_probe => {
                        set_probe(probe, None);
                        return Outcome::Failed("wg-no-reply");
                    }
                    Some(lp) if now - lp.sent >= LIVENESS_RESEND => {
                        if let Err(c) = send_probe(dev, &sock, probe, wg, src_ip, server).await {
                            return Outcome::Failed(c);
                        }
                        live_probe = Some(LiveProbe { sent: now, ..lp });
                    }
                    Some(_) => {}
                    None => {
                        let silent = live.unanswered_for().is_some_and(|d| d >= timeouts.silence);
                        let stale = live.since_tx().is_some_and(|d| d < timeouts.liveness)
                            && now - last_proof >= timeouts.liveness;
                        if silent || stale {
                            if let Err(c) = send_probe(dev, &sock, probe, wg, src_ip, server).await {
                                return Outcome::Failed(c);
                            }
                            live_probe = Some(LiveProbe { started: now, sent: now });
                        }
                    }
                }
            }
        }
    }
}

/// Envía por el túnel una consulta DNS real al servidor DNS de la
/// configuración y la deja registrada para reconocer su respuesta, que no
/// llega a las apps. Devuelve su identificador.
async fn send_probe(
    dev: &WgDevice,
    sock: &UdpSocket,
    probe: &Mutex<Option<Probe>>,
    wg: &WgConfig,
    src_ip: IpAddr,
    server: IpAddr,
) -> Result<u16, &'static str> {
    let id = random_u16();
    let port = 20_000 + random_u16() % 40_000;
    let p = Probe {
        id,
        src: SocketAddr::new(src_ip, port),
        server: SocketAddr::new(server, 53),
        name: wg.verify_dns_name.clone(),
    };
    let query = dns::build_query(id, &p.name, dns::TYPE_A);
    let Some(pkt) = wire::build_udp(p.src, p.server, &query) else {
        return Err("verify-config");
    };
    set_probe(probe, Some(p));
    if let Some(enc) = dev.encapsulate(&pkt) {
        let _ = sock.send(&enc).await;
    }
    Ok(id)
}

fn set_probe(probe: &Mutex<Option<Probe>>, p: Option<Probe>) {
    match probe.lock() {
        Ok(mut g) => *g = p,
        Err(e) => *e.into_inner() = p,
    }
}

fn random_u16() -> u16 {
    let mut b = [0u8; 2];
    if getrandom::fill(&mut b).is_err() {
        // Sin aleatoriedad del sistema: valor del reloj (solo afecta a la
        // sonda, no a la criptografía).
        let t = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.subsec_nanos())
            .unwrap_or(0);
        return t as u16;
    }
    u16::from_be_bytes(b)
}

/// Temporizadores de WireGuard: retransmisión de handshake, rekey y
/// keepalive.
async fn timers(sock: Arc<UdpSocket>, dev: Arc<WgDevice>, ev: mpsc::UnboundedSender<WgEvent>) {
    let mut tick = tokio::time::interval(TIMER_TICK);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tick.tick().await;
        match dev.update_timers() {
            Ok(Some(p)) => {
                let _ = sock.send(&p).await;
            }
            Ok(None) => {}
            Err(WireGuardError::ConnectionExpired) => {
                let _ = ev.send(WgEvent::Expired);
            }
            Err(_) => {}
        }
    }
}

/// Receptor UDP: descifra y entrega a la TUN (solo en READY_VPN).
#[allow(clippy::too_many_arguments)]
async fn udp_rx(
    sock: Arc<UdpSocket>,
    dev: Arc<WgDevice>,
    writer: TunWriter,
    shared: Arc<Shared>,
    nat: Arc<Nat>,
    wg: Arc<WgConfig>,
    probe: Arc<Mutex<Option<Probe>>>,
    live: Arc<Liveness>,
    ev: mpsc::UnboundedSender<WgEvent>,
) {
    let mut buf = vec![0u8; 65_535];
    loop {
        let n = match sock.recv(&mut buf).await {
            Ok(n) => n,
            Err(_) => {
                // ICMP «puerto inalcanzable» u otros errores transitorios.
                tokio::time::sleep(Duration::from_millis(50)).await;
                continue;
            }
        };
        let Ok(kind) = Packet::from_bytes(BytesMut::from(&buf[..n])).try_into_wg() else {
            continue;
        };
        let is_response = matches!(kind, WgKind::HandshakeResp(_));
        let (result, queued) = {
            let mut t = dev.lock();
            let r = t.handle_incoming_packet(kind);
            let mtu = dev.mtu;
            let q: Vec<Vec<u8>> = t.get_queued_packets(|| mtu).map(to_bytes).collect();
            (r, q)
        };
        if !matches!(result, TunnResult::Err(_)) {
            live.received();
        }
        match result {
            TunnResult::WriteToNetwork(p) => {
                let _ = sock.send(&to_bytes(p)).await;
                if is_response {
                    let _ = ev.send(WgEvent::HandshakeDone);
                }
            }
            TunnResult::WriteToTunnel(p) => {
                if !p.is_empty() {
                    let mut data = p.as_ref().to_vec();
                    deliver(&mut data, &writer, &shared, &nat, &wg, &probe, &ev);
                }
            }
            TunnResult::Done | TunnResult::Err(_) => {}
        }
        for q in queued {
            let _ = sock.send(&q).await;
        }
    }
}

/// Paquete descifrado: sonda, política y traducción hacia la TUN.
fn deliver(
    data: &mut Vec<u8>,
    writer: &TunWriter,
    shared: &Shared,
    nat: &Nat,
    wg: &WgConfig,
    probe: &Mutex<Option<Probe>>,
    ev: &mpsc::UnboundedSender<WgEvent>,
) {
    // ¿Respuesta a la sonda de verificación? No llega a las aplicaciones.
    let answered = match probe.lock() {
        Ok(g) => g.as_ref().filter(|p| p.matches(data)).map(|p| p.id),
        Err(_) => None,
    };
    if let Some(id) = answered {
        let _ = ev.send(WgEvent::ProbeAnswered(id));
        return;
    }
    let info = classify(data, &VirtualDns::default());
    if shared.state() != State::ReadyVpn {
        shared.count_drop(info.as_ref());
        return;
    }
    let Ok(info) = info else {
        Stats::inc(&shared.stats.dropped_by_policy);
        return;
    };
    // Enrutamiento criptográfico: el origen debe estar autorizado al par.
    if !any_contains(&wg.peer.allowed_ips, info.src) {
        Stats::inc(&shared.stats.dropped_by_policy);
        return;
    }
    if info.class == Class::Icmp || !(info.is_tcp() || info.is_udp()) {
        shared.count_drop(Ok(&info));
        return;
    }
    let Some(dst) = nat.inbound_dst(info.dst) else {
        Stats::inc(&shared.stats.dropped_by_policy);
        return;
    };
    wire::rewrite_dst(data, &info, dst);
    if let Some(src) = nat.inbound_src(&info) {
        wire::rewrite_src(data, &info, src);
    }
    writer.send(std::mem::take(data));
}

/// TUN → WireGuard.
#[allow(clippy::too_many_arguments)]
async fn tun_to_wg(
    mut inbound: mpsc::Receiver<Vec<u8>>,
    shared: Arc<Shared>,
    dev: Arc<WgDevice>,
    slot: SocketSlot,
    nat: Arc<Nat>,
    wg: Arc<WgConfig>,
    vdns: VirtualDns,
    live: Arc<Liveness>,
) {
    while let Some(mut pkt) = inbound.recv().await {
        let info = classify(&pkt, &vdns);
        let Ok(info) = info else {
            shared.count_drop(info.as_ref());
            continue;
        };
        let Some(proto) = info.proto() else {
            shared.count_drop(Ok(&info));
            continue;
        };
        if shared.route(proto) != Route::Vpn {
            shared.count_drop(Ok(&info));
            continue;
        }
        // IPv6 solo si la configuración WireGuard tiene dirección IPv6.
        let Some(src) = nat.outbound_src(info.src) else {
            Stats::inc(&shared.stats.dropped_by_policy);
            continue;
        };
        let mut dst = info.dst;
        if proto == Proto::Dns {
            let Some(d) = nat.dns_target(info.version) else {
                Stats::inc(&shared.stats.dropped_by_policy);
                continue;
            };
            dst = d;
        }
        if !any_contains(&wg.peer.allowed_ips, dst) {
            Stats::inc(&shared.stats.dropped_by_policy);
            continue;
        }
        wire::rewrite_src(&mut pkt, &info, src);
        if dst != info.dst {
            wire::rewrite_dst(&mut pkt, &info, dst);
        }
        let Some(sock) = current_socket(&slot) else {
            Stats::inc(&shared.stats.dropped_by_policy);
            continue;
        };
        if let Some(enc) = dev.encapsulate(&pkt) {
            if sock.send(&enc).await.is_ok() {
                live.sent();
            }
        }
    }
}
