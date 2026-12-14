//! Dueño (UID) de una conexión en Android 8–9: puerto de
//! `core/ProcNetOwner.java`.
//!
//! Esas versiones no tienen `ConnectivityManager.getConnectionOwnerUid`
//! (API 29), pero las apps todavía pueden leer `/proc/net/{tcp,tcp6,udp,udp6}`.
//! Formato de cada línea: `sl local rem st tx:rx tr:when retrnsmt uid ...`,
//! con direcciones en hexadecimal por palabras de 32 bits en el orden de bytes
//! del núcleo (little-endian en todos los Android: ARM y x86) y puertos en
//! hexadecimal normal. Los sockets de doble pila aparecen en tcp6 con la
//! dirección IPv4 mapeada (`::ffff:a.b.c.d`).
//!
//! El análisis reproduce el de Java sobre UTF-16 (`trim`, `split("\\s+")`,
//! `Integer.parseInt`, `Long.parseLong` con sus signos y dígitos Unicode), así
//! que cualquier línea, por rara que sea, se acepta o se descarta igual.

use std::fs::File;
use std::io::Read;
use std::path::Path;

use crate::jlang::{
    decode_utf8, index_of, parse_int, parse_long, split_whitespace_regex, trim, Lines,
};

/// Campo del UID en cada línea.
pub const UID_FIELD: usize = 7;

/// Protocolo IP de TCP.
pub const PROTO_TCP: i32 = 6;
/// Protocolo IP de UDP.
pub const PROTO_UDP: i32 = 17;

/// Dirección de 4 octetos como IPv4 mapeada en 16; cualquier otra, tal cual
/// (`ProcNetOwner.mapped`).
pub fn mapped(address: &[u8]) -> Vec<u8> {
    if address.len() == 4 {
        let mut m = vec![0u8; 16];
        m[10] = 0xff;
        m[11] = 0xff;
        m[12..].copy_from_slice(address);
        m
    } else {
        address.to_vec()
    }
}

/// `"0100007F:1F90"` → 16 octetos (IPv4 como `::ffff:a.b.c.d`). `None`
/// equivale a la `IllegalArgumentException` de Java.
pub fn address(field: &[u16]) -> Option<Vec<u8>> {
    let colon = index_of(field, u16::from(b':'))?;
    let hex = &field[..colon];
    if hex.len() != 8 && hex.len() != 32 {
        return None;
    }
    let mut raw = vec![0u8; hex.len() / 2];
    for w in 0..hex.len() / 8 {
        let word = parse_long(&hex[w * 8..w * 8 + 8], 16)?;
        for b in 0..4 {
            raw[w * 4 + b] = ((word as u64) >> (8 * b)) as u8;
        }
    }
    Some(if raw.len() == 4 { mapped(&raw) } else { raw })
}

/// Puerto de `"0100007F:1F90"` (`Integer.parseInt(..., 16)` de lo que sigue
/// a los primeros dos puntos). `None` equivale a `IllegalArgumentException`.
pub fn port(field: &[u16]) -> Option<i32> {
    let colon = index_of(field, u16::from(b':'))?;
    parse_int(&field[colon + 1..], 16)
}

/// 0.0.0.0 mapeada (`::ffff:0.0.0.0`) o `::` (todo ceros).
fn is_any(a: &[u8]) -> bool {
    a.iter()
        .enumerate()
        .all(|(i, &b)| b == 0 || i == 10 || i == 11)
}

