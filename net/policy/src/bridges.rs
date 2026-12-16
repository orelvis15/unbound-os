//! Puentes de Tor: qué líneas se aceptan de la persona y cuándo puede salir
//! Tor sin ellos. Mismo comportamiento que `core/BridgeRules.java` (el
//! oráculo, docs/RUST-NATIVO.md).
//!
//! La regla que importa es [`plan`]: quien usó puentes puede necesitar que no
//! se vea que usa Tor, así que solo la propia persona puede volver a Tor
//! directo. Si los puentes no se pueden leer (teléfono sin desbloquear), han
//! caducado con su paquete o ya no están, el túnel se queda bloqueado.

use std::net::{Ipv4Addr, Ipv6Addr};

/// Líneas aceptadas sin problemas.
pub const REASON_OK: i32 = 0;
/// No hay ninguna línea con contenido.
pub const REASON_EMPTY: i32 = 1;
/// Texto o línea demasiado largos.
pub const REASON_TOO_LONG: i32 = 2;
/// Más de [`MAX_BRIDGES`] puentes distintos.
pub const REASON_TOO_MANY: i32 = 3;
/// La línea no es la de un puente.
pub const REASON_FORMAT: i32 = 4;
/// Transporte conocido que el motor no ejecuta (snowflake, meek…).
pub const REASON_UNSUPPORTED: i32 = 5;
/// Falta `IP:puerto` o no es válido.
pub const REASON_ADDRESS: i32 = 6;
/// Falta la huella de 40 cifras hexadecimales o no es válida.
pub const REASON_FINGERPRINT: i32 = 7;
/// Falta `cert=` de obfs4 o está cortado; en webtunnel, la huella del
/// certificado del sitio no es válida.
pub const REASON_CERT: i32 = 8;
/// Sobra un argumento, está repetido o no es válido.
pub const REASON_ARGUMENT: i32 = 9;
// 10 es del servicio: no se pudo guardar (`IUnboundTunnel.BRIDGE_STORAGE`).
/// Falta `url=https://…` de webtunnel o no es válida.
pub const REASON_URL: i32 = 11;

/// Puentes distintos que se guardan como mucho (el límite del motor).
pub const MAX_BRIDGES: usize = 64;
/// Unidades UTF-16 de todo el texto.
pub const MAX_TEXT: usize = 32 * 1024;
/// Unidades UTF-16 de una línea (el límite del motor).
pub const MAX_LINE: usize = 2048;
/// Caracteres del certificado obfs4: 52 octetos en base64 sin relleno.
const CERT_CHARS: usize = 70;

const UNSUPPORTED: [&str; 9] = [
    "snowflake",
    "meek",
    "meek_lite",
    "conjure",
    "dnstt",
    "obfs2",
    "obfs3",
    "scramblesuit",
    "fte",
];

/// Por qué no se aceptó el texto.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rejected {
    /// `REASON_*`.
    pub reason: i32,
    /// Línea del texto, desde 1; 0 si es el texto entero.
    pub line: i32,
}

/// Espacios que aparecen al copiar de una web o de un correo.
fn is_separator(c: u16) -> bool {
    matches!(
        c,
        0x20 | 0x09 | 0x0b | 0x0c | 0xa0 | 0x200b | 0x2060 | 0xfeff
    )
}

fn ascii(token: &[u16]) -> Option<String> {
    token
        .iter()
        .map(|c| u8::try_from(*c).ok().filter(u8::is_ascii).map(char::from))
        .collect()
}

/// `IPv4:puerto` o `[IPv6]:puerto`, sin ámbito (`%`) y con el puerto sin ceros
/// delante.
fn is_endpoint(token: &str) -> bool {
    let Some((host, port)) = token.rsplit_once(':') else {
        return false;
    };
    if !is_port(port) {
        return false;
    }
    match host.strip_prefix('[').and_then(|h| h.strip_suffix(']')) {
        Some(v6) => v6.parse::<Ipv6Addr>().is_ok(),
        None => host.parse::<Ipv4Addr>().is_ok(),
    }
}

fn is_port(port: &str) -> bool {
    (1..=5).contains(&port.len())
        && port.bytes().all(|c| c.is_ascii_digit())
        && !port.starts_with('0')
        && port.parse::<u16>().is_ok()
}

