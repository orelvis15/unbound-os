// SPDX-License-Identifier: Apache-2.0
//! Matrices de referencia comprobadas contra ZXing real.
//!
//! `tests/golden/zxing-matrices.txt` guarda, para cada texto de [`inputs`] y
//! cada nivel de corrección, la versión, la máscara, el modo y los módulos
//! que da [`unbound_qr::encode`] (o que no cabe). Esta prueba exige que el
//! archivo siga igual; `apps/mesh/src/test/java/com/neomambi/unbound/mesh/QrGoldenTest.java`
//! comprueba el mismo archivo con `Encoder.encode` de ZXing 3.5.4 en la JVM.
//! Una diferencia en cualquiera de las dos es un fallo del port, no del
//! archivo.
//!
//! Para regenerarlo (solo al cambiar la lista de textos):
//! `UNBOUND_UPDATE_GOLDEN=1 cargo test -p unbound-qr --test golden`, y después
//! la prueba Java: `./gradlew --offline :mesh:testDebugUnitTest --tests '*QrGolden*'`.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::PathBuf;

use unbound_qr::{EcLevel, Error, encode};

const HEADER: &str = "\
# Matrices de ZXing 3.5.4 (Encoder.encode sin pistas) que reproduce rust/qr.
# Lo escribe rust/qr/tests/golden.rs con UNBOUND_UPDATE_GOLDEN=1 y lo comprueba
# contra ZXing real apps/mesh/src/test/java/com/neomambi/unbound/mesh/QrGoldenTest.java.
#
# Cada caso: «qr <nivel> <versión> <máscara> <modo> <lado> <texto en UTF-8, hex>»
# y <lado> filas de módulos, '1' oscuro y '0' claro; o «err <nivel> DataTooBig
# <texto en UTF-8, hex>» si no cabe en ninguna versión. Las líneas con # son
# comentarios (el texto, legible).
";

/// Generador xorshift64* con semilla fija: los textos «aleatorios» son
/// siempre los mismos.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }

    fn hex(&mut self, len: usize) -> String {
        (0..len)
            .map(|_| char::from(b"0123456789abcdef"[self.below(16) as usize]))
            .collect()
    }
}

/// `percent_encode` de rust/mesh (`ContactUrl`, como meshcore): los bytes
/// UTF-8 que son letra o dígito en Latin-1 (`Character.isLetterOrDigit`) y
/// `-_.~` van tal cual, el resto como `%XX`.
fn percent_encode(value: &str) -> String {
    let mut sb = String::new();
    for &b in value.as_bytes() {
        let letter_or_digit = b.is_ascii_alphanumeric()
            || matches!(b, 170 | 181 | 186 | 192..=214 | 216..=246 | 248..=255);
        if letter_or_digit || matches!(b, b'-' | b'_' | b'.' | b'~') {
            sb.push(char::from(b));
        } else {
            let _ = write!(sb, "%{b:02X}");
        }
    }
    sb
}

/// Tarjeta de contacto como la de `ContactUrl::encode`.
fn contact_url(rng: &mut Rng, nick: Option<&str>, noise: bool, signing: bool) -> String {
    let fingerprint = rng.hex(64);
    let mut url = format!(
        "neomambi://contact?p={}&f={fingerprint}",
        &fingerprint[..16]
    );
    if let Some(nick) = nick {
        url.push_str("&n=");
        url.push_str(&percent_encode(nick));
    }
    if noise {
        url.push_str("&np=");
        url.push_str(&rng.hex(64));
    }
    if signing {
        url.push_str("&sp=");
        url.push_str(&rng.hex(64));
    }
    url
}

