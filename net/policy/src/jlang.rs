//! Primitivas del lenguaje Java reproducidas al pie de la letra.
//!
//! El núcleo del túnel nació en Java (`apps/tunnel/.../core`) y esa versión es
//! el oráculo (docs/RUST-NATIVO.md): el puerto a Rust tiene que decidir lo
//! mismo con cualquier entrada, también con las raras. Por eso aquí:
//!
//! - las cadenas son UTF-16 (`[u16]`), igual que `java.lang.String`, con
//!   sustitutos sueltos incluidos;
//! - [`parse_int`] y [`parse_long`] aceptan signo y cualquier dígito Unicode
//!   que acepte `Character.digit`, como `Integer.parseInt`/`Long.parseLong`;
//! - [`trim`], [`split_whitespace_regex`] y [`Lines`] siguen `String.trim`,
//!   `String.split("\\s+")` y `BufferedReader.readLine`;
//! - [`decode_utf8`] reproduce `new String(bytes, UTF_8)` (sustitución de
//!   secuencias mal formadas por U+FFFD con las mismas longitudes que la JDK).
//!
//! Las tablas de dígitos se obtuvieron de `Character.digit` de la JDK 21 y la
//! prueba de paridad de la JVM (`JavaPrimitivesParityTest`) las vuelve a
//! comparar carácter a carácter con la JVM en uso.

/// Cadena Java: unidades UTF-16 tal cual, con sustitutos sueltos incluidos.
pub type JavaString = Vec<u16>;

/// Carácter de sustitución de la JDK al decodificar.
pub const REPLACEMENT: u16 = 0xFFFD;

/// Convierte texto Rust a UTF-16.
pub fn utf16(s: &str) -> JavaString {
    s.encode_utf16().collect()
}

/// Texto legible (sustitutos sueltos → U+FFFD). Solo para registros y pruebas.
pub fn lossy(s: &[u16]) -> String {
    String::from_utf16_lossy(s)
}

/// `s.equals(t)` con `t` literal.
pub fn eq_str(s: &[u16], t: &str) -> bool {
    s.iter().copied().eq(t.encode_utf16())
}

/// `s.startsWith(prefix)` con `prefix` literal.
pub fn starts_with(s: &[u16], prefix: &str) -> bool {
    let mut it = s.iter().copied();
    prefix.encode_utf16().all(|p| it.next() == Some(p))
}

/// `s.indexOf(c)`.
pub fn index_of(s: &[u16], c: u16) -> Option<usize> {
    s.iter().position(|&x| x == c)
}

/// Primer carácter de cada bloque de diez dígitos decimales Unicode del plano
/// básico (`Character.getType == DECIMAL_DIGIT_NUMBER`), en orden. Todos los
/// bloques valen 0..9 consecutivos.
const DECIMAL_ZEROS: [u16; 37] = [
    0x0030, 0x0660, 0x06F0, 0x07C0, 0x0966, 0x09E6, 0x0A66, 0x0AE6, 0x0B66, 0x0BE6, 0x0C66, 0x0CE6,
    0x0D66, 0x0DE6, 0x0E50, 0x0ED0, 0x0F20, 0x1040, 0x1090, 0x17E0, 0x1810, 0x1946, 0x19D0, 0x1A80,
    0x1A90, 0x1B50, 0x1BB0, 0x1C40, 0x1C50, 0xA620, 0xA8D0, 0xA900, 0xA9D0, 0xA9F0, 0xAA50, 0xABF0,
    0xFF10,
];

fn decimal_digit(c: u16) -> i32 {
    // Mayor inicio de bloque <= c.
    let idx = DECIMAL_ZEROS.partition_point(|&z| z <= c);
    if idx == 0 {
        return -1;
    }
    let off = c - DECIMAL_ZEROS[idx - 1];
    if off < 10 {
        i32::from(off)
    } else {
        -1
    }
}