/// Nombre de DNS con al menos un punto. La última etiqueta empieza por letra,
/// como todas las que existen: así ningún sistema lo lee como una IP.
fn is_host(name: &str) -> bool {
    let label = |l: &str| {
        (1..=63).contains(&l.len())
            && l.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
            && !l.starts_with('-')
            && !l.ends_with('-')
    };
    name.len() <= 253
        && name.split('.').all(label)
        && name
            .rsplit_once('.')
            .is_some_and(|(_, last)| last.as_bytes()[0].is_ascii_alphabetic())
}

/// `https://servidor[:puerto][/ruta]`, con el esquema y el servidor en
/// minúsculas. Solo HTTPS: por HTTP la red vería el saludo de Tor. Sin
/// usuario, consulta ni fragmento, que el transporte no envía.
fn site_url(value: &str) -> Option<String> {
    let (scheme, rest) = value.split_at_checked(8)?;
    if !scheme.eq_ignore_ascii_case("https://") {
        return None;
    }
    let (authority, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    let host = match authority.split_once(':') {
        Some((host, port)) => is_port(port).then_some(host)?,
        None => authority,
    };
    let p = path.as_bytes();
    let path_ok = p.iter().enumerate().all(|(i, c)| match c {
        b'%' => p
            .get(i + 1..i + 3)
            .is_some_and(|h| h.iter().all(u8::is_ascii_hexdigit)),
        _ => c.is_ascii_alphanumeric() || b"/-._~!$&'()*+,;=:@".contains(c),
    });
    ((is_host(host) || host.parse::<Ipv4Addr>().is_ok()) && path_ok)
        .then(|| format!("https://{}{path}", authority.to_ascii_lowercase()))
}

/// SHA-256 de la cadena de certificados en base64 con su relleno.
fn is_chain_hash(value: &str) -> bool {
    value.len() == 44
        && value.strip_suffix('=').is_some_and(|v| {
            v.bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'+' || c == b'/')
        })
}

fn is_version(value: &str) -> bool {
    (1..=32).contains(&value.len())
        && value
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b".-+".contains(&c))
}

fn is_fingerprint(token: &str) -> bool {
    token.len() == 40 && token.bytes().all(|c| c.is_ascii_hexdigit())
}

/// Certificado sin el relleno `=`, que la biblioteca obfs4 no admite.
fn certificate(value: &str) -> Option<&str> {
    let v = value
        .strip_suffix("==")
        .or_else(|| value.strip_suffix('='))
        .unwrap_or(value);
    let ok = v.len() == CERT_CHARS
        && v.bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'+' || c == b'/');
    ok.then_some(v)
}

/// Una línea ya separada en palabras → la línea que se guarda.
fn canonical(words: &[&[u16]]) -> Result<String, i32> {
    let first = ascii(words[0]).ok_or(REASON_FORMAT)?;
    let word = |i: usize| words.get(i).and_then(|w| ascii(w));
    if is_endpoint(&first) {
        let fp = word(1)
            .filter(|w| is_fingerprint(w))
            .ok_or(REASON_FINGERPRINT)?;
        if words.len() > 2 {
            return Err(REASON_ARGUMENT);
        }
        return Ok(format!("{first} {}", fp.to_ascii_uppercase()));
    }
    if UNSUPPORTED.iter().any(|t| first.eq_ignore_ascii_case(t)) {
        return Err(REASON_UNSUPPORTED);
    }
    let web = first.eq_ignore_ascii_case("webtunnel");
    if !web && !first.eq_ignore_ascii_case("obfs4") {
        return Err(REASON_FORMAT);
    }
    let addr = word(1).filter(|w| is_endpoint(w)).ok_or(REASON_ADDRESS)?;
    let fp = word(2)
        .filter(|w| is_fingerprint(w))
        .ok_or(REASON_FINGERPRINT)?;
    if web {
        return Ok(format!(
            "webtunnel {addr} {}{}",
            fp.to_ascii_uppercase(),
            webtunnel_args(words)?
        ));
    }
    let mut cert = None;
    let mut iat = None;
    for i in 3..words.len() {
        let w = word(i).ok_or(REASON_ARGUMENT)?;
        let (k, v) = w.split_once('=').ok_or(REASON_ARGUMENT)?;
        match k {
            "cert" if cert.is_none() => {
                cert = Some(certificate(v).ok_or(REASON_CERT)?.to_string());
            }
            "iat-mode" if iat.is_none() && matches!(v, "0" | "1" | "2") => {
                iat = Some(v.to_string());
            }
            _ => return Err(REASON_ARGUMENT),
        }
    }
    let cert = cert.ok_or(REASON_CERT)?;
    // La biblioteca obfs4 exige iat-mode; 0 es lo que reparten los puentes.
    let iat = iat.unwrap_or_else(|| "0".to_string());
    Ok(format!(
        "obfs4 {addr} {} cert={cert} iat-mode={iat}",
        fp.to_ascii_uppercase()
    ))
}

