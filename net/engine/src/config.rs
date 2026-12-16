//! `configJson`: análisis y validación estricta.
//!
//! Esquema documentado en `net/engine/README.md`. Cualquier error produce un
//! [`ConfigError`] con el nombre del campo (nunca su valor) y el motor
//! arranca en BLOCK con la causa `invalid-config:<campo>`.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::PathBuf;
use std::time::Duration;

use base64::Engine as _;
use serde::Deserialize;
use unbound_policy::Mode;
use zeroize::Zeroizing;

use crate::cidr::Cidr;

/// MTU mínima admitida (mínimo de IPv6).
pub const MIN_MTU: u16 = 1280;
/// MTU máxima admitida.
pub const MAX_MTU: u16 = 9000;

/// Error de configuración: solo el nombre del campo, sin valores.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigError {
    /// Campo inválido (p. ej. `wireguard.peers.endpoint`).
    pub field: &'static str,
}

impl ConfigError {
    fn at(field: &'static str) -> ConfigError {
        ConfigError { field }
    }

    /// Causa para `onState` (sin identificadores).
    pub fn cause(&self) -> String {
        format!("invalid-config:{}", self.field)
    }
}

// ---------------------------------------------------------------------------
// Forma JSON (serde). Campos desconocidos = error.

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawConfig {
    generation: u64,
    mode: String,
    #[serde(default)]
    mtu: Option<u32>,
    #[serde(default)]
    tun: Option<RawTun>,
    #[serde(default)]
    state_dir: Option<String>,
    #[serde(default)]
    cache_dir: Option<String>,
    #[serde(default)]
    wireguard: Option<RawWireguard>,
    #[serde(default)]
    tor: Option<RawTor>,
    #[serde(default)]
    timeouts: Option<RawTimeouts>,
    /// Perfil de poca memoria (teléfonos de 2–3 GB): cuota de Arti y menos flujos.
    #[serde(default)]
    low_memory: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawTun {
    ipv4: String,
    #[serde(default)]
    ipv6: Option<String>,
    dns_v4: String,
    #[serde(default)]
    dns_v6: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawWireguard {
    private_key: Zeroizing<String>,
    addresses: Vec<String>,
    dns: Vec<String>,
    peers: Vec<RawPeer>,
    verify_dns_name: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPeer {
    public_key: String,
    #[serde(default)]
    preshared_key: Option<Zeroizing<String>>,
    endpoint: String,
    allowed_ips: Vec<String>,
    #[serde(default)]
    persistent_keepalive: Option<u32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawTor {
    #[serde(default)]
    bridges: Vec<String>,
    /// `"network"` (por defecto) o `"mesh"` (docs/SALIDA-MALLA.md).
    #[serde(default)]
    egress: Option<String>,
    #[serde(default = "default_true")]
    isolate_by_uid: bool,
    verify_target: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawTimeouts {
    #[serde(default)]
    handshake_s: Option<u64>,
    #[serde(default)]
    verify_s: Option<u64>,
    #[serde(default)]
    bootstrap_s: Option<u64>,
    #[serde(default)]
    silence_s: Option<u64>,
    #[serde(default)]
    liveness_s: Option<u64>,
    #[serde(default)]
    liveness_probe_s: Option<u64>,
}

fn default_true() -> bool {
    true
}

// ---------------------------------------------------------------------------
// Configuración validada.

/// Configuración validada del motor.
#[derive(Debug, Clone)]
pub struct EngineConfig {
    /// Generación de política (NET-08).
    pub generation: u64,
    /// Modo solicitado.
    pub mode: Mode,
    /// MTU de la interfaz TUN.
    pub mtu: u16,
    /// Direcciones de la interfaz TUN.
    pub tun: TunConfig,
    /// Plazos.
    pub timeouts: Timeouts,
    /// Parte específica del modo.
    pub transport: Transport,
}

/// Parte de la configuración que depende del modo.
#[derive(Debug, Clone)]
pub enum Transport {
    /// Bloqueo total.
    Block,
    /// Tor.
    Tor(TorConfig),
    /// WireGuard.
    Vpn(WgConfig),
}

/// Direcciones de la interfaz TUN que crea el servicio VPN.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TunConfig {
    /// Dirección IPv4 de la interfaz.
    pub ipv4: Ipv4Addr,
    /// Dirección IPv6 de la interfaz, si la hay.
    pub ipv6: Option<Ipv6Addr>,
    /// Resolvedor DNS virtual IPv4.
    pub dns_v4: Ipv4Addr,
    /// Resolvedor DNS virtual IPv6.
    pub dns_v6: Option<Ipv6Addr>,
}

impl Default for TunConfig {
    fn default() -> TunConfig {
        TunConfig {
            ipv4: Ipv4Addr::new(10, 111, 0, 2),
            ipv6: None,
            dns_v4: Ipv4Addr::new(10, 111, 0, 53),
            dns_v6: None,
        }
    }
}

impl TunConfig {
    /// Direcciones del resolvedor virtual para el clasificador.
    pub fn virtual_dns(&self) -> unbound_policy::packet::VirtualDns {
        unbound_policy::packet::VirtualDns {
            v4: Some(self.dns_v4),
            v6: self.dns_v6,
        }
    }
}

/// Plazos de conexión y verificación.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timeouts {
    /// Hasta completar el handshake WireGuard.
    pub handshake: Duration,
    /// Hasta validar la sonda (DNS por WireGuard o flujo por Tor).
    pub verify: Duration,
    /// Hasta completar el arranque de Tor.
    pub bootstrap: Duration,
    /// VPN en READY: enviado sin recibir nada del servidor durante este
    /// tiempo, se sondea (`BYTES_RX_TIMEOUT` de la comprobación de
    /// conectividad de Mullvad, `talpid-wireguard`).
    pub silence: Duration,
    /// VPN en READY: con tráfico saliente, edad máxima de la última prueba
    /// de vida (sonda contestada o handshake completo). Cubre el bloqueo en
    /// un solo sentido, en el que siguen llegando paquetes del servidor y la
    /// regla anterior no salta.
    pub liveness: Duration,
    /// VPN en READY: plazo de la sonda; sin respuesta, `wg-no-reply`
    /// (`PING_TIMEOUT` de Mullvad).
    pub liveness_probe: Duration,
}

impl Default for Timeouts {
    fn default() -> Timeouts {
        Timeouts {
            handshake: Duration::from_secs(15),
            verify: Duration::from_secs(15),
            bootstrap: Duration::from_secs(180),
            silence: Duration::from_secs(5),
            liveness: Duration::from_secs(30),
            liveness_probe: Duration::from_secs(15),
        }
    }
}

/// Configuración WireGuard validada.
#[derive(Clone)]
pub struct WgConfig {
    /// Clave privada X25519 (se borra de la memoria al liberarse).
    pub private_key: Zeroizing<[u8; 32]>,
    /// Direcciones de la interfaz WireGuard.
    pub addresses: Vec<Cidr>,
    /// Servidores DNS dentro del túnel.
    pub dns: Vec<IpAddr>,
    /// Único par admitido en esta versión.
    pub peer: WgPeer,
    /// Nombre que se resuelve por el túnel para verificar la salida.
    pub verify_dns_name: String,
}

impl std::fmt::Debug for WgConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Nunca imprimir claves ni direcciones.
        f.debug_struct("WgConfig").finish_non_exhaustive()
    }
}

impl WgConfig {
    /// Primera dirección IPv4 de la interfaz WireGuard.
    pub fn ipv4(&self) -> Option<Ipv4Addr> {
        self.addresses.iter().find_map(|c| match c.addr {
            IpAddr::V4(a) => Some(a),
            _ => None,
        })
    }

    /// Primera dirección IPv6 de la interfaz WireGuard.
    pub fn ipv6(&self) -> Option<Ipv6Addr> {
        self.addresses.iter().find_map(|c| match c.addr {
            IpAddr::V6(a) => Some(a),
            _ => None,
        })
    }

    /// Primer DNS de la familia indicada.
    pub fn dns_for(&self, v4: bool) -> Option<IpAddr> {
        self.dns.iter().copied().find(|a| a.is_ipv4() == v4)
    }
}

/// Par WireGuard.
#[derive(Clone)]
pub struct WgPeer {
    /// Clave pública del par.
    pub public_key: [u8; 32],
    /// Clave precompartida opcional.
    pub preshared_key: Option<Zeroizing<[u8; 32]>>,
    /// Extremo (dirección IP literal y puerto).
    pub endpoint: SocketAddr,
    /// Prefijos autorizados por el par.
    pub allowed_ips: Vec<Cidr>,
    /// Keepalive persistente en segundos (`None` = desactivado).
    pub persistent_keepalive: Option<u16>,
}

/// Configuración Tor validada.
#[derive(Debug, Clone)]
pub struct TorConfig {
    /// Estado persistente de Arti.
    pub state_dir: PathBuf,
    /// Caché de Arti.
    pub cache_dir: PathBuf,
    /// Líneas de puente.
    pub bridges: Vec<BridgeLine>,
    /// Aislar circuitos por UID.
    pub isolate_by_uid: bool,
    /// Destino de la sonda de verificación.
    pub verify_host: String,
    /// Puerto de la sonda de verificación.
    pub verify_port: u16,
    /// Perfil de poca memoria: cuota de memoria de Arti y menos flujos simultáneos.
    pub low_memory: bool,
    /// Transporte conectable en proceso que Arti debe usar. Nunca viene de la
    /// configuración JSON: lo fija el motor al arrancar `tor::pt`.
    pub pt_proxy: Option<crate::tor::pt::PtProxy>,
    /// Por dónde salen las conexiones de Arti.
    pub egress: Egress,
}

/// Por dónde salen las conexiones TCP de Arti (guardias, directorios).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Egress {
    /// Sockets protegidos por la red física.
    #[default]
    Network,
    /// A través de un contacto de la malla que comparte su conexión
    /// ([`crate::Callbacks::egress_dial`]). Sin puentes.
    Mesh,
}

