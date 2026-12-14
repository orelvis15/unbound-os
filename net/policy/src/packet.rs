//! Clasificador de paquetes IPv4/IPv6 leídos de la interfaz TUN.
//!
//! Reglas:
//! - Todos los accesos están comprobados: bytes arbitrarios producen un
//!   [`ParseError`], nunca un pánico (hay un objetivo de fuzzing en
//!   `policy/fuzz`).
//! - Solo se leen cabeceras; el contenido de la aplicación no se inspecciona.
//! - Un paquete que no se entiende no tiene [`Proto`] y la política lo
//!   bloquea.

use core::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use crate::mode::Proto;

/// Número de protocolo IP de ICMP.
pub const IPPROTO_ICMP: u8 = 1;
/// Número de protocolo IP de TCP.
pub const IPPROTO_TCP: u8 = 6;
/// Número de protocolo IP de UDP.
pub const IPPROTO_UDP: u8 = 17;
/// Número de protocolo IP de ICMPv6.
pub const IPPROTO_ICMPV6: u8 = 58;

/// Puerto DNS.
pub const DNS_PORT: u16 = 53;
/// Puerto de QUIC / HTTP/3.
pub const QUIC_PORT: u16 = 443;
/// Puertos STUN/TURN habituales (3478, 5349 y el de Google 19302).
pub const STUN_PORTS: [u16; 3] = [3478, 5349, 19302];

/// Máximo de cabeceras de extensión IPv6 que se recorren.
const MAX_IPV6_EXTENSIONS: usize = 8;

/// Direcciones del resolvedor DNS virtual anunciado en la interfaz TUN.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct VirtualDns {
    /// Dirección IPv4 del resolvedor virtual (p. ej. 10.111.0.53).
    pub v4: Option<Ipv4Addr>,
    /// Dirección IPv6 del resolvedor virtual.
    pub v6: Option<Ipv6Addr>,
}

impl VirtualDns {
    /// `true` si `addr` es una de las direcciones del resolvedor virtual.
    pub fn contains(&self, addr: IpAddr) -> bool {
        match addr {
            IpAddr::V4(a) => self.v4 == Some(a),
            IpAddr::V6(a) => self.v6 == Some(a),
        }
    }
}

/// Familia IP.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IpVersion {
    /// IPv4.
    V4,
    /// IPv6.
    V6,
}

/// Clase de tráfico a efectos de política.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Class {
    /// TCP genérico.
    Tcp,
    /// DNS (UDP o TCP, puerto 53) dirigido al resolvedor virtual.
    Dns,
    /// UDP al puerto 443 (QUIC / HTTP/3).
    Quic,
    /// UDP a puertos STUN/TURN (WebRTC).
    Stun,
    /// Otro UDP.
    Udp,
    /// ICMP o ICMPv6.
    Icmp,
    /// Cualquier otro protocolo.
    Other,
}

impl Class {
    /// Protocolo de política; `None` significa «siempre bloquear».
    pub const fn proto(self) -> Option<Proto> {
        match self {
            Class::Tcp => Some(Proto::Tcp),
            Class::Dns => Some(Proto::Dns),
            Class::Quic | Class::Stun | Class::Udp => Some(Proto::Udp),
            Class::Icmp | Class::Other => None,
        }
    }
}

/// Error de análisis. Todos implican descartar el paquete.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParseError {
    /// Búfer vacío.
    Empty,
    /// Versión IP distinta de 4 y 6.
    UnknownVersion(u8),
    /// El paquete es más corto que lo que declaran sus cabeceras.
    Truncated,
    /// Cabecera incoherente.
    BadHeader,
}

/// Resultado del análisis de un paquete.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PacketInfo {
    /// Familia IP.
    pub version: IpVersion,
    /// Origen.
    pub src: IpAddr,
    /// Destino.
    pub dst: IpAddr,
    /// Protocolo de transporte (tras las extensiones IPv6).
    pub protocol: u8,
    /// Desplazamiento de la cabecera de transporte dentro del paquete.
    pub l4_offset: usize,
    /// Longitud total declarada por la cabecera IP (≤ longitud del búfer).
    pub total_len: usize,
    /// Puerto de origen (TCP/UDP con cabecera presente).
    pub src_port: Option<u16>,
    /// Puerto de destino (TCP/UDP con cabecera presente).
    pub dst_port: Option<u16>,
    /// Fragmento no inicial: no contiene cabecera de transporte.
    pub fragment: bool,
    /// Clase de tráfico.
    pub class: Class,
}