/// `Character.digit(c, radix)` para las bases 10 y 16, las únicas que usa el
/// núcleo. Cualquier otra base devuelve -1.
///
/// En base 16 valen además `A-F`, `a-f` y sus formas de ancho completo
/// (U+FF21.., U+FF41..), como en la JDK.
pub fn digit(c: u16, radix: u32) -> i32 {
    match radix {
        10 => decimal_digit(c),
        16 => {
            let d = decimal_digit(c);
            if d >= 0 {
                return d;
            }
            match c {
                0x41..=0x46 => i32::from(c - 0x41) + 10,
                0x61..=0x66 => i32::from(c - 0x61) + 10,
                0xFF21..=0xFF26 => i32::from(c - 0xFF21) + 10,
                0xFF41..=0xFF46 => i32::from(c - 0xFF41) + 10,
                _ => -1,
            }
        }
        _ => -1,
    }
}

/// `Character.isDigit(c)` para el plano básico.
pub fn is_digit(c: u16) -> bool {
    decimal_digit(c) >= 0
}

/// `Integer.parseInt(s, radix)`. `None` equivale a `NumberFormatException`.
pub fn parse_int(s: &[u16], radix: u32) -> Option<i32> {
    // Mismo algoritmo que la JDK: acumula en negativo para no desbordar.
    let r = radix as i32;
    let first = *s.first()?;
    let mut i = 0;
    let mut negative = false;
    let mut limit = -i32::MAX;
    if first < u16::from(b'0') {
        if first == u16::from(b'-') {
            negative = true;
            limit = i32::MIN;
        } else if first != u16::from(b'+') {
            return None;
        }
        if s.len() == 1 {
            return None;
        }
        i = 1;
    }
    let multmin = limit / r;
    let mut result: i32 = 0;
    while i < s.len() {
        let d = digit(s[i], radix);
        i += 1;
        if d < 0 || result < multmin {
            return None;
        }
        result *= r;
        if result < limit + d {
            return None;
        }
        result -= d;
    }
    Some(if negative { result } else { -result })
}

/// `Long.parseLong(s, radix)`. `None` equivale a `NumberFormatException`.
pub fn parse_long(s: &[u16], radix: u32) -> Option<i64> {
    let r = i64::from(radix);
    let first = *s.first()?;
    let mut i = 0;
    let mut negative = false;
    let mut limit = -i64::MAX;
    if first < u16::from(b'0') {
        if first == u16::from(b'-') {
            negative = true;
            limit = i64::MIN;
        } else if first != u16::from(b'+') {
            return None;
        }
        if s.len() == 1 {
            return None;
        }
        i = 1;
    }
    let multmin = limit / r;
    let mut result: i64 = 0;
    while i < s.len() {
        let d = i64::from(digit(s[i], radix));
        i += 1;
        if d < 0 || result < multmin {
            return None;
        }
        result *= r;
        if result < limit + d {
            return None;
        }
        result -= d;
    }
    Some(if negative { result } else { -result })
}

/// `String.trim()`: quita por ambos lados los caracteres `<= ' '`.
pub fn trim(s: &[u16]) -> &[u16] {
    let space = u16::from(b' ');
    let mut start = 0;
    let mut end = s.len();
    while start < end && s[start] <= space {
        start += 1;
    }
    while start < end && s[end - 1] <= space {
        end -= 1;
    }
    &s[start..end]
}

/// `\s` de las expresiones regulares de Java sin `UNICODE_CHARACTER_CLASS`.
fn is_regex_space(c: u16) -> bool {
    matches!(c, 0x20 | 0x09 | 0x0A | 0x0B | 0x0C | 0x0D)
}

/// `s.split("\\s+")` (límite 0): trozos entre tramos de espacios, con un trozo
/// vacío al principio si `s` empieza por espacio y sin los vacíos del final.
/// Sin ningún tramo devuelve `[s]` (también para `s` vacío).
pub fn split_whitespace_regex(s: &[u16]) -> Vec<&[u16]> {
    let mut parts = Vec::new();
    let mut index = 0;
    let mut matched = false;
    let mut i = 0;
    while i < s.len() {
        if is_regex_space(s[i]) {
            let start = i;
            while i < s.len() && is_regex_space(s[i]) {
                i += 1;
            }
            matched = true;
            parts.push(&s[index..start]);
            index = i;
        } else {
            i += 1;
        }
    }
    if !matched {
        return vec![s];
    }
    parts.push(&s[index..]);
    while parts.last().is_some_and(|p| p.is_empty()) {
        parts.pop();
    }
    parts
}

