//! Construcción y reescritura de cabeceras IPv4/IPv6/UDP/TCP.
//!
//! Se usa para las respuestas del DNS virtual, la sonda DNS de WireGuard y
//! la traducción de direcciones TUN ⇄ WireGuard. Las sumas de verificación
//! se ajustan de forma incremental (RFC 1624), lo que también vale para
//! fragmentos.

use std::net::{IpAddr, SocketAddr};

use unbound_policy::packet::{
    classify, IpVersion, PacketInfo, VirtualDns, IPPROTO_TCP, IPPROTO_UDP,
};

/// Suma de complemento a uno (sin invertir) de `data`, partiendo de `acc`.
fn sum(data: &[u8], mut acc: u32) -> u32 {
    let (pairs, rest) = data.as_chunks::<2>();
    for c in pairs {
        acc = acc.wrapping_add(u32::from(u16::from_be_bytes(*c)));
    }
    if let [last] = rest {
        acc = acc.wrapping_add(u32::from(*last) << 8);
    }
    acc
}

fn fold(mut acc: u32) -> u16 {
    while acc > 0xffff {
        acc = (acc & 0xffff) + (acc >> 16);
    }
    acc as u16
}

/// Suma de verificación de Internet de `data`.
pub fn checksum(data: &[u8]) -> u16 {
    !fold(sum(data, 0))
}

/// Ajuste incremental: `csum` era válida con `old` y ahora el campo vale
/// `new` (misma longitud, par).
pub fn adjust(csum: u16, old: &[u8], new: &[u8]) -> u16 {
    debug_assert_eq!(old.len(), new.len());
    // HC' = ~(~HC + ~m + m')
    let mut acc = u32::from(!csum);
    for (o, n) in old.as_chunks::<2>().0.iter().zip(new.as_chunks::<2>().0) {
        acc = acc.wrapping_add(u32::from(!u16::from_be_bytes(*o)));
        acc = acc.wrapping_add(u32::from(u16::from_be_bytes(*n)));
    }
    !fold(acc)
}

fn pseudo_sum(src: IpAddr, dst: IpAddr, proto: u8, len: usize) -> u32 {
    let mut acc = 0u32;
    match (src, dst) {
        (IpAddr::V4(s), IpAddr::V4(d)) => {
            acc = sum(&s.octets(), acc);
            acc = sum(&d.octets(), acc);
            acc = acc.wrapping_add(u32::from(proto));
            acc = acc.wrapping_add(len as u32);
        }
        (IpAddr::V6(s), IpAddr::V6(d)) => {
            acc = sum(&s.octets(), acc);
            acc = sum(&d.octets(), acc);
            acc = acc.wrapping_add(len as u32 >> 16);
            acc = acc.wrapping_add(len as u32 & 0xffff);
            acc = acc.wrapping_add(u32::from(proto));
        }
        _ => {}
    }
    acc
}

/// Construye un datagrama UDP completo (IPv4 o IPv6) con sumas válidas.
///
/// Devuelve `None` si las familias no coinciden o la carga es demasiado
/// grande.
pub fn build_udp(src: SocketAddr, dst: SocketAddr, payload: &[u8]) -> Option<Vec<u8>> {
    let udp_len = 8 + payload.len();
    let mut udp = Vec::with_capacity(udp_len);
    udp.extend_from_slice(&src.port().to_be_bytes());
    udp.extend_from_slice(&dst.port().to_be_bytes());
    udp.extend_from_slice(&u16::try_from(udp_len).ok()?.to_be_bytes());
    udp.extend_from_slice(&[0, 0]);
    udp.extend_from_slice(payload);
    let mut c = !fold(sum(
        &udp,
        pseudo_sum(src.ip(), dst.ip(), IPPROTO_UDP, udp_len),
    ));
    if c == 0 {
        c = 0xffff;
    }
    udp[6..8].copy_from_slice(&c.to_be_bytes());

    match (src.ip(), dst.ip()) {
        (IpAddr::V4(s), IpAddr::V4(d)) => {
            let total = u16::try_from(20 + udp_len).ok()?;
            let mut p = Vec::with_capacity(total as usize);
            p.extend_from_slice(&[0x45, 0]);
            p.extend_from_slice(&total.to_be_bytes());
            p.extend_from_slice(&[0, 0, 0x40, 0, 64, IPPROTO_UDP, 0, 0]);
            p.extend_from_slice(&s.octets());
            p.extend_from_slice(&d.octets());
            let hc = checksum(&p[..20]);
            p[10..12].copy_from_slice(&hc.to_be_bytes());
            p.extend_from_slice(&udp);
            Some(p)
        }
        (IpAddr::V6(s), IpAddr::V6(d)) => {
            let mut p = Vec::with_capacity(40 + udp_len);
            p.extend_from_slice(&[0x60, 0, 0, 0]);
            p.extend_from_slice(&u16::try_from(udp_len).ok()?.to_be_bytes());
            p.extend_from_slice(&[IPPROTO_UDP, 64]);
            p.extend_from_slice(&s.octets());
            p.extend_from_slice(&d.octets());
            p.extend_from_slice(&udp);
            Some(p)
        }
        _ => None,
    }
}