/// Argumentos de webtunnel, siempre en el mismo orden y cada uno con un espacio
/// delante. Los que no son `url` son opcionales y casi ningún puente los trae:
/// `addr` evita resolver el nombre, `cert` fija el certificado del sitio, y
/// `servername` y `sni-imitation` cambian el nombre que ve la red.
fn webtunnel_args(words: &[&[u16]]) -> Result<String, i32> {
    const KEYS: [&str; 7] = [
        "url",
        "addr",
        "cert",
        "cert-domain",
        "servername",
        "sni-imitation",
        "ver",
    ];
    let mut values: [Option<String>; KEYS.len()] = Default::default();
    for w in &words[3..] {
        let w = ascii(w).ok_or(REASON_ARGUMENT)?;
        let (k, v) = w.split_once('=').ok_or(REASON_ARGUMENT)?;
        let i = KEYS.iter().position(|n| *n == k).ok_or(REASON_ARGUMENT)?;
        if values[i].is_some() {
            return Err(REASON_ARGUMENT);
        }
        let (ok, reason) = match k {
            "url" => {
                values[i] = Some(site_url(v).ok_or(REASON_URL)?);
                continue;
            }
            "addr" => (is_endpoint(v), REASON_ADDRESS),
            "cert" => (is_chain_hash(v), REASON_CERT),
            "cert-domain" => (is_host(v), REASON_ARGUMENT),
            "ver" => (is_version(v), REASON_ARGUMENT),
            _ => (v.split(',').all(is_host), REASON_ARGUMENT),
        };
        if !ok {
            return Err(reason);
        }
        values[i] = Some(v.to_string());
    }
    if values[0].is_none() {
        return Err(REASON_URL);
    }
    let mut out = String::new();
    for (k, v) in KEYS.iter().zip(&values) {
        if let Some(v) = v {
            out.push_str(&format!(" {k}={v}"));
        }
    }
    Ok(out)
}

/// Transporte, dirección y huella: dos líneas iguales en esto son el mismo
/// puente.
fn identity(line: &str) -> String {
    let transport = line.starts_with(|c: char| c.is_ascii_lowercase());
    let words = if transport { 3 } else { 2 };
    line.split(' ')
        .take(words)
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase()
}

/// Texto pegado por la persona → un puente por elemento, listo para el motor.
///
/// Admite el prefijo `Bridge` de torrc, líneas en blanco y comentarios `#`.
/// Un solo error rechaza todo: guardar la mitad escondería que falta la otra.
pub fn parse(text: &[u16]) -> Result<Vec<String>, Rejected> {
    if text.len() > MAX_TEXT {
        return Err(Rejected {
            reason: REASON_TOO_LONG,
            line: 0,
        });
    }
    let mut out: Vec<String> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    let mut rest = text;
    let mut number = 0;
    loop {
        number += 1;
        let end = rest.iter().position(|c| matches!(c, 0x0a | 0x0d));
        let line = &rest[..end.unwrap_or(rest.len())];
        let fail = |reason| Rejected {
            reason,
            line: number,
        };
        let mut words: Vec<&[u16]> = line
            .split(|c| is_separator(*c))
            .filter(|w| !w.is_empty())
            .collect();
        if words.first().is_some_and(|w| w[0] != u16::from(b'#')) {
            if line.len() > MAX_LINE {
                return Err(fail(REASON_TOO_LONG));
            }
            if ascii(words[0]).is_some_and(|w| w.eq_ignore_ascii_case("bridge")) {
                words.remove(0);
                if words.is_empty() {
                    return Err(fail(REASON_FORMAT));
                }
            }
            let bridge = canonical(&words).map_err(fail)?;
            let id = identity(&bridge);
            if !seen.contains(&id) {
                if out.len() == MAX_BRIDGES {
                    return Err(fail(REASON_TOO_MANY));
                }
                seen.push(id);
                out.push(bridge);
            }
        }
        let Some(end) = end else { break };
        let crlf = rest[end] == 0x0d && rest.get(end + 1) == Some(&0x0a);
        rest = &rest[end + 1 + usize::from(crlf)..];
    }
    if out.is_empty() {
        return Err(Rejected {
            reason: REASON_EMPTY,
            line: 0,
        });
    }
    Ok(out)
}