/// Líneas como las devuelve `BufferedReader.readLine`: terminadas en `\n`,
/// `\r` o `\r\n`; la última puede no tener terminador.
pub struct Lines<'a> {
    text: &'a [u16],
    pos: usize,
}

impl<'a> Lines<'a> {
    /// Recorre `text` desde el principio.
    pub fn new(text: &'a [u16]) -> Lines<'a> {
        Lines { text, pos: 0 }
    }
}

impl<'a> Iterator for Lines<'a> {
    type Item = &'a [u16];

    fn next(&mut self) -> Option<&'a [u16]> {
        if self.pos >= self.text.len() {
            return None;
        }
        let rest = &self.text[self.pos..];
        match rest.iter().position(|&c| c == 0x0A || c == 0x0D) {
            None => {
                self.pos = self.text.len();
                Some(rest)
            }
            Some(k) => {
                let line = &rest[..k];
                self.pos += k + 1;
                if rest[k] == 0x0D && self.text.get(self.pos) == Some(&0x0A) {
                    self.pos += 1;
                }
                Some(line)
            }
        }
    }
}

/// `String.hashCode()`.
pub fn hash_code(s: &[u16]) -> i32 {
    s.iter()
        .fold(0i32, |h, &c| h.wrapping_mul(31).wrapping_add(i32::from(c)))
}

/// Caracteres fuera de ASCII que `equalsIgnoreCase` iguala a una letra ASCII
/// (comparación carácter a carácter de la JDK: mayúsculas y luego minúsculas).
fn case_extra(letter: u8) -> &'static [u16] {
    match letter {
        b'i' => &[0x0130, 0x0131],
        b'k' => &[0x212A],
        b's' => &[0x017F],
        _ => &[],
    }
}

/// `s.equalsIgnoreCase(word)` con `word` en minúsculas ASCII (por ejemplo
/// `"true"`). Igual que la JDK, `"falſe"` (con U+017F) es igual a `"false"`.
pub fn equals_ignore_case(s: &[u16], word: &str) -> bool {
    if s.len() != word.len() {
        return false;
    }
    s.iter().zip(word.bytes()).all(|(&c, w)| {
        debug_assert!(w.is_ascii_lowercase());
        c == u16::from(w) || c == u16::from(w.to_ascii_uppercase()) || case_extra(w).contains(&c)
    })
}

/// `Math.round(double)`: al entero más cercano, empates hacia +∞; NaN → 0 y
/// saturación en los extremos. Copia bit a bit de la JDK.
pub fn math_round(a: f64) -> i64 {
    const SIGNIFICAND_WIDTH: i64 = 53;
    const EXP_BIAS: i64 = 1023;
    const EXP_BIT_MASK: i64 = 0x7FF0_0000_0000_0000;
    const SIGNIF_BIT_MASK: i64 = 0x000F_FFFF_FFFF_FFFF;
    let long_bits = a.to_bits() as i64;
    let biased_exp = (long_bits & EXP_BIT_MASK) >> (SIGNIFICAND_WIDTH - 1);
    let shift = (SIGNIFICAND_WIDTH - 2 + EXP_BIAS) - biased_exp;
    if (shift & -64) == 0 {
        let mut r = (long_bits & SIGNIF_BIT_MASK) | (SIGNIF_BIT_MASK + 1);
        if long_bits < 0 {
            r = -r;
        }
        ((r >> shift) + 1) >> 1
    } else {
        // Conversión de Java: satura y NaN → 0 (igual que `as` en Rust).
        a as i64
    }
}