/// Busca la conexión en el contenido de un fichero (la primera línea es la
/// cabecera). En UDP también vale un socket sin conectar (remoto 0.0.0.0:0)
/// ligado a ese puerto local. Devuelve el UID o -1.
pub fn find(
    text: &[u16],
    local: &[u8],
    local_port: i32,
    remote: &[u8],
    remote_port: i32,
    allow_unconnected: bool,
) -> i32 {
    let mut lines = Lines::new(text);
    let _header = lines.next();
    let mut unconnected = -1;
    for line in lines {
        let f = split_whitespace_regex(trim(line));
        if f.len() <= UID_FIELD {
            continue;
        }
        // Cualquier campo ilegible descarta la línea, como el catch de Java.
        let Some(lp) = port(f[1]) else { continue };
        if lp != local_port {
            continue;
        }
        let (Some(la), Some(ra), Some(rp), Some(uid)) = (
            address(f[1]),
            address(f[2]),
            port(f[2]),
            parse_int(f[UID_FIELD], 10),
        ) else {
            continue;
        };
        if la == local && ra == remote && rp == remote_port {
            return uid;
        }
        if allow_unconnected && rp == 0 && is_any(&ra) && (is_any(&la) || la == local) {
            unconnected = uid;
        }
    }
    unconnected
}

/// UID dueño de la conexión, o -1 si no aparece o no se puede leer.
///
/// `root` es la raíz del sistema de ficheros (`/` en el teléfono; un
/// directorio temporal en las pruebas). `local` y `remote` son las direcciones
/// en crudo (4 octetos para IPv4, 16 para IPv6): una dirección IPv4 se busca
/// en `tcp`/`udp` y después en `tcp6`/`udp6`.
///
/// Diferencia conocida con Java: si un fichero da un error de lectura a mitad,
/// aquí se descarta entero; Java habría devuelto una coincidencia exacta de
/// las líneas leídas antes del error. En `/proc/net` no ocurre.
pub fn lookup(
    root: &Path,
    ip_protocol: i32,
    local: &[u8],
    local_port: i32,
    remote: &[u8],
    remote_port: i32,
) -> i32 {
    let base = match ip_protocol {
        PROTO_TCP => "proc/net/tcp",
        PROTO_UDP => "proc/net/udp",
        _ => return -1,
    };
    let l = mapped(local);
    let r = mapped(remote);
    let v6 = format!("{base}6");
    let files: &[&str] = if local.len() == 4 {
        &[base, &v6]
    } else {
        &[&v6]
    };
    for f in files {
        let Some(text) = read_text(&root.join(f)) else {
            continue;
        };
        let uid = find(
            &text,
            &l,
            local_port,
            &r,
            remote_port,
            ip_protocol == PROTO_UDP,
        );
        if uid >= 0 {
            return uid;
        }
    }
    -1
}

/// Contenido del fichero decodificado como lo haría `FileReader` (UTF-8 con
/// sustitución). `None` si no existe o no se puede leer.
fn read_text(path: &Path) -> Option<Vec<u16>> {
    let mut bytes = Vec::new();
    File::open(path).ok()?.read_to_end(&mut bytes).ok()?;
    Some(decode_utf8(&bytes))
}

#[cfg(test)]
mod tests {
    //! Casos de `ProcNetOwnerTest.java` y algunos más.
    use super::*;
    use crate::jlang::utf16;

    const HEADER: &str =
        "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n";

    fn v4(a: [u8; 4]) -> Vec<u8> {
        mapped(&a)
    }

    fn v6(s: &str) -> Vec<u8> {
        s.parse::<std::net::Ipv6Addr>().unwrap().octets().to_vec()
    }

    fn find_in(body: &str, local: &[u8], lport: i32, remote: &[u8], rport: i32, udp: bool) -> i32 {
        find(
            &utf16(&format!("{HEADER}{body}")),
            local,
            lport,
            remote,
            rport,
            udp,
        )
    }

    #[test]
    fn decodes_little_endian_ipv4_and_port() {
        assert_eq!(address(&utf16("0100007F:1F90")), Some(v4([127, 0, 0, 1])));
        assert_eq!(port(&utf16("0100007F:1F90")), Some(8080));
    }

    #[test]
    fn finds_ipv4_connection_from_tun_address() {
        let body = "   0: 0100007F:1F90 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000 0 1 1\n\
                    \x20  1: 02006F0A:9C40 05806F0A:01BB 02 00000000:00000000 00:00000000 00000000 10057 0 2 1\n";
        let l = v4([10, 111, 0, 2]);
        let r = v4([10, 111, 128, 5]);
        assert_eq!(find_in(body, &l, 40000, &r, 443, false), 10057);
        assert_eq!(find_in(body, &l, 40001, &r, 443, false), -1);
        assert_eq!(find_in(body, &l, 40000, &r, 80, false), -1);
    }