/// Datagrama UDP analizado.
pub struct UdpView<'a> {
    /// Origen.
    pub src: SocketAddr,
    /// Destino.
    pub dst: SocketAddr,
    /// Carga.
    pub payload: &'a [u8],
}

/// Extrae origen, destino y carga de un datagrama UDP no fragmentado.
pub fn parse_udp(packet: &[u8]) -> Option<UdpView<'_>> {
    let info = classify(packet, &VirtualDns::default()).ok()?;
    if info.protocol != IPPROTO_UDP || info.fragment {
        return None;
    }
    let l4 = packet.get(info.l4_offset..info.total_len)?;
    let len = usize::from(u16::from_be_bytes([*l4.get(4)?, *l4.get(5)?]));
    let payload = l4.get(8..len)?;
    Some(UdpView {
        src: info.src_socket()?,
        dst: info.dst_socket()?,
        payload,
    })
}

/// Offset de la suma de verificación de transporte, si se puede ajustar.
fn l4_checksum_offset(packet: &[u8], info: &PacketInfo) -> Option<usize> {
    if info.fragment {
        return None;
    }
    let off = match info.protocol {
        IPPROTO_TCP => info.l4_offset + 16,
        IPPROTO_UDP => info.l4_offset + 6,
        _ => return None,
    };
    (off + 2 <= packet.len()).then_some(off)
}

fn rewrite_addr(packet: &mut [u8], info: &PacketInfo, new: IpAddr, is_src: bool) -> bool {
    let (field, old): (std::ops::Range<usize>, Vec<u8>) = match (info.version, new) {
        (IpVersion::V4, IpAddr::V4(_)) => {
            let r = if is_src { 12..16 } else { 16..20 };
            let old = packet[r.clone()].to_vec();
            (r, old)
        }
        (IpVersion::V6, IpAddr::V6(_)) => {
            let r = if is_src { 8..24 } else { 24..40 };
            let old = packet[r.clone()].to_vec();
            (r, old)
        }
        _ => return false,
    };
    let new_bytes: Vec<u8> = match new {
        IpAddr::V4(a) => a.octets().to_vec(),
        IpAddr::V6(a) => a.octets().to_vec(),
    };
    if old == new_bytes {
        return true;
    }
    packet[field].copy_from_slice(&new_bytes);
    if info.version == IpVersion::V4 {
        let hc = u16::from_be_bytes([packet[10], packet[11]]);
        let hc = adjust(hc, &old, &new_bytes);
        packet[10..12].copy_from_slice(&hc.to_be_bytes());
    }
    if let Some(off) = l4_checksum_offset(packet, info) {
        let c = u16::from_be_bytes([packet[off], packet[off + 1]]);
        // UDP/IPv4 con suma 0 = sin suma: se deja igual.
        if !(info.protocol == IPPROTO_UDP && info.version == IpVersion::V4 && c == 0) {
            let mut c = adjust(c, &old, &new_bytes);
            if info.protocol == IPPROTO_UDP && c == 0 {
                c = 0xffff;
            }
            packet[off..off + 2].copy_from_slice(&c.to_be_bytes());
        }
    }
    true
}

/// Sustituye la dirección de origen y ajusta las sumas de verificación.
pub fn rewrite_src(packet: &mut [u8], info: &PacketInfo, new: IpAddr) -> bool {
    rewrite_addr(packet, info, new, true)
}

/// Sustituye la dirección de destino y ajusta las sumas de verificación.
pub fn rewrite_dst(packet: &mut [u8], info: &PacketInfo, new: IpAddr) -> bool {
    rewrite_addr(packet, info, new, false)
}

/// `true` si la suma de transporte TCP/UDP del paquete es válida (pruebas).
pub fn l4_checksum_ok(packet: &[u8]) -> bool {
    let Ok(info) = classify(packet, &VirtualDns::default()) else {
        return false;
    };
    let Some(l4) = packet.get(info.l4_offset..info.total_len) else {
        return false;
    };
    if info.protocol == IPPROTO_UDP
        && info.version == IpVersion::V4
        && l4.get(6..8) == Some(&[0, 0])
    {
        return true;
    }
    let acc = sum(l4, pseudo_sum(info.src, info.dst, info.protocol, l4.len()));
    fold(acc) == 0xffff
}