/// Decodifica UTF-8 como `new String(bytes, StandardCharsets.UTF_8)`: cada
/// secuencia mal formada se sustituye por U+FFFD con las mismas reglas de
/// longitud que `String.decodeUTF8_UTF16` de la JDK 21 (distintas de las de
/// `String::from_utf8_lossy`).
pub fn decode_utf8(src: &[u8]) -> JavaString {
    let mut dst = Vec::with_capacity(src.len());
    let sl = src.len();
    let mut sp = 0;
    // Byte con signo, como `byte` en Java.
    let sb = |i: usize| i32::from(src[i] as i8);
    let not_cont = |b: i32| (b & 0xc0) != 0x80;
    while sp < sl {
        let b1 = sb(sp);
        sp += 1;
        if b1 >= 0 {
            dst.push(b1 as u16);
        } else if (b1 >> 5) == -2 && (b1 & 0x1e) != 0 {
            if sp < sl {
                let b2 = sb(sp);
                sp += 1;
                if not_cont(b2) {
                    dst.push(REPLACEMENT);
                    sp -= 1;
                } else {
                    dst.push(
                        (((b1 << 6) ^ b2) ^ ((0xC0u8 as i8 as i32) << 6 ^ (0x80u8 as i8 as i32)))
                            as u16,
                    );
                }
                continue;
            }
            dst.push(REPLACEMENT);
            break;
        } else if (b1 >> 4) == -2 {
            if sp + 1 < sl {
                let b2 = sb(sp);
                let b3 = sb(sp + 1);
                sp += 2;
                if is_malformed3(b1, b2, b3) {
                    dst.push(REPLACEMENT);
                    sp -= 3;
                    sp += malformed3(src, sp);
                } else {
                    let c = ((b1 << 12)
                        ^ (b2 << 6)
                        ^ (b3
                            ^ (((0xE0u8 as i8 as i32) << 12)
                                ^ ((0x80u8 as i8 as i32) << 6)
                                ^ (0x80u8 as i8 as i32)))) as u16;
                    if (0xD800..=0xDFFF).contains(&c) {
                        dst.push(REPLACEMENT);
                    } else {
                        dst.push(c);
                    }
                }
                continue;
            }
            if sp < sl && is_malformed3_2(b1, sb(sp)) {
                dst.push(REPLACEMENT);
                continue;
            }
            dst.push(REPLACEMENT);
            break;
        } else if (b1 >> 3) == -2 {
            if sp + 2 < sl {
                let b2 = sb(sp);
                let b3 = sb(sp + 1);
                let b4 = sb(sp + 2);
                sp += 3;
                let uc = (b1 << 18)
                    ^ (b2 << 12)
                    ^ (b3 << 6)
                    ^ (b4
                        ^ (((0xF0u8 as i8 as i32) << 18)
                            ^ ((0x80u8 as i8 as i32) << 12)
                            ^ ((0x80u8 as i8 as i32) << 6)
                            ^ (0x80u8 as i8 as i32)));
                if is_malformed4(b2, b3, b4) || !(0x10000..=0x10FFFF).contains(&uc) {
                    dst.push(REPLACEMENT);
                    sp -= 4;
                    sp += malformed4(src, sp);
                } else {
                    let cp = uc as u32 - 0x10000;
                    dst.push(0xD800 | (cp >> 10) as u16);
                    dst.push(0xDC00 | (cp & 0x3FF) as u16);
                }
                continue;
            }
            let b1u = b1 & 0xff;
            if b1u > 0xf4 || (sp < sl && is_malformed4_2(b1u, sb(sp) & 0xff)) {
                dst.push(REPLACEMENT);
                continue;
            }
            sp += 1;
            dst.push(REPLACEMENT);
            if sp < sl && not_cont(sb(sp)) {
                continue;
            }
            break;
        } else {
            dst.push(REPLACEMENT);
        }
    }
    dst
}

fn is_malformed3(b1: i32, b2: i32, b3: i32) -> bool {
    (b1 == 0xE0u8 as i8 as i32 && (b2 & 0xe0) == 0x80) || (b2 & 0xc0) != 0x80 || (b3 & 0xc0) != 0x80
}

fn is_malformed3_2(b1: i32, b2: i32) -> bool {
    (b1 == 0xE0u8 as i8 as i32 && (b2 & 0xe0) == 0x80) || (b2 & 0xc0) != 0x80
}

fn is_malformed4(b2: i32, b3: i32, b4: i32) -> bool {
    (b2 & 0xc0) != 0x80 || (b3 & 0xc0) != 0x80 || (b4 & 0xc0) != 0x80
}