/// Línea de puente (sin el prefijo `Bridge`).
#[derive(Clone, PartialEq, Eq)]
pub struct BridgeLine {
    /// Texto de la línea.
    pub line: String,
    /// Nombre del transporte conectable, o `None` para un puente directo.
    pub transport: Option<String>,
}

impl std::fmt::Debug for BridgeLine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Las direcciones de puentes son sensibles: no se imprimen.
        f.debug_struct("BridgeLine")
            .field("transport", &self.transport)
            .finish_non_exhaustive()
    }
}

// ---------------------------------------------------------------------------

/// Resultado de analizar `configJson`.
#[derive(Debug)]
// Se crea una vez por `start` y se consume enseguida: el tamaño de la
// variante grande no importa y una caja solo añadiría ruido.
#[allow(clippy::large_enum_variant)]
pub enum Parsed {
    /// Configuración válida.
    Ok(EngineConfig),
    /// Configuración inválida; `generation` si se pudo leer.
    Invalid {
        /// Generación declarada, si es legible.
        generation: Option<u64>,
        /// Error.
        error: ConfigError,
    },
}

/// Analiza y valida `configJson`.
pub fn parse(json: &str) -> Parsed {
    match serde_json::from_str::<RawConfig>(json) {
        Ok(raw) => {
            let generation = raw.generation;
            match validate(raw) {
                Ok(cfg) => Parsed::Ok(cfg),
                Err(error) => Parsed::Invalid {
                    generation: Some(generation),
                    error,
                },
            }
        }
        Err(_) => {
            // Mensajes de serde pueden contener valores: no se propagan.
            let generation = serde_json::from_str::<serde_json::Value>(json)
                .ok()
                .and_then(|v| v.get("generation").and_then(|g| g.as_u64()));
            Parsed::Invalid {
                generation,
                error: ConfigError::at("json"),
            }
        }
    }
}