impl PacketInfo {
    /// Protocolo de política (`None` = bloquear siempre).
    pub const fn proto(&self) -> Option<Proto> {
        self.class.proto()
    }

    /// `true` si el transporte es UDP.
    pub const fn is_udp(&self) -> bool {
        self.protocol == IPPROTO_UDP
    }

    /// `true` si el transporte es TCP.
    pub const fn is_tcp(&self) -> bool {
        self.protocol == IPPROTO_TCP
    }

    /// Dirección y puerto de origen, si hay puertos.
    pub fn src_socket(&self) -> Option<SocketAddr> {
        self.src_port.map(|p| SocketAddr::new(self.src, p))
    }

    /// Dirección y puerto de destino, si hay puertos.
    pub fn dst_socket(&self) -> Option<SocketAddr> {
        self.dst_port.map(|p| SocketAddr::new(self.dst, p))
    }
}

#[inline]
fn be16(b: &[u8], at: usize) -> Option<u16> {
    let s = b.get(at..at.checked_add(2)?)?;
    Some(u16::from_be_bytes([s[0], s[1]]))
}

#[inline]
fn byte(b: &[u8], at: usize) -> Option<u8> {
    b.get(at).copied()
}

/// Analiza y clasifica un paquete IP.
pub fn classify(packet: &[u8], dns: &VirtualDns) -> Result<PacketInfo, ParseError> {
    let first = *packet.first().ok_or(ParseError::Empty)?;
    match first >> 4 {
        4 => classify_v4(packet, dns),
        6 => classify_v6(packet, dns),
        v => Err(ParseError::UnknownVersion(v)),
    }
}

fn classify_v4(b: &[u8], dns: &VirtualDns) -> Result<PacketInfo, ParseError> {
    if b.len() < 20 {
        return Err(ParseError::Truncated);
    }
    let ihl = usize::from(b[0] & 0x0f) * 4;
    if ihl < 20 {
        return Err(ParseError::BadHeader);
    }
    let total = usize::from(be16(b, 2).ok_or(ParseError::Truncated)?);
    if total < ihl {
        return Err(ParseError::BadHeader);
    }
    if total > b.len() {
        return Err(ParseError::Truncated);
    }
    let frag = be16(b, 6).ok_or(ParseError::Truncated)?;
    let fragment = frag & 0x1fff != 0;
    let protocol = b[9];
    let src = IpAddr::V4(Ipv4Addr::new(b[12], b[13], b[14], b[15]));
    let dst = IpAddr::V4(Ipv4Addr::new(b[16], b[17], b[18], b[19]));
    let icmp = protocol == IPPROTO_ICMP;
    finish(
        &b[..total],
        IpVersion::V4,
        src,
        dst,
        protocol,
        ihl,
        fragment,
        icmp,
        dns,
    )
}