fn is_malformed4_2(b1: i32, b2: i32) -> bool {
    (b1 == 0xf0 && !(0x90..=0xbf).contains(&b2))
        || (b1 == 0xf4 && (b2 & 0xf0) != 0x80)
        || (b2 & 0xc0) != 0x80
}

fn malformed3(src: &[u8], sp: usize) -> usize {
    let b1 = i32::from(src[sp] as i8);
    let b2 = i32::from(src[sp + 1] as i8);
    if (b1 == 0xE0u8 as i8 as i32 && (b2 & 0xe0) == 0x80) || (b2 & 0xc0) != 0x80 {
        1
    } else {
        2
    }
}

fn malformed4(src: &[u8], sp: usize) -> usize {
    let b1 = i32::from(src[sp]);
    let b2 = i32::from(src[sp + 1]);
    if b1 > 0xf4
        || (b1 == 0xf0 && !(0x90..=0xbf).contains(&b2))
        || (b1 == 0xf4 && (b2 & 0xf0) != 0x80)
        || (b2 & 0xc0) != 0x80
    {
        return 1;
    }
    if (i32::from(src[sp + 2]) & 0xc0) != 0x80 {
        return 2;
    }
    3
}

/// Codifica en el UTF-8 modificado de JNI (`NewStringUTF`): U+0000 como
/// `C0 80` y cada unidad UTF-16 por separado (sustitutos en tres bytes). El
/// resultado nunca contiene un byte cero.
pub fn to_modified_utf8(s: &[u16]) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len());
    for &c in s {
        match c {
            0x0001..=0x007F => out.push(c as u8),
            0x0000 | 0x0080..=0x07FF => {
                out.push(0xC0 | (c >> 6) as u8);
                out.push(0x80 | (c & 0x3F) as u8);
            }
            _ => {
                out.push(0xE0 | (c >> 12) as u8);
                out.push(0x80 | ((c >> 6) & 0x3F) as u8);
                out.push(0x80 | (c & 0x3F) as u8);
            }
        }
    }
    out
}