fn validate(raw: RawConfig) -> Result<EngineConfig, ConfigError> {
    let mode = Mode::from_name(&raw.mode).ok_or(ConfigError::at("mode"))?;
    let mtu = match raw.mtu {
        None => MIN_MTU,
        Some(m) => {
            let m = u16::try_from(m).map_err(|_| ConfigError::at("mtu"))?;
            if !(MIN_MTU..=MAX_MTU).contains(&m) {
                return Err(ConfigError::at("mtu"));
            }
            m
        }
    };
    let tun = match raw.tun {
        Some(t) => validate_tun(t)?,
        None if mode == Mode::Block => TunConfig::default(),
        None => return Err(ConfigError::at("tun")),
    };
    let timeouts = validate_timeouts(raw.timeouts)?;

    // Las secciones de otros modos se analizan (estructura) pero no se usan.
    let transport = match mode {
        Mode::Block => Transport::Block,
        Mode::Vpn => {
            let wg = raw.wireguard.ok_or(ConfigError::at("wireguard"))?;
            Transport::Vpn(validate_wg(wg)?)
        }
        Mode::Tor => {
            let tor = raw.tor.ok_or(ConfigError::at("tor"))?;
            let state_dir = validate_dir(raw.state_dir, "state_dir")?;
            let cache_dir = validate_dir(raw.cache_dir, "cache_dir")?;
            Transport::Tor(validate_tor(tor, state_dir, cache_dir, raw.low_memory)?)
        }
    };
    Ok(EngineConfig {
        generation: raw.generation,
        mode,
        mtu,
        tun,
        timeouts,
        transport,
    })
}