fn classify_v6(b: &[u8], dns: &VirtualDns) -> Result<PacketInfo, ParseError> {
    if b.len() < 40 {
        return Err(ParseError::Truncated);
    }
    let payload = usize::from(be16(b, 4).ok_or(ParseError::Truncated)?);
    let total = 40 + payload;
    if total > b.len() {
        return Err(ParseError::Truncated);
    }
    let b = &b[..total];
    let mut src = [0u8; 16];
    src.copy_from_slice(&b[8..24]);
    let mut dst = [0u8; 16];
    dst.copy_from_slice(&b[24..40]);
    let src = IpAddr::V6(Ipv6Addr::from(src));
    let dst = IpAddr::V6(Ipv6Addr::from(dst));

    let mut next = b[6];
    let mut off = 40usize;
    let mut fragment = false;
    let mut walked = 0usize;
    loop {
        match next {
            // Salto a salto, encaminamiento, opciones de destino.
            0 | 43 | 60 => {
                let nh = byte(b, off).ok_or(ParseError::Truncated)?;
                let len = (usize::from(byte(b, off + 1).ok_or(ParseError::Truncated)?) + 1) * 8;
                next = nh;
                off = off.checked_add(len).ok_or(ParseError::BadHeader)?;
            }
            // Fragmento.
            44 => {
                if off + 8 > b.len() {
                    return Err(ParseError::Truncated);
                }
                next = b[off];
                let frag_off = be16(b, off + 2).ok_or(ParseError::Truncated)? >> 3;
                fragment = frag_off != 0;
                off += 8;
            }
            // Cabecera de autenticación (longitud en unidades de 4 octetos).
            51 => {
                let nh = byte(b, off).ok_or(ParseError::Truncated)?;
                let len = (usize::from(byte(b, off + 1).ok_or(ParseError::Truncated)?) + 2) * 4;
                next = nh;
                off = off.checked_add(len).ok_or(ParseError::BadHeader)?;
            }
            _ => break,
        }
        if off > b.len() {
            return Err(ParseError::Truncated);
        }
        walked += 1;
        if walked > MAX_IPV6_EXTENSIONS {
            return Err(ParseError::BadHeader);
        }
        if fragment {
            // Sin cabecera de transporte en un fragmento no inicial.
            break;
        }
    }
    let icmp = next == IPPROTO_ICMPV6;
    finish(b, IpVersion::V6, src, dst, next, off, fragment, icmp, dns)
}