/// [`plan`]: Tor se conecta directamente.
pub const PLAN_DIRECT: i32 = 0;
/// [`plan`]: con los puentes que puso la persona.
pub const PLAN_OWN: i32 = 1;
/// [`plan`]: con los del paquete firmado vigente.
pub const PLAN_BUNDLE: i32 = 2;
/// [`plan`]: bloqueado hasta desbloquear el teléfono.
pub const PLAN_LOCKED: i32 = 3;
/// [`plan`]: bloqueado, el paquete que los traía ya no está vigente.
pub const PLAN_EXPIRED: i32 = 4;
/// [`plan`]: bloqueado, los puentes que se usaban ya no están.
pub const PLAN_LOST: i32 = 5;

/// No se sabe si se usaban puentes (instalación nueva o anterior a esto).
pub const REMEMBERED_UNKNOWN: i32 = -1;
/// La última vez Tor salía directamente.
pub const REMEMBERED_DIRECT: i32 = 0;
/// La última vez se usaban puentes.
pub const REMEMBERED_BRIDGES: i32 = 1;

/// Sin paquete importado.
pub const BUNDLE_NONE: i32 = 0;
/// Paquete vigente que no trae puentes.
pub const BUNDLE_WITHOUT: i32 = 1;
/// Paquete vigente con puentes.
pub const BUNDLE_WITH: i32 = 2;
/// Paquete que ya no se puede usar (vencido, reloj incorrecto, firma).
pub const BUNDLE_STALE: i32 = 3;

/// Cómo sale Tor y qué hay que recordar para la próxima vez.
///
/// `remembered` (`REMEMBERED_*`) es lo único que se guarda fuera del
/// almacenamiento cifrado, para poder decidir antes del primer desbloqueo:
/// dice si se usan puentes, no cuáles.
pub fn plan(readable: bool, remembered: i32, own: bool, bundle: i32) -> (i32, i32) {
    let action = if !readable {
        if remembered == REMEMBERED_DIRECT {
            PLAN_DIRECT
        } else {
            PLAN_LOCKED
        }
    } else if own {
        PLAN_OWN
    } else if bundle == BUNDLE_WITH {
        PLAN_BUNDLE
    } else if bundle == BUNDLE_STALE && remembered != REMEMBERED_DIRECT {
        PLAN_EXPIRED
    } else if remembered == REMEMBERED_BRIDGES {
        PLAN_LOST
    } else {
        PLAN_DIRECT
    };
    let remember = match action {
        PLAN_DIRECT => REMEMBERED_DIRECT,
        PLAN_OWN | PLAN_BUNDLE => REMEMBERED_BRIDGES,
        _ => remembered,
    };
    (action, remember)
}