fn validate_tun(t: RawTun) -> Result<TunConfig, ConfigError> {
    let ipv4 = t.ipv4.parse().map_err(|_| ConfigError::at("tun.ipv4"))?;
    let dns_v4 = t
        .dns_v4
        .parse()
        .map_err(|_| ConfigError::at("tun.dns_v4"))?;
    let ipv6 = t
        .ipv6
        .map(|s| s.parse().map_err(|_| ConfigError::at("tun.ipv6")))
        .transpose()?;
    let dns_v6 = t
        .dns_v6
        .map(|s| s.parse().map_err(|_| ConfigError::at("tun.dns_v6")))
        .transpose()?;
    if ipv4 == dns_v4 {
        return Err(ConfigError::at("tun.dns_v4"));
    }
    if dns_v6.is_some() && ipv6.is_none() {
        return Err(ConfigError::at("tun.dns_v6"));
    }
    Ok(TunConfig {
        ipv4,
        ipv6,
        dns_v4,
        dns_v6,
    })
}

fn validate_timeouts(t: Option<RawTimeouts>) -> Result<Timeouts, ConfigError> {
    let mut out = Timeouts::default();
    let Some(t) = t else {
        return Ok(out);
    };
    let secs = |v: Option<u64>, field: &'static str, default: Duration| match v {
        None => Ok(default),
        Some(s) if (1..=600).contains(&s) => Ok(Duration::from_secs(s)),
        Some(_) => Err(ConfigError::at(field)),
    };
    out.handshake = secs(t.handshake_s, "timeouts.handshake_s", out.handshake)?;
    out.verify = secs(t.verify_s, "timeouts.verify_s", out.verify)?;
    out.bootstrap = secs(t.bootstrap_s, "timeouts.bootstrap_s", out.bootstrap)?;
    out.silence = secs(t.silence_s, "timeouts.silence_s", out.silence)?;
    out.liveness = secs(t.liveness_s, "timeouts.liveness_s", out.liveness)?;
    out.liveness_probe = secs(
        t.liveness_probe_s,
        "timeouts.liveness_probe_s",
        out.liveness_probe,
    )?;
    Ok(out)
}

fn validate_dir(dir: Option<String>, field: &'static str) -> Result<PathBuf, ConfigError> {
    let dir = dir.ok_or(ConfigError::at(field))?;
    let path = PathBuf::from(&dir);
    if dir.is_empty() || !path.is_absolute() || dir.contains('\0') {
        return Err(ConfigError::at(field));
    }
    Ok(path)
}

fn key32(s: &str, field: &'static str) -> Result<Zeroizing<[u8; 32]>, ConfigError> {
    let bytes = Zeroizing::new(
        base64::engine::general_purpose::STANDARD
            .decode(s.trim())
            .map_err(|_| ConfigError::at(field))?,
    );
    if bytes.len() != 32 {
        return Err(ConfigError::at(field));
    }
    let mut out = Zeroizing::new([0u8; 32]);
    out.copy_from_slice(&bytes);
    Ok(out)
}