/// `true` si la cabecera IPv4 tiene una suma válida (pruebas).
pub fn ipv4_header_ok(packet: &[u8]) -> bool {
    let ihl = usize::from(packet.first().map(|b| b & 0x0f).unwrap_or(0)) * 4;
    packet.len() >= ihl && ihl >= 20 && fold(sum(&packet[..ihl], 0)) == 0xffff
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv4Addr;

    #[test]
    fn build_and_parse_udp_v4_v6() {
        for (s, d) in [
            ("10.66.0.2:40000", "10.66.0.1:53"),
            ("[fd00::2]:40000", "[fd00::1]:53"),
        ] {
            let src: SocketAddr = s.parse().unwrap();
            let dst: SocketAddr = d.parse().unwrap();
            let p = build_udp(src, dst, b"hola mundo").unwrap();
            assert!(l4_checksum_ok(&p));
            if src.is_ipv4() {
                assert!(ipv4_header_ok(&p));
            }
            let v = parse_udp(&p).unwrap();
            assert_eq!(v.src, src);
            assert_eq!(v.dst, dst);
            assert_eq!(v.payload, b"hola mundo");
        }
        assert!(build_udp(
            "1.2.3.4:1".parse().unwrap(),
            "[::1]:1".parse().unwrap(),
            b""
        )
        .is_none());
    }

    #[test]
    fn rewrite_keeps_checksums_valid() {
        let src: SocketAddr = "10.111.0.2:5000".parse().unwrap();
        let dst: SocketAddr = "10.111.0.53:53".parse().unwrap();
        let mut p = build_udp(src, dst, b"abc").unwrap();
        let info = classify(&p, &VirtualDns::default()).unwrap();
        assert!(rewrite_src(&mut p, &info, "10.66.0.2".parse().unwrap()));
        assert!(rewrite_dst(&mut p, &info, "10.66.0.1".parse().unwrap()));
        assert!(ipv4_header_ok(&p));
        assert!(l4_checksum_ok(&p));
        let v = parse_udp(&p).unwrap();
        assert_eq!(v.src, "10.66.0.2:5000".parse().unwrap());
        assert_eq!(v.dst, "10.66.0.1:53".parse().unwrap());

        let mut p6 = build_udp(
            "[fd75:6e62:6f75::2]:7".parse().unwrap(),
            "[2001:db8::1]:443".parse().unwrap(),
            b"x",
        )
        .unwrap();
        let info = classify(&p6, &VirtualDns::default()).unwrap();
        assert!(rewrite_src(&mut p6, &info, "fd00:66::2".parse().unwrap()));
        assert!(l4_checksum_ok(&p6));
        // Familia distinta: no se toca.
        assert!(!rewrite_src(&mut p6, &info, "10.0.0.1".parse().unwrap()));
    }

    #[test]
    fn rewrite_tcp_checksum() {
        // Segmento TCP SYN con suma calculada a mano.
        let src: Ipv4Addr = "10.111.0.2".parse().unwrap();
        let dst: Ipv4Addr = "93.184.216.34".parse().unwrap();
        let mut tcp = vec![
            0x9c, 0x40, 0x01, 0xbb, 0, 0, 0, 1, 0, 0, 0, 0, 0x50, 0x02, 0xff, 0xff, 0, 0, 0, 0,
        ];
        let c = !fold(sum(
            &tcp,
            pseudo_sum(src.into(), dst.into(), IPPROTO_TCP, tcp.len()),
        ));
        tcp[16..18].copy_from_slice(&c.to_be_bytes());
        let mut p = vec![0x45, 0, 0, 40, 0, 0, 0x40, 0, 64, 6, 0, 0];
        p.extend_from_slice(&src.octets());
        p.extend_from_slice(&dst.octets());
        let hc = checksum(&p);
        p[10..12].copy_from_slice(&hc.to_be_bytes());
        p.extend_from_slice(&tcp);
        assert!(l4_checksum_ok(&p));
        let info = classify(&p, &VirtualDns::default()).unwrap();
        rewrite_src(&mut p, &info, "10.66.0.2".parse().unwrap());
        assert!(ipv4_header_ok(&p));
        assert!(l4_checksum_ok(&p));
    }

    #[test]
    fn checksum_known_vector() {
        // Ejemplo de RFC 1071: 0x0001 f203 f4f5 f6f7 → suma 0xddf2.
        let data = [0x00, 0x01, 0xf2, 0x03, 0xf4, 0xf5, 0xf6, 0xf7];
        assert_eq!(fold(sum(&data, 0)), 0xddf2);
        assert_eq!(checksum(&data), !0xddf2);
    }
}