    #[test]
    fn finds_dual_stack_socket_in_tcp6() {
        let body =
            "   0: 0000000000000000FFFF000002006F0A:9C40 0000000000000000FFFF000022D8B85D:01BB \
                    01 00000000:00000000 00:00000000 00000000 10061 0 3 1\n";
        assert_eq!(
            find_in(
                body,
                &v4([10, 111, 0, 2]),
                40000,
                &v4([93, 184, 216, 34]),
                443,
                false
            ),
            10061
        );
    }

    #[test]
    fn finds_ipv6_connection() {
        let body =
            "   0: 626E75FD0000756F0000000002000000:C350 B80D0120000000000000000001000000:01BB \
                    01 00000000:00000000 00:00000000 00000000 10070 0 4 1\n";
        assert_eq!(
            find_in(
                body,
                &v6("fd75:6e62:6f75::2"),
                50000,
                &v6("2001:db8::1"),
                443,
                false
            ),
            10070
        );
    }

    #[test]
    fn udp_falls_back_to_unconnected_socket() {
        let body = "   0: 00000000:D431 00000000:0000 07 00000000:00000000 00:00000000 00000000 10080 0 5 1\n";
        let l = v4([10, 111, 0, 2]);
        let r = v4([10, 111, 0, 53]);
        assert_eq!(find_in(body, &l, 54321, &r, 53, true), 10080);
        assert_eq!(find_in(body, &l, 54321, &r, 53, false), -1);
    }

    #[test]
    fn ignores_malformed_lines() {
        let body = "basura\n   0: ZZZ:1 00000000:0000 0A 0 0 0 10000\n";
        assert_eq!(
            find_in(
                body,
                &v4([10, 111, 0, 2]),
                1,
                &v4([10, 111, 0, 3]),
                2,
                false
            ),
            -1
        );
    }

    #[test]
    fn java_number_quirks_are_kept() {
        // Signos y dígitos de ancho completo valen, como en Long/Integer.parseInt.
        assert_eq!(
            address(&utf16("-0000001:0")),
            Some(v4([255, 255, 255, 255]))
        );
        assert_eq!(port(&utf16("x:+\u{FF11}0")), Some(16));
        assert_eq!(port(&utf16("x:1:2")), None);
        assert_eq!(address(&utf16("0100007F")), None);
        // UID negativo: find lo devuelve tal cual; lookup lo ignora.
        let body = "0: 0100007F:0001 0100007F:0002 01 0 0 0 -5 0\n";
        assert_eq!(
            find_in(body, &v4([127, 0, 0, 1]), 1, &v4([127, 0, 0, 1]), 2, false),
            -5
        );
    }

    #[test]
    fn lookup_reads_both_files_for_ipv4() {
        let dir = std::env::temp_dir().join(format!("unbound-procnet-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("proc/net")).unwrap();
        std::fs::write(dir.join("proc/net/tcp"), HEADER).unwrap();
        std::fs::write(
            dir.join("proc/net/tcp6"),
            format!(
                "{HEADER}   0: 0000000000000000FFFF000002006F0A:9C40 0000000000000000FFFF000022D8B85D:01BB \
                 01 00000000:00000000 00:00000000 00000000 10061 0 3 1\n"
            ),
        )
        .unwrap();
        assert_eq!(
            lookup(&dir, 6, &[10, 111, 0, 2], 40000, &[93, 184, 216, 34], 443),
            10061
        );
        assert_eq!(
            lookup(&dir, 17, &[10, 111, 0, 2], 40000, &[93, 184, 216, 34], 443),
            -1
        );
        assert_eq!(
            lookup(&dir, 1, &[10, 111, 0, 2], 40000, &[93, 184, 216, 34], 443),
            -1
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