/// Decodifica UTF-8 modificado (`GetStringUTFChars`) a UTF-16 sin pérdidas.
/// `None` si los bytes no son UTF-8 modificado válido.
pub fn from_modified_utf8(b: &[u8]) -> Option<JavaString> {
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let b0 = b[i];
        if b0 != 0 && b0 < 0x80 {
            out.push(u16::from(b0));
            i += 1;
        } else if b0 & 0xE0 == 0xC0 {
            let b1 = *b.get(i + 1)?;
            if b1 & 0xC0 != 0x80 {
                return None;
            }
            out.push((u16::from(b0 & 0x1F) << 6) | u16::from(b1 & 0x3F));
            i += 2;
        } else if b0 & 0xF0 == 0xE0 {
            let b1 = *b.get(i + 1)?;
            let b2 = *b.get(i + 2)?;
            if b1 & 0xC0 != 0x80 || b2 & 0xC0 != 0x80 {
                return None;
            }
            out.push(
                (u16::from(b0 & 0x0F) << 12) | (u16::from(b1 & 0x3F) << 6) | u16::from(b2 & 0x3F),
            );
            i += 3;
        } else {
            return None;
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str, radix: u32) -> Option<i32> {
        parse_int(&utf16(s), radix)
    }

    #[test]
    fn parse_int_matches_jdk_rules() {
        assert_eq!(p("1F90", 16), Some(8080));
        assert_eq!(p("+1f90", 16), Some(8080));
        assert_eq!(p("-80000000", 16), Some(i32::MIN));
        assert_eq!(p("80000000", 16), None);
        assert_eq!(p("2147483647", 10), Some(i32::MAX));
        assert_eq!(p("2147483648", 10), None);
        assert_eq!(p("-", 10), None);
        assert_eq!(p("+", 10), None);
        assert_eq!(p("", 10), None);
        assert_eq!(p("1 ", 10), None);
        // Dígitos árabe-índicos y de ancho completo, como la JDK.
        assert_eq!(p("\u{0661}\u{0662}", 10), Some(12));
        assert_eq!(p("\u{FF21}", 16), Some(10));
        assert_eq!(p("\u{FF21}", 10), None);
        assert_eq!(parse_long(&utf16("-0000001"), 16), Some(-1));
        assert_eq!(parse_long(&utf16("FFFFFFFF"), 16), Some(0xFFFF_FFFF));
        assert_eq!(
            parse_long(&utf16("-9223372036854775808"), 10),
            Some(i64::MIN)
        );
        assert_eq!(parse_long(&utf16("9223372036854775808"), 10), None);
    }

    #[test]
    fn trim_split_and_lines() {
        let s = utf16("\u{0}  a\tb  \u{1F}");
        assert_eq!(lossy(trim(&s)), "a\tb");
        let parts: Vec<String> = split_whitespace_regex(&utf16(" a  b\u{B}c "))
            .into_iter()
            .map(lossy)
            .collect();
        assert_eq!(parts, ["", "a", "b", "c"]);
        assert!(split_whitespace_regex(&utf16("   ")).is_empty());
        assert_eq!(split_whitespace_regex(&utf16("")).len(), 1);
        // \u{1C} no es \s en Java.
        assert_eq!(split_whitespace_regex(&utf16("a\u{1C}b")).len(), 1);
        let text = utf16("a\r\nb\rc\n\nd");
        let lines: Vec<String> = Lines::new(&text).map(lossy).collect();
        assert_eq!(lines, ["a", "b", "c", "", "d"]);
        assert_eq!(Lines::new(&utf16("x\n")).count(), 1);
        assert_eq!(Lines::new(&[]).count(), 0);
    }

    #[test]
    fn utf8_replacement_follows_jdk_not_rust() {
        // Sustituto codificado: la JDK pone un solo U+FFFD; Rust pondría tres.
        assert_eq!(decode_utf8(&[0xED, 0xA0, 0x80]), [REPLACEMENT]);
        assert_eq!(
            String::from_utf8_lossy(&[0xED, 0xA0, 0x80]).chars().count(),
            3
        );
        assert_eq!(decode_utf8(&[0xF0, 0x90, 0x41]), [REPLACEMENT, 0x41]);
        assert_eq!(decode_utf8(&[0xF0, 0x90, 0x80]), [REPLACEMENT]);
        assert_eq!(decode_utf8(&[0xE2, 0x82]), [REPLACEMENT]);
        assert_eq!(decode_utf8(&[0xC0, 0x80]), [REPLACEMENT, REPLACEMENT]);
        assert_eq!(decode_utf8("añ€😀".as_bytes()), utf16("añ€😀"));
    }

    #[test]
    fn case_and_hash() {
        assert!(equals_ignore_case(&utf16("FALSE"), "false"));
        assert!(equals_ignore_case(&utf16("fal\u{17F}e"), "false"));
        assert!(!equals_ignore_case(&utf16("fals"), "false"));
        assert_eq!(hash_code(&utf16("Aa")), hash_code(&utf16("BB")));
        // Valores de "Aa".hashCode() y "transport-catalog".hashCode() en la JVM.
        assert_eq!(hash_code(&utf16("Aa")), 2112);
        assert_eq!(hash_code(&utf16("transport-catalog")), -2_038_038_155);
    }

    #[test]
    fn round_like_java() {
        assert_eq!(math_round(0.5), 1);
        assert_eq!(math_round(-0.5), 0);
        assert_eq!(math_round(-2.5), -2);
        assert_eq!(math_round(2.4999999999999996), 2);
        assert_eq!(math_round(f64::NAN), 0);
        assert_eq!(math_round(f64::INFINITY), i64::MAX);
        assert_eq!(math_round(-1e300), i64::MIN);
    }

    #[test]
    fn modified_utf8_roundtrip() {
        let s: Vec<u16> = vec![0, 0x41, 0x7FF, 0xD800, 0xDC00, 0xFFFF, 0xD83D, 0xDE00];
        let m = to_modified_utf8(&s);
        assert!(!m.contains(&0));
        assert_eq!(from_modified_utf8(&m), Some(s));
        assert_eq!(from_modified_utf8(&[0xF0, 0x9F, 0x98, 0x80]), None);
    }
}