/// Causa del bloqueo de un plan que no deja salir a Tor; `None` si deja.
pub fn plan_cause(action: i32) -> Option<&'static str> {
    match action {
        PLAN_LOCKED => Some("bridges-locked"),
        PLAN_EXPIRED => Some("bridges-expired"),
        PLAN_LOST => Some("bridges-lost"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jlang::utf16;

    const FP: &str = "4352E58420E68F5E40BF7C74FADDCCD9D1349413";
    const CERT: &str = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8gISIjJCUmJygpKissLS4vMDEyMw";

    fn one(s: &str) -> Result<String, (i32, i32)> {
        parse(&utf16(s))
            .map(|v| v.join("|"))
            .map_err(|r| (r.reason, r.line))
    }

    #[test]
    fn accepts_what_the_bridge_database_hands_out() {
        let line = format!("obfs4 192.0.2.11:443 {FP} cert={CERT} iat-mode=0");
        assert_eq!(one(&line), Ok(line.clone()));
        assert_eq!(
            one(&format!("  Bridge {line}\r\n\r\n# nota\r\n")),
            Ok(line.clone())
        );
        // Sin iat-mode, en minúsculas, con relleno y espacios de la web.
        let odd = format!(
            "\u{feff}BRIDGE\tOBFS4\u{a0}192.0.2.11:443  {} cert={CERT}==",
            FP.to_ascii_lowercase()
        );
        assert_eq!(one(&odd), Ok(line));
        assert_eq!(
            one(&format!("[2001:db8::1]:9001 {FP}")),
            Ok(format!("[2001:db8::1]:9001 {FP}"))
        );
    }

    #[test]
    fn webtunnel_lines() {
        let head = format!("webtunnel [2001:db8::7]:443 {FP}");
        let line = format!("{head} url=https://sitio.example/Ruta%20x/a=b ver=0.0.3");
        assert_eq!(one(&line), Ok(line.clone()));
        assert_eq!(
            one(&format!(
                "Bridge WebTunnel [2001:db8::7]:443 {} ver=0.0.3 url=HTTPS://Sitio.Example/Ruta%20x/a=b",
                FP.to_ascii_lowercase()
            )),
            Ok(line)
        );
        let hash = format!("{}=", &CERT[..43]);
        let all = format!(
            "{head} url=https://sitio.example:8443 addr=192.0.2.9:8443 cert={hash} cert-domain=a.example servername=b.example,c.example sni-imitation=d.example ver=0.0.3"
        );
        assert_eq!(one(&all), Ok(all.clone()));
        assert!(one(&format!("{head} url=https://192.0.2.1/x")).is_ok());

        for url in [
            "",
            "https://",
            "https:///x",
            "http://sitio.example/x",
            "https:/sitio.example",
            "https://sitio",
            "https://sitio.example.",
            "https://-a.example",
            "https://a_b.example",
            "https://1.2.3",
            "https://1.2.3.0x4",
            "https://192.0.2.01",
            "https://[2001:db8::1]/x",
            "https://a:b@sitio.example/",
            "https://sitio.example:0/",
            "https://sitio.example:/",
            "https://sitio.example/?a=1",
            "https://sitio.example?a=1",
            "https://sitio.example/#x",
            "https://sitio.example/%2",
            "https://sitio.example/%zz",
            "https://sitio.example/\\x",
            "https://sitio.example/\"x",
        ] {
            assert_eq!(
                one(&format!("{head} url={url}")),
                Err((REASON_URL, 1)),
                "{url}"
            );
        }
        let ok = format!("{head} url=https://sitio.example/x");
        for (extra, reason) in [
            ("addr=sitio.example:443", REASON_ADDRESS),
            ("addr=192.0.2.1", REASON_ADDRESS),
            ("cert=abc", REASON_CERT),
            (&format!("cert={}", &CERT[..44]), REASON_CERT),
            (&format!("cert={}=", &CERT[..42]), REASON_CERT),
            (&format!("cert={}=", &CERT[..44]), REASON_CERT),
            ("cert-domain=sitio", REASON_ARGUMENT),
            ("servername=a.example,", REASON_ARGUMENT),
            ("ver=", REASON_ARGUMENT),
            ("ver=a;b", REASON_ARGUMENT),
            ("URL=https://sitio.example/x", REASON_ARGUMENT),
            ("url=https://sitio.example/x", REASON_ARGUMENT),
            ("utls=none", REASON_ARGUMENT),
            ("sobra", REASON_ARGUMENT),
        ] {
            assert_eq!(one(&format!("{ok} {extra}")), Err((reason, 1)), "{extra}");
        }
        assert_eq!(one(&head), Err((REASON_URL, 1)));
        assert_eq!(one("webtunnel sitio.example:443"), Err((REASON_ADDRESS, 1)));
    }

    #[test]
    fn repeated_bridges_count_once() {
        let a = format!("192.0.2.1:443 {FP}");
        assert_eq!(
            one(&format!("{a}\n{a}\nBridge {}", a.to_lowercase())),
            Ok(a)
        );
    }

    #[test]
    fn says_which_line_is_wrong_and_why() {
        let ok = format!("192.0.2.1:443 {FP}");
        for (bad, reason) in [
            ("hola", REASON_FORMAT),
            ("Bridge", REASON_FORMAT),
            ("snowflake 192.0.2.3:80 x", REASON_UNSUPPORTED),
            ("obfs4", REASON_ADDRESS),
            ("obfs4 bridge.example:443", REASON_ADDRESS),
            ("obfs4 192.0.2.1:0", REASON_ADDRESS),
            ("obfs4 192.0.2.1:65536", REASON_ADDRESS),
            ("obfs4 192.0.2.1:443", REASON_FINGERPRINT),
            ("192.0.2.1:443", REASON_FINGERPRINT),
            ("192.0.2.1:443 ABCD", REASON_FINGERPRINT),
            (&format!("{ok} sobra"), REASON_ARGUMENT),
            (&format!("obfs4 {ok}"), REASON_CERT),
            (&format!("obfs4 {ok} cert={}", &CERT[..60]), REASON_CERT),
            (
                &format!("obfs4 {ok} cert={CERT} iat-mode=3"),
                REASON_ARGUMENT,
            ),
            (
                &format!("obfs4 {ok} cert={CERT} cert={CERT}"),
                REASON_ARGUMENT,
            ),
            (&format!("obfs4 {ok} cert={CERT} otro=1"), REASON_ARGUMENT),
        ] {
            assert_eq!(one(&format!("{ok}\n\n{bad}")), Err((reason, 3)), "{bad}");
        }
    }

    #[test]
    fn limits() {
        assert_eq!(one(""), Err((REASON_EMPTY, 0)));
        assert_eq!(one(" \n# nada\n"), Err((REASON_EMPTY, 0)));
        assert_eq!(one(&" ".repeat(MAX_TEXT)), Err((REASON_EMPTY, 0)));
        assert_eq!(one(&" ".repeat(MAX_TEXT + 1)), Err((REASON_TOO_LONG, 0)));
        let long = format!("192.0.2.1:443 {FP}{}", " ".repeat(MAX_LINE));
        assert_eq!(one(&long), Err((REASON_TOO_LONG, 1)));
        let many: Vec<String> = (1..=65).map(|i| format!("192.0.2.{i}:443 {FP}")).collect();
        assert!(one(&many[..64].join("\n")).is_ok());
        assert_eq!(one(&many.join("\n")), Err((REASON_TOO_MANY, 65)));
    }

    #[test]
    fn only_the_person_goes_back_to_direct_tor() {
        let all = [BUNDLE_NONE, BUNDLE_WITHOUT, BUNDLE_WITH, BUNDLE_STALE];
        for readable in [false, true] {
            for own in [false, true] {
                for bundle in all {
                    let (a, r) = plan(readable, REMEMBERED_BRIDGES, own, bundle);
                    assert_ne!(a, PLAN_DIRECT, "{readable} {own} {bundle}");
                    assert_eq!(r, REMEMBERED_BRIDGES);
                    let blocked = plan_cause(a).is_some();
                    let usable = readable && (own || bundle == BUNDLE_WITH);
                    assert_eq!(blocked, !usable, "{readable} {own} {bundle}");
                }
            }
        }
    }

    #[test]
    fn plan_cases() {
        use super::{
            BUNDLE_NONE as NONE, BUNDLE_STALE as STALE, BUNDLE_WITH as WITH,
            BUNDLE_WITHOUT as WITHOUT,
        };
        // Sin desbloquear: solo quien salía directamente sigue saliendo.
        assert_eq!(plan(false, 0, false, NONE), (PLAN_DIRECT, 0));
        assert_eq!(plan(false, 1, false, NONE), (PLAN_LOCKED, 1));
        assert_eq!(plan(false, -1, false, NONE), (PLAN_LOCKED, -1));
        // Los propios mandan sobre los del paquete.
        assert_eq!(plan(true, 0, true, WITH), (PLAN_OWN, 1));
        assert_eq!(plan(true, 0, false, WITH), (PLAN_BUNDLE, 1));
        // Paquete vencido: solo importa a quien usaba puentes o no se sabe.
        assert_eq!(plan(true, 1, false, STALE), (PLAN_EXPIRED, 1));
        assert_eq!(plan(true, -1, false, STALE), (PLAN_EXPIRED, -1));
        assert_eq!(plan(true, 0, false, STALE), (PLAN_DIRECT, 0));
        // Un paquete nuevo sin puentes no los quita por su cuenta.
        assert_eq!(plan(true, 1, false, WITHOUT), (PLAN_LOST, 1));
        assert_eq!(plan(true, 1, false, NONE), (PLAN_LOST, 1));
        assert_eq!(plan(true, -1, false, NONE), (PLAN_DIRECT, 0));
    }
}