#[allow(clippy::too_many_arguments)]
fn finish(
    b: &[u8],
    version: IpVersion,
    src: IpAddr,
    dst: IpAddr,
    protocol: u8,
    l4_offset: usize,
    fragment: bool,
    icmp: bool,
    dns: &VirtualDns,
) -> Result<PacketInfo, ParseError> {
    let mut info = PacketInfo {
        version,
        src,
        dst,
        protocol,
        l4_offset,
        total_len: b.len(),
        src_port: None,
        dst_port: None,
        fragment,
        class: Class::Other,
    };
    let l4 = b.get(l4_offset..).ok_or(ParseError::Truncated)?;
    match protocol {
        IPPROTO_TCP => {
            if !fragment {
                if l4.len() < 20 {
                    return Err(ParseError::Truncated);
                }
                let data_off = usize::from(l4[12] >> 4) * 4;
                if data_off < 20 || data_off > l4.len() {
                    return Err(ParseError::BadHeader);
                }
                info.src_port = be16(l4, 0);
                info.dst_port = be16(l4, 2);
            }
            info.class = if info.dst_port == Some(DNS_PORT) && dns.contains(dst) {
                Class::Dns
            } else {
                Class::Tcp
            };
        }
        IPPROTO_UDP => {
            if !fragment {
                if l4.len() < 8 {
                    return Err(ParseError::Truncated);
                }
                let udp_len = usize::from(be16(l4, 4).ok_or(ParseError::Truncated)?);
                if udp_len < 8 || udp_len > l4.len() {
                    return Err(ParseError::BadHeader);
                }
                info.src_port = be16(l4, 0);
                info.dst_port = be16(l4, 2);
            }
            info.class = match info.dst_port {
                Some(DNS_PORT) if dns.contains(dst) => Class::Dns,
                Some(QUIC_PORT) => Class::Quic,
                Some(p) if STUN_PORTS.contains(&p) => Class::Stun,
                _ => Class::Udp,
            };
        }
        _ if icmp => info.class = Class::Icmp,
        _ => info.class = Class::Other,
    }
    Ok(info)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DNS4: Ipv4Addr = Ipv4Addr::new(10, 111, 0, 53);
    const DNS6: Ipv6Addr = Ipv6Addr::new(0xfd75, 0x6e62, 0x6f75, 0, 0, 0, 0, 0x53);

    fn vdns() -> VirtualDns {
        VirtualDns {
            v4: Some(DNS4),
            v6: Some(DNS6),
        }
    }

    fn v4(proto: u8, dst: [u8; 4], l4: &[u8]) -> Vec<u8> {
        let total = 20 + l4.len();
        let mut p = vec![
            0x45,
            0,
            (total >> 8) as u8,
            total as u8,
            0,
            1,
            0x40,
            0,
            64,
            proto,
            0,
            0,
            10,
            111,
            0,
            2,
        ];
        p.extend_from_slice(&dst);
        p.extend_from_slice(l4);
        p
    }

    fn v6(next: u8, dst: Ipv6Addr, rest: &[u8]) -> Vec<u8> {
        let mut p = vec![0x60, 0, 0, 0];
        p.extend_from_slice(&(rest.len() as u16).to_be_bytes());
        p.push(next);
        p.push(64);
        p.extend_from_slice(&Ipv6Addr::new(0xfd75, 0x6e62, 0x6f75, 0, 0, 0, 0, 2).octets());
        p.extend_from_slice(&dst.octets());
        p.extend_from_slice(rest);
        p
    }

    fn udp(sport: u16, dport: u16, payload: &[u8]) -> Vec<u8> {
        let len = (8 + payload.len()) as u16;
        let mut u = Vec::new();
        u.extend_from_slice(&sport.to_be_bytes());
        u.extend_from_slice(&dport.to_be_bytes());
        u.extend_from_slice(&len.to_be_bytes());
        u.extend_from_slice(&[0, 0]);
        u.extend_from_slice(payload);
        u
    }

    fn tcp(sport: u16, dport: u16) -> Vec<u8> {
        let mut t = Vec::new();
        t.extend_from_slice(&sport.to_be_bytes());
        t.extend_from_slice(&dport.to_be_bytes());
        t.extend_from_slice(&[0, 0, 0, 1, 0, 0, 0, 0, 0x50, 0x02, 0xff, 0xff, 0, 0, 0, 0]);
        t
    }

    #[test]
    fn tcp_v4() {
        let p = v4(6, [93, 184, 216, 34], &tcp(40000, 443));
        let i = classify(&p, &vdns()).unwrap();
        assert_eq!(i.version, IpVersion::V4);
        assert_eq!(i.class, Class::Tcp);
        assert_eq!(i.proto(), Some(Proto::Tcp));
        assert_eq!(i.src_port, Some(40000));
        assert_eq!(i.dst_port, Some(443));
        assert_eq!(i.l4_offset, 20);
        assert_eq!(i.dst_socket(), Some("93.184.216.34:443".parse().unwrap()));
    }

    #[test]
    fn dns_only_to_virtual_resolver() {
        let q = udp(5353, 53, &[0; 12]);
        let i = classify(&v4(17, DNS4.octets(), &q), &vdns()).unwrap();
        assert_eq!(i.class, Class::Dns);
        assert_eq!(i.proto(), Some(Proto::Dns));
        assert!(i.is_udp());
        // Mismo puerto hacia otro servidor: UDP genérico.
        let i = classify(&v4(17, [8, 8, 8, 8], &q), &vdns()).unwrap();
        assert_eq!(i.class, Class::Udp);
        // DNS por TCP al resolvedor virtual.
        let i = classify(&v4(6, DNS4.octets(), &tcp(1000, 53)), &vdns()).unwrap();
        assert_eq!(i.class, Class::Dns);
        assert!(i.is_tcp());
        // IPv6.
        let i = classify(&v6(17, DNS6, &q), &vdns()).unwrap();
        assert_eq!(i.class, Class::Dns);
        // Sin resolvedor virtual configurado nunca es DNS.
        let i = classify(&v4(17, DNS4.octets(), &q), &VirtualDns::default()).unwrap();
        assert_eq!(i.class, Class::Udp);
    }

    #[test]
    fn quic_stun_and_udp() {
        let i = classify(&v4(17, [1, 1, 1, 1], &udp(1, 443, b"q")), &vdns()).unwrap();
        assert_eq!(i.class, Class::Quic);
        assert_eq!(i.proto(), Some(Proto::Udp));
        for port in STUN_PORTS {
            let i = classify(&v4(17, [1, 1, 1, 1], &udp(1, port, b"")), &vdns()).unwrap();
            assert_eq!(i.class, Class::Stun);
        }
        let i = classify(&v4(17, [1, 1, 1, 1], &udp(1, 9999, b"")), &vdns()).unwrap();
        assert_eq!(i.class, Class::Udp);
        let i = classify(
            &v6(17, "2001:db8::1".parse().unwrap(), &udp(1, 443, b"")),
            &vdns(),
        )
        .unwrap();
        assert_eq!(i.class, Class::Quic);
    }

    #[test]
    fn icmp_and_other() {
        let i = classify(&v4(1, [1, 1, 1, 1], &[8, 0, 0, 0, 0, 0, 0, 0]), &vdns()).unwrap();
        assert_eq!(i.class, Class::Icmp);
        assert_eq!(i.proto(), None);
        let i = classify(
            &v6(58, "2001:db8::1".parse().unwrap(), &[128, 0, 0, 0]),
            &vdns(),
        )
        .unwrap();
        assert_eq!(i.class, Class::Icmp);
        // GRE (47): siempre bloqueado.
        let i = classify(&v4(47, [1, 1, 1, 1], &[0; 4]), &vdns()).unwrap();
        assert_eq!(i.class, Class::Other);
        assert_eq!(i.proto(), None);
        // ICMPv4 dentro de IPv6 no es ICMPv6.
        let i = classify(&v6(1, "2001:db8::1".parse().unwrap(), &[0; 8]), &vdns()).unwrap();
        assert_eq!(i.class, Class::Other);
    }

    #[test]
    fn ipv6_extension_headers_are_walked() {
        // Salto a salto (8 octetos) + opciones de destino (16 octetos) + UDP.
        let mut rest = vec![60, 0, 1, 4, 0, 0, 0, 0];
        rest.extend_from_slice(&[17, 1, 1, 4, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        rest.extend_from_slice(&udp(7, 53, b""));
        let i = classify(&v6(0, DNS6, &rest), &vdns()).unwrap();
        assert_eq!(i.protocol, 17);
        assert_eq!(i.l4_offset, 40 + 24);
        assert_eq!(i.class, Class::Dns);
    }

    #[test]
    fn fragments() {
        // IPv4, fragmento no inicial de UDP: sin puertos, sigue siendo UDP.
        let mut p = v4(17, DNS4.octets(), &[0; 16]);
        p[6] = 0x00;
        p[7] = 0x10;
        let i = classify(&p, &vdns()).unwrap();
        assert!(i.fragment);
        assert_eq!(i.dst_port, None);
        assert_eq!(i.class, Class::Udp);
        // IPv6 con cabecera de fragmento, desplazamiento 8.
        let mut rest = vec![6, 0, 0, 0x40, 0, 0, 0, 1];
        rest.extend_from_slice(&[0; 16]);
        let i = classify(&v6(44, "2001:db8::1".parse().unwrap(), &rest), &vdns()).unwrap();
        assert!(i.fragment);
        assert_eq!(i.class, Class::Tcp);
        assert_eq!(i.dst_port, None);
        // IPv6, fragmento inicial: se leen los puertos.
        let mut rest = vec![17, 0, 0, 0x01, 0, 0, 0, 1];
        rest.extend_from_slice(&udp(1, 443, b""));
        let i = classify(&v6(44, "2001:db8::1".parse().unwrap(), &rest), &vdns()).unwrap();
        assert!(!i.fragment);
        assert_eq!(i.class, Class::Quic);
    }

    #[test]
    fn malformed_inputs_are_errors() {
        let d = vdns();
        assert_eq!(classify(&[], &d), Err(ParseError::Empty));
        assert_eq!(classify(&[0x50], &d), Err(ParseError::UnknownVersion(5)));
        assert_eq!(classify(&[0x45; 10], &d), Err(ParseError::Truncated));
        // IHL < 5.
        let mut p = v4(6, [1, 1, 1, 1], &tcp(1, 2));
        p[0] = 0x44;
        assert_eq!(classify(&p, &d), Err(ParseError::BadHeader));
        // Longitud total mayor que el búfer.
        let mut p = v4(6, [1, 1, 1, 1], &tcp(1, 2));
        p[3] = p[3].wrapping_add(10);
        assert_eq!(classify(&p, &d), Err(ParseError::Truncated));
        // Longitud total menor que la cabecera.
        let mut p = v4(6, [1, 1, 1, 1], &tcp(1, 2));
        p[2] = 0;
        p[3] = 10;
        assert_eq!(classify(&p, &d), Err(ParseError::BadHeader));
        // TCP truncado.
        let p = v4(6, [1, 1, 1, 1], &[0; 10]);
        assert_eq!(classify(&p, &d), Err(ParseError::Truncated));
        // Desplazamiento de datos TCP inválido.
        let mut t = tcp(1, 2);
        t[12] = 0x10;
        assert_eq!(
            classify(&v4(6, [1, 1, 1, 1], &t), &d),
            Err(ParseError::BadHeader)
        );
        // Longitud UDP incoherente.
        let mut u = udp(1, 2, b"abc");
        u[5] = 200;
        assert_eq!(
            classify(&v4(17, [1, 1, 1, 1], &u), &d),
            Err(ParseError::BadHeader)
        );
        // IPv6 corto y con longitud de carga excesiva.
        assert_eq!(classify(&[0x60; 39], &d), Err(ParseError::Truncated));
        let mut p = v6(17, DNS6, &udp(1, 53, b""));
        p[5] = 0xff;
        assert_eq!(classify(&p, &d), Err(ParseError::Truncated));
        // Extensión IPv6 que sale del paquete.
        let p = v6(0, DNS6, &[17, 200, 0, 0, 0, 0, 0, 0]);
        assert_eq!(classify(&p, &d), Err(ParseError::Truncated));
    }

    #[test]
    fn too_many_ipv6_extensions() {
        let mut rest = Vec::new();
        for _ in 0..12 {
            rest.extend_from_slice(&[60, 0, 0, 0, 0, 0, 0, 0]);
        }
        rest.extend_from_slice(&udp(1, 2, b""));
        assert_eq!(
            classify(&v6(60, DNS6, &rest), &vdns()),
            Err(ParseError::BadHeader)
        );
    }

    #[test]
    fn trailing_bytes_beyond_total_length_are_ignored() {
        let mut p = v4(17, DNS4.octets(), &udp(1, 53, b""));
        p.extend_from_slice(&[0xAA; 32]);
        let i = classify(&p, &vdns()).unwrap();
        assert_eq!(i.total_len, 28);
        assert_eq!(i.class, Class::Dns);
    }

    /// Prueba de humo sin dependencias: millones de entradas pseudoaleatorias
    /// y mutaciones de paquetes válidos nunca provocan pánico.
    #[test]
    fn never_panics_on_arbitrary_bytes() {
        let mut x: u64 = 0x2545_F491_4F6C_DD1D;
        let mut next = move || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x
        };
        let d = vdns();
        let seeds = [
            v4(6, [1, 2, 3, 4], &tcp(1, 2)),
            v4(17, DNS4.octets(), &udp(1, 53, b"xyz")),
            v6(17, DNS6, &udp(1, 53, b"")),
            v6(0, DNS6, &[44, 0, 0, 0, 0, 0, 0, 0, 6, 0, 0, 1, 0, 0, 0, 0]),
        ];
        for round in 0..200_000u32 {
            let mut buf = if round % 2 == 0 {
                seeds[(round as usize / 2) % seeds.len()].clone()
            } else {
                let len = (next() % 96) as usize;
                (0..len).map(|_| next() as u8).collect()
            };
            if !buf.is_empty() {
                for _ in 0..(next() % 4) {
                    let i = (next() as usize) % buf.len();
                    buf[i] = next() as u8;
                }
                if next() % 3 == 0 {
                    let keep = (next() as usize) % (buf.len() + 1);
                    buf.truncate(keep);
                }
            }
            if let Ok(info) = classify(&buf, &d) {
                assert!(info.total_len <= buf.len());
                assert!(info.l4_offset <= info.total_len);
            }
        }
    }
}