/// Los textos del archivo, en orden.
fn inputs() -> Vec<String> {
    let mut rng = Rng(0x5EED_C0DE);

    // Tarjetas de contacto de distintas longitudes.
    let long_nick =
        "un apodo bastante largo para ver una versión mayor, con «comillas» y ¿preguntas?";
    let mut v: Vec<String> = vec![
        contact_url(&mut rng, None, false, false),
        contact_url(&mut rng, Some("Ana"), true, false),
        contact_url(&mut rng, Some("José Martí"), true, true),
        contact_url(&mut rng, Some("Ñico López ⚡ Guantánamo 🇨🇺"), true, true),
        contact_url(&mut rng, Some(long_nick), true, true),
    ];

    // Textos cortos y vacío.
    for s in ["", "a", "A", "1", " ", "?"] {
        v.push(s.to_string());
    }

    // Solo dígitos.
    for s in ["0", "12", "123", "0123", "0123456789"] {
        v.push(s.to_string());
    }
    // 3000 dígitos llegan a la versión 40 en H.
    for len in [40, 100, 3000] {
        v.push(
            (0..len)
                .map(|_| char::from(b'0' + rng.below(10) as u8))
                .collect(),
        );
    }
    // Paso de 12 a 14 bits de longitud (versiones 26 y 27 en L); en H no cabe.
    v.push("8".repeat(3283));
    v.push("8".repeat(3284));

    // Alfanumérico en mayúsculas.
    for s in [
        "ABCDEF",
        "HELLO WORLD",
        "HTTP://FOO.COM/$%*+-./:",
        "A1234567890",
        "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ $%*+-./:",
    ] {
        v.push(s.to_string());
    }
    let alnum = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ $%*+-./:";
    v.push(
        (0..600)
            .map(|_| char::from(alnum[rng.below(alnum.len() as u64) as usize]))
            .collect(),
    );

    // Bytes ASCII, Latin-1 y fuera de Latin-1 (cada carácter fuera pasa a «?»).
    for s in [
        "http://www.google.com/",
        "hello",
        "José Martí ñ",
        "¿Qué tal? ¡Sí! Ñandú ÿ © µ",
        "日本",
        "😀",
        "a😀b",
        "Привет, мир",
        "abcdef\u{150}ghij",
        "tab\tline\nfeed\r\u{0}",
    ] {
        v.push(s.to_string());
    }

    // Longitudes en el paso de la versión 9 a la 10 en modo de bytes (de 8 a
    // 16 bits de longitud): 98/99 (H), 130/131 (Q), 180/181 (M), 230/231 (L).
    for len in [98, 99, 130, 131, 180, 181, 230, 231] {
        v.push("x".repeat(len));
    }

    // Texto largo, versión 20 o más en todos los niveles.
    let words = [
        "malla", "mensaje", "Habana", "señal", "nodo", "clave", "ñandú", "radio", "BLE", "QR",
        "contacto", "Ω",
    ];
    let mut long = String::new();
    while long.len() < 900 {
        long.push_str(words[rng.below(words.len() as u64) as usize]);
        long.push(' ');
    }
    v.push(long);

    // Bytes ASCII imprimibles al azar, para variar las máscaras.
    for _ in 0..24 {
        let len = 1 + rng.below(160) as usize;
        v.push(
            (0..len)
                .map(|_| char::from(0x20 + rng.below(0x5f) as u8))
                .collect(),
        );
    }

    v
}

fn hex(s: &str) -> String {
    s.bytes().map(|b| format!("{b:02x}")).collect()
}

/// Comentario legible: el texto escapado, cortado si es muy largo.
fn readable(s: &str) -> String {
    let escaped: String = s.escape_debug().collect();
    let chars = escaped.chars().count();
    if chars > 100 {
        let head: String = escaped.chars().take(100).collect();
        format!("{head}… ({} caracteres)", s.chars().count())
    } else {
        escaped
    }
}

/// El archivo completo y el conjunto de máscaras usadas.
fn render() -> (String, BTreeSet<u8>) {
    let mut out = String::from(HEADER);
    let mut masks = BTreeSet::new();
    for input in inputs() {
        out.push('\n');
        let _ = writeln!(out, "# \"{}\"", readable(&input));
        for level in EcLevel::ALL {
            match encode(&input, level) {
                Ok(code) => {
                    masks.insert(code.mask());
                    let _ = writeln!(
                        out,
                        "qr {level} {} {} {} {} {}",
                        code.version(),
                        code.mask(),
                        code.mode(),
                        code.size(),
                        hex(&input)
                    );
                    for y in 0..code.size() {
                        for x in 0..code.size() {
                            out.push(if code.dark(x, y) { '1' } else { '0' });
                        }
                        out.push('\n');
                    }
                }
                Err(Error::DataTooBig) => {
                    let _ = writeln!(out, "err {level} DataTooBig {}", hex(&input));
                }
                Err(e) => panic!("error inesperado con {input:?} ({level}): {e}"),
            }
        }
    }
    (out, masks)
}

fn golden_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden/zxing-matrices.txt")
}

#[test]
fn golden_matrices_are_stable() {
    let (got, masks) = render();
    // Cobertura: el archivo prueba las ocho máscaras.
    assert_eq!((0..8).collect::<BTreeSet<u8>>(), masks, "máscaras usadas");

    let path = golden_path();
    if std::env::var_os("UNBOUND_UPDATE_GOLDEN").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).expect("crear tests/golden");
        std::fs::write(&path, &got).expect("escribir golden");
        return;
    }
    let want = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("no se puede leer {}: {e}", path.display()));
    if want == got {
        return;
    }
    // Primera diferencia, con el caso en el que está.
    let mut case = "";
    for (n, (w, g)) in want.lines().zip(got.lines()).enumerate() {
        if w.starts_with("qr ") || w.starts_with("err ") {
            case = w;
        }
        assert_eq!(
            w,
            g,
            "línea {} distinta en el caso «{}»",
            n + 1,
            case.chars().take(80).collect::<String>()
        );
    }
    assert_eq!(
        want.lines().count(),
        got.lines().count(),
        "número de líneas"
    );
}

/// Los textos de la tarjeta de contacto en el nivel M de `Qr.java`.
#[test]
fn contact_cards_at_level_m() {
    let mut rng = Rng(1);
    let url = contact_url(&mut rng, Some("José"), true, true);
    // é en UTF-8 es C3 A9: 0xC3 («Ã») es letra en Latin-1 y va tal cual.
    assert!(url.contains("&n=Jos\u{c3}%A9&np="), "{url}");
    let code = encode(&url, EcLevel::M).unwrap();
    assert_eq!(unbound_qr::Mode::Byte, code.mode());
    assert_eq!(EcLevel::M, code.ec_level());
    assert_eq!(17 + 4 * code.version() as usize, code.size());
    assert!(code.mask() < 8);
}