fn validate_wg(wg: RawWireguard) -> Result<WgConfig, ConfigError> {
    let private_key = key32(&wg.private_key, "wireguard.private_key")?;
    if private_key.iter().all(|b| *b == 0) {
        return Err(ConfigError::at("wireguard.private_key"));
    }
    let addresses = wg
        .addresses
        .iter()
        .map(|a| {
            a.parse::<Cidr>()
                .map_err(|_| ConfigError::at("wireguard.addresses"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    if addresses.is_empty() || addresses.len() > 8 {
        return Err(ConfigError::at("wireguard.addresses"));
    }
    let dns = wg
        .dns
        .iter()
        .map(|a| {
            a.parse::<IpAddr>()
                .map_err(|_| ConfigError::at("wireguard.dns"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    if dns.is_empty() || dns.len() > 8 {
        return Err(ConfigError::at("wireguard.dns"));
    }
    // La sonda DNS sale desde una dirección de la misma familia que el
    // primer servidor DNS.
    let first_v4 = dns[0].is_ipv4();
    if !addresses.iter().any(|c| c.is_ipv4() == first_v4) {
        return Err(ConfigError::at("wireguard.dns"));
    }
    if wg.peers.len() != 1 {
        return Err(ConfigError::at("wireguard.peers"));
    }
    let Some(p) = wg.peers.into_iter().next() else {
        return Err(ConfigError::at("wireguard.peers"));
    };
    let public_key = *key32(&p.public_key, "wireguard.peers.public_key")?;
    let preshared_key = p
        .preshared_key
        .as_ref()
        .map(|k| key32(k, "wireguard.peers.preshared_key"))
        .transpose()?;
    // Solo direcciones literales: resolver el nombre del extremo fuera del
    // túnel sería una fuga (§5.1.3: catálogo firmado con direcciones).
    let endpoint: SocketAddr = p
        .endpoint
        .parse()
        .map_err(|_| ConfigError::at("wireguard.peers.endpoint"))?;
    if endpoint.port() == 0 || endpoint.ip().is_unspecified() {
        return Err(ConfigError::at("wireguard.peers.endpoint"));
    }
    let allowed_ips = p
        .allowed_ips
        .iter()
        .map(|a| {
            a.parse::<Cidr>()
                .map_err(|_| ConfigError::at("wireguard.peers.allowed_ips"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    if allowed_ips.is_empty() {
        return Err(ConfigError::at("wireguard.peers.allowed_ips"));
    }
    let persistent_keepalive = match p.persistent_keepalive {
        None | Some(0) => None,
        Some(k) => Some(
            u16::try_from(k)
                .map_err(|_| ConfigError::at("wireguard.peers.persistent_keepalive"))?,
        ),
    };
    let verify_dns_name = normalize_hostname(&wg.verify_dns_name)
        .ok_or(ConfigError::at("wireguard.verify_dns_name"))?;
    Ok(WgConfig {
        private_key,
        addresses,
        dns,
        peer: WgPeer {
            public_key,
            preshared_key,
            endpoint,
            allowed_ips,
            persistent_keepalive,
        },
        verify_dns_name,
    })
}

fn validate_tor(
    t: RawTor,
    state_dir: PathBuf,
    cache_dir: PathBuf,
    low_memory: bool,
) -> Result<TorConfig, ConfigError> {
    let (verify_host, verify_port) =
        parse_host_port(&t.verify_target).ok_or(ConfigError::at("tor.verify_target"))?;
    let bridges = t
        .bridges
        .iter()
        .map(|l| parse_bridge_line(l).ok_or(ConfigError::at("tor.bridges")))
        .collect::<Result<Vec<_>, _>>()?;
    if bridges.len() > 64 {
        return Err(ConfigError::at("tor.bridges"));
    }
    let egress = match t.egress.as_deref() {
        None | Some("network") => Egress::Network,
        // Los puentes por la malla no están hechos: nunca se cambian por Tor directo.
        Some("mesh") if bridges.is_empty() => Egress::Mesh,
        _ => return Err(ConfigError::at("tor.egress")),
    };
    Ok(TorConfig {
        state_dir,
        cache_dir,
        bridges,
        isolate_by_uid: t.isolate_by_uid,
        verify_host,
        verify_port,
        low_memory,
        pt_proxy: None,
        egress,
    })
}

/// `host:port` o `[v6]:port`. El host es un nombre válido o una IP literal.
pub(crate) fn parse_host_port(s: &str) -> Option<(String, u16)> {
    if let Ok(sa) = s.parse::<SocketAddr>() {
        return (sa.port() != 0).then(|| (sa.ip().to_string(), sa.port()));
    }
    let (host, port) = s.rsplit_once(':')?;
    if !port.bytes().all(|c| c.is_ascii_digit()) || port.is_empty() || port.len() > 5 {
        return None;
    }
    let port: u16 = port.parse().ok()?;
    if port == 0 {
        return None;
    }
    Some((normalize_hostname(host)?, port))
}

/// Normaliza un nombre DNS (minúsculas, sin punto final) o `None` si no es
/// válido: 1..=253 octetos, etiquetas de 1..=63 con `[a-z0-9_-]`, sin guion
/// inicial o final.
pub(crate) fn normalize_hostname(name: &str) -> Option<String> {
    let name = name.strip_suffix('.').unwrap_or(name);
    if name.is_empty() || name.len() > 253 {
        return None;
    }
    for label in name.split('.') {
        let b = label.as_bytes();
        if b.is_empty() || b.len() > 63 {
            return None;
        }
        if !b
            .iter()
            .all(|c| c.is_ascii_alphanumeric() || *c == b'-' || *c == b'_')
        {
            return None;
        }
        if b[0] == b'-' || b[b.len() - 1] == b'-' {
            return None;
        }
    }
    Some(name.to_ascii_lowercase())
}

/// Analiza una línea de puente con o sin el prefijo `Bridge`.
///
/// Solo distingue puente directo (`IP:puerto huella`) de puente con
/// transporte conectable (`obfs4 IP:puerto ...`); Arti valida el resto.
pub(crate) fn parse_bridge_line(line: &str) -> Option<BridgeLine> {
    let mut line = line.trim();
    if line.len() > 2048 || line.contains(['\n', '\r', '\0']) {
        return None;
    }
    if let Some(rest) = line
        .strip_prefix("Bridge ")
        .or_else(|| line.strip_prefix("bridge "))
    {
        line = rest.trim();
    }
    let first = line.split_whitespace().next()?;
    let transport = if first.parse::<SocketAddr>().is_ok() {
        None
    } else {
        // Nombre de transporte: identificador C.
        let ok = first
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_')
            && !first.as_bytes()[0].is_ascii_digit();
        if !ok {
            return None;
        }
        Some(first.to_ascii_lowercase())
    };
    // Tiene que haber algo después del primer campo (dirección o huella).
    if line.split_whitespace().count() < 2 {
        return None;
    }
    Some(BridgeLine {
        line: line.to_string(),
        transport,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) const KEY_A: &str = "YH5kUE2tdfAbPDgsXdtFuW5XLqvTVfdIfm7wCcHPimI=";
    pub(crate) const KEY_B: &str = "x5ccaBNKx8o7tk9/rrBgQD8YkRn0pnzbQJEFKIGmtUE=";

    fn vpn_json(extra: &str) -> String {
        format!(
            r#"{{"generation":3,"mode":"VPN","mtu":1280,
            "tun":{{"ipv4":"10.111.0.2","ipv6":"fd75:6e62:6f75::2","dns_v4":"10.111.0.53","dns_v6":"fd75:6e62:6f75::53"}},
            "state_dir":"/data/s","cache_dir":"/data/c",
            "wireguard":{{"private_key":"{KEY_A}","addresses":["10.66.0.2/32"],"dns":["10.66.0.1"],
              "peers":[{{"public_key":"{KEY_B}","preshared_key":null,"endpoint":"192.0.2.1:51820",
                "allowed_ips":["0.0.0.0/0","::/0"],"persistent_keepalive":0}}],
              "verify_dns_name":"example.com"}}{extra}}}"#
        )
    }

    fn tor_json(bridges: &str) -> String {
        format!(
            r#"{{"generation":9,"mode":"TOR","mtu":1280,
            "tun":{{"ipv4":"10.111.0.2","ipv6":"fd75:6e62:6f75::2","dns_v4":"10.111.0.53","dns_v6":"fd75:6e62:6f75::53"}},
            "state_dir":"/data/s","cache_dir":"/data/c",
            "tor":{{"bridges":[{bridges}],"isolate_by_uid":true,"verify_target":"check.torproject.org:443"}}}}"#
        )
    }

    fn invalid_field(json: &str) -> &'static str {
        match parse(json) {
            Parsed::Invalid { error, .. } => error.field,
            Parsed::Ok(_) => panic!("se esperaba configuración inválida"),
        }
    }

    #[test]
    fn valid_vpn() {
        let Parsed::Ok(cfg) = parse(&vpn_json("")) else {
            panic!()
        };
        assert_eq!(cfg.generation, 3);
        assert_eq!(cfg.mode, Mode::Vpn);
        let Transport::Vpn(wg) = cfg.transport else {
            panic!()
        };
        assert_eq!(wg.ipv4(), Some(Ipv4Addr::new(10, 66, 0, 2)));
        assert_eq!(wg.ipv6(), None);
        assert_eq!(wg.peer.endpoint, "192.0.2.1:51820".parse().unwrap());
        assert_eq!(wg.peer.persistent_keepalive, None);
        assert_eq!(wg.verify_dns_name, "example.com");
        // Debug no revela claves ni direcciones.
        let dbg = format!("{wg:?}");
        assert!(!dbg.contains("10.66") && !dbg.contains("YH5k"));
    }

    #[test]
    fn low_memory_profile() {
        let Parsed::Ok(cfg) = parse(&tor_json("")) else {
            panic!()
        };
        let Transport::Tor(t) = cfg.transport else {
            panic!()
        };
        assert!(!t.low_memory, "por defecto desactivado");

        let json =
            tor_json("").replacen(r#""mode":"TOR","#, r#""mode":"TOR","low_memory":true,"#, 1);
        let Parsed::Ok(cfg) = parse(&json) else {
            panic!()
        };
        let Transport::Tor(t) = cfg.transport else {
            panic!()
        };
        assert!(t.low_memory);

        let bad =
            tor_json("").replacen(r#""mode":"TOR","#, r#""mode":"TOR","low_memory":"si","#, 1);
        assert_eq!(invalid_field(&bad), "json");
        let unknown =
            tor_json("").replacen(r#""mode":"TOR","#, r#""mode":"TOR","lowmem":true,"#, 1);
        assert_eq!(invalid_field(&unknown), "json");
    }

    #[test]
    fn valid_tor_and_bridges() {
        let Parsed::Ok(cfg) = parse(&tor_json(
            r#""Bridge 192.0.2.3:443 4352E58420E68F5E40BF7C74FADDCCD9D1349413","obfs4 192.0.2.4:80 4352E58420E68F5E40BF7C74FADDCCD9D1349413 cert=abc iat-mode=0""#,
        )) else {
            panic!()
        };
        let Transport::Tor(t) = cfg.transport else {
            panic!()
        };
        assert_eq!(t.verify_host, "check.torproject.org");
        assert_eq!(t.verify_port, 443);
        assert_eq!(t.bridges.len(), 2);
        assert_eq!(t.bridges[0].transport, None);
        assert!(t.bridges[0].line.starts_with("192.0.2.3:443"));
        assert_eq!(t.bridges[1].transport.as_deref(), Some("obfs4"));
        assert!(t.isolate_by_uid);
    }

    #[test]
    fn tor_egress_defaults_to_the_network_and_accepts_the_mesh() {
        let with = |egress: &str, bridges: &str| {
            tor_json(bridges).replace(
                r#""isolate_by_uid":true"#,
                &format!(r#""isolate_by_uid":true,"egress":{egress}"#),
            )
        };
        let egress = |json: &str| match parse(json) {
            Parsed::Ok(EngineConfig {
                transport: Transport::Tor(t),
                ..
            }) => t.egress,
            _ => panic!("inválida: {json}"),
        };
        assert_eq!(Egress::Network, egress(&tor_json("")));
        assert_eq!(Egress::Network, egress(&with(r#""network""#, "")));
        assert_eq!(Egress::Mesh, egress(&with(r#""mesh""#, "")));
        assert_eq!("tor.egress", invalid_field(&with(r#""wifi""#, "")));
        // Un tipo distinto de texto lo rechaza ya el analizador.
        assert_eq!("json", invalid_field(&with("1", "")));
        // Con puentes, la malla no vale: no se sale sin ellos.
        assert_eq!(
            "tor.egress",
            invalid_field(&with(
                r#""mesh""#,
                r#""192.0.2.3:443 4352E58420E68F5E40BF7C74FADDCCD9D1349413""#
            ))
        );
    }

    #[test]
    fn block_needs_only_generation_and_mode() {
        let Parsed::Ok(cfg) = parse(r#"{"generation":1,"mode":"BLOCK"}"#) else {
            panic!()
        };
        assert_eq!(cfg.mode, Mode::Block);
        assert_eq!(cfg.mtu, 1280);
    }

    #[test]
    fn rejects_unknown_modes_and_fields() {
        assert_eq!(invalid_field(r#"{"generation":1,"mode":"DIRECT"}"#), "mode");
        assert_eq!(invalid_field(r#"{"generation":1,"mode":"tor"}"#), "mode");
        assert_eq!(
            invalid_field(r#"{"generation":1,"mode":"BLOCK","bypass":true}"#),
            "json"
        );
        assert_eq!(invalid_field(r#"{"mode":"BLOCK"}"#), "json");
        assert_eq!(invalid_field("no es json"), "json");
        assert_eq!(invalid_field(&vpn_json(r#","extra":1"#)), "json");
    }

    #[test]
    fn generation_recovered_from_invalid_config() {
        match parse(r#"{"generation":42,"mode":"VPN"}"#) {
            Parsed::Invalid { generation, error } => {
                assert_eq!(generation, Some(42));
                assert_eq!(error.field, "tun");
                assert_eq!(error.cause(), "invalid-config:tun");
            }
            _ => panic!(),
        }
        match parse(r#"{"generation":43,"mode":"VPN","sorpresa":1}"#) {
            Parsed::Invalid { generation, .. } => assert_eq!(generation, Some(43)),
            _ => panic!(),
        }
    }

    #[test]
    fn wireguard_field_validation() {
        let cases: &[(&str, &str, &str)] = &[
            (KEY_A, "QUJD", "wireguard.private_key"),
            (
                "192.0.2.1:51820",
                "vpn.example.com:51820",
                "wireguard.peers.endpoint",
            ),
            ("192.0.2.1:51820", "192.0.2.1:0", "wireguard.peers.endpoint"),
            (
                "192.0.2.1:51820",
                "0.0.0.0:51820",
                "wireguard.peers.endpoint",
            ),
            (
                "\"10.66.0.2/32\"",
                "\"10.66.0.2/40\"",
                "wireguard.addresses",
            ),
            ("\"10.66.0.1\"", "\"dns.example\"", "wireguard.dns"),
            ("\"10.66.0.1\"", "\"fd00::1\"", "wireguard.dns"),
            ("example.com", "-bad-.com", "wireguard.verify_dns_name"),
            (
                "\"persistent_keepalive\":0",
                "\"persistent_keepalive\":70000",
                "wireguard.peers.persistent_keepalive",
            ),
            (
                "\"allowed_ips\":[\"0.0.0.0/0\",\"::/0\"]",
                "\"allowed_ips\":[]",
                "wireguard.peers.allowed_ips",
            ),
            (
                "\"preshared_key\":null",
                "\"preshared_key\":\"AAAA\"",
                "wireguard.peers.preshared_key",
            ),
            ("\"mtu\":1280", "\"mtu\":1000", "mtu"),
            ("\"mtu\":1280", "\"mtu\":100000", "mtu"),
            (
                "\"dns_v4\":\"10.111.0.53\"",
                "\"dns_v4\":\"10.111.0.2\"",
                "tun.dns_v4",
            ),
        ];
        for (from, to, field) in cases {
            let json = vpn_json("").replacen(from, to, 1);
            assert_eq!(invalid_field(&json), *field, "{to}");
        }
        // Dos pares: no admitido en esta versión.
        let json = vpn_json("").replace(
            "\"persistent_keepalive\":0}]",
            &format!("\"persistent_keepalive\":0}},{{\"public_key\":\"{KEY_A}\",\"endpoint\":\"192.0.2.9:1\",\"allowed_ips\":[\"10.0.0.0/8\"]}}]"),
        );
        assert_eq!(invalid_field(&json), "wireguard.peers");
    }

    #[test]
    fn tor_field_validation() {
        assert_eq!(invalid_field(&tor_json(r#""obfs4""#)), "tor.bridges");
        assert_eq!(
            invalid_field(&tor_json(r#""1obfs 1.2.3.4:5 x""#)),
            "tor.bridges"
        );
        assert_eq!(
            invalid_field(
                &tor_json("").replace("check.torproject.org:443", "check.torproject.org")
            ),
            "tor.verify_target"
        );
        assert_eq!(
            invalid_field(&tor_json("").replace("\"/data/s\"", "\"relativo\"")),
            "state_dir"
        );
        assert_eq!(
            invalid_field(&tor_json("").replace(",\"cache_dir\":\"/data/c\"", "")),
            "cache_dir"
        );
    }

    #[test]
    fn timeouts_are_optional_and_bounded() {
        let Parsed::Ok(cfg) =
            parse(r#"{"generation":1,"mode":"BLOCK","timeouts":{"handshake_s":2}}"#)
        else {
            panic!()
        };
        assert_eq!(cfg.timeouts.handshake, Duration::from_secs(2));
        assert_eq!(cfg.timeouts.verify, Timeouts::default().verify);
        assert_eq!(cfg.timeouts.silence, Duration::from_secs(5));
        assert_eq!(cfg.timeouts.liveness, Duration::from_secs(30));
        assert_eq!(cfg.timeouts.liveness_probe, Duration::from_secs(15));
        assert_eq!(
            invalid_field(r#"{"generation":1,"mode":"BLOCK","timeouts":{"verify_s":0}}"#),
            "timeouts.verify_s"
        );
        let Parsed::Ok(cfg) = parse(
            r#"{"generation":1,"mode":"BLOCK","timeouts":{"silence_s":1,"liveness_s":3,"liveness_probe_s":2}}"#,
        ) else {
            panic!()
        };
        assert_eq!(cfg.timeouts.silence, Duration::from_secs(1));
        assert_eq!(cfg.timeouts.liveness, Duration::from_secs(3));
        assert_eq!(cfg.timeouts.liveness_probe, Duration::from_secs(2));
        assert_eq!(
            invalid_field(r#"{"generation":1,"mode":"BLOCK","timeouts":{"liveness_s":601}}"#),
            "timeouts.liveness_s"
        );
    }

    #[test]
    fn hostnames_and_host_ports() {
        assert_eq!(
            normalize_hostname("Example.COM.").as_deref(),
            Some("example.com")
        );
        assert_eq!(
            normalize_hostname("a_b.example").as_deref(),
            Some("a_b.example")
        );
        for bad in [
            "",
            ".",
            "a..b",
            "-a.com",
            "a-.com",
            "a b.com",
            "ñ.com",
            &"a".repeat(64),
        ] {
            assert_eq!(normalize_hostname(bad), None, "{bad}");
        }
        assert_eq!(parse_host_port("x.org:80"), Some(("x.org".into(), 80)));
        assert_eq!(
            parse_host_port("[2001:db8::1]:443"),
            Some(("2001:db8::1".into(), 443))
        );
        assert_eq!(
            parse_host_port("1.2.3.4:443"),
            Some(("1.2.3.4".into(), 443))
        );
        assert_eq!(parse_host_port("x.org:0"), None);
        assert_eq!(parse_host_port("x.org:99999"), None);
        assert_eq!(parse_host_port("x.org:+1"), None);
    }
}
