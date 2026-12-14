// SPDX-License-Identifier: Apache-2.0
//! Decodificación de bytes a texto como `new String(bytes, charset)` de la
//! JVM, para los juegos de caracteres a los que llega el decodificador QR de
//! ZXing: los de `CharacterSetECI` que la JVM admite, el UTF-16 con BOM de
//! `StringUtils.guessCharset` y el GB2312 del modo hanzi.
//!
//! No es un port de ZXing (ZXing delega en la JVM): reproduce el
//! comportamiento observable de los decodificadores de la JVM de referencia
//! (OpenJDK 25), incluido cómo sustituyen por U+FFFD las secuencias mal
//! formadas o sin carácter. Las tablas de `src/charset/` las saca de la JVM
//! `tools/CharsetTables.java`, que comprueba antes el modelo de dos bytes de
//! este módulo con todos los pares; la prueba `charset::tests::golden`
//! compara todos los juegos con valores de la JVM
//! (`tests/golden/charsets.txt`).

use std::char::REPLACEMENT_CHARACTER as REPL;

/// Un juego de un byte: el carácter de cada byte (U+FFFD si no tiene), 256
/// u16 en little endian.
type SingleByteTable = [u8; 512];

static CP437: &SingleByteTable = include_bytes!("charset/Cp437.sb");
static ISO8859_2: &SingleByteTable = include_bytes!("charset/ISO8859_2.sb");
static ISO8859_3: &SingleByteTable = include_bytes!("charset/ISO8859_3.sb");
static ISO8859_4: &SingleByteTable = include_bytes!("charset/ISO8859_4.sb");
static ISO8859_5: &SingleByteTable = include_bytes!("charset/ISO8859_5.sb");
static ISO8859_6: &SingleByteTable = include_bytes!("charset/ISO8859_6.sb");
static ISO8859_7: &SingleByteTable = include_bytes!("charset/ISO8859_7.sb");
static ISO8859_8: &SingleByteTable = include_bytes!("charset/ISO8859_8.sb");
static ISO8859_9: &SingleByteTable = include_bytes!("charset/ISO8859_9.sb");
static ISO8859_11: &SingleByteTable = include_bytes!("charset/ISO8859_11.sb");
static ISO8859_13: &SingleByteTable = include_bytes!("charset/ISO8859_13.sb");
static ISO8859_15: &SingleByteTable = include_bytes!("charset/ISO8859_15.sb");
static ISO8859_16: &SingleByteTable = include_bytes!("charset/ISO8859_16.sb");
static CP1250: &SingleByteTable = include_bytes!("charset/Cp1250.sb");
static CP1251: &SingleByteTable = include_bytes!("charset/Cp1251.sb");
static CP1252: &SingleByteTable = include_bytes!("charset/Cp1252.sb");
static CP1256: &SingleByteTable = include_bytes!("charset/Cp1256.sb");

// Juegos de dos bytes (formato en `DoubleByte::table`).
static SJIS: &[u8] = include_bytes!("charset/SJIS.db");
static GB2312: &[u8] = include_bytes!("charset/GB2312.db");
static EUC_KR: &[u8] = include_bytes!("charset/EUC_KR.db");
static BIG5: &[u8] = include_bytes!("charset/Big5.db");

/// Juego de un byte de `CharacterSetECI`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SingleByte {
    Cp437,
    Iso8859_2,
    Iso8859_3,
    Iso8859_4,
    Iso8859_5,
    Iso8859_6,
    Iso8859_7,
    Iso8859_8,
    Iso8859_9,
    Iso8859_11,
    Iso8859_13,
    Iso8859_15,
    Iso8859_16,
    Cp1250,
    Cp1251,
    Cp1252,
    Cp1256,
}

impl SingleByte {
    fn table(self) -> &'static SingleByteTable {
        match self {
            SingleByte::Cp437 => CP437,
            SingleByte::Iso8859_2 => ISO8859_2,
            SingleByte::Iso8859_3 => ISO8859_3,
            SingleByte::Iso8859_4 => ISO8859_4,
            SingleByte::Iso8859_5 => ISO8859_5,
            SingleByte::Iso8859_6 => ISO8859_6,
            SingleByte::Iso8859_7 => ISO8859_7,
            SingleByte::Iso8859_8 => ISO8859_8,
            SingleByte::Iso8859_9 => ISO8859_9,
            SingleByte::Iso8859_11 => ISO8859_11,
            SingleByte::Iso8859_13 => ISO8859_13,
            SingleByte::Iso8859_15 => ISO8859_15,
            SingleByte::Iso8859_16 => ISO8859_16,
            SingleByte::Cp1250 => CP1250,
            SingleByte::Cp1251 => CP1251,
            SingleByte::Cp1252 => CP1252,
            SingleByte::Cp1256 => CP1256,
        }
    }

    /// `sun.nio.cs.SingleByte`: cada byte es un carácter (U+FFFD si no
    /// tiene).
    fn decode(self, bytes: &[u8]) -> String {
        let table = self.table();
        bytes
            .iter()
            .map(|&b| unit_to_char(u16_at(table, 2 * b as usize)))
            .collect()
    }
}

/// Juego de dos bytes (`sun.nio.cs.DoubleByte`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DoubleByte {
    /// `SJIS` (Shift_JIS: JIS X 0201 y JIS X 0208).
    ShiftJis,
    /// `GB2312` (EUC-CN).
    Gb2312,
    /// `EUC_KR`.
    EucKr,
    /// `Big5`.
    Big5,
}

impl DoubleByte {
    /// La tabla de `tools/CharsetTables.java`: `b2_min` y `b2_max`; 256 u16
    /// LE con el carácter de cada byte suelto (U+FFFD si no tiene, también
    /// los iniciales); 256 u8 con la fila de cada byte inicial (0xFF si no lo
    /// es); y las filas, del segundo byte `b2_min` a `b2_max`, en u16 LE
    /// (U+FFFD si el par no tiene carácter).
    fn table(self) -> &'static [u8] {
        match self {
            DoubleByte::ShiftJis => SJIS,
            DoubleByte::Gb2312 => GB2312,
            DoubleByte::EucKr => EUC_KR,
            DoubleByte::Big5 => BIG5,
        }
    }

    /// `DoubleByte.Decoder.decode(byte[], int, int, char[])` con sustitución:
    /// un byte con carácter propio es ese carácter; si no, se mira el
    /// siguiente: si el par tiene carácter, ese; si no, U+FFFD, y el segundo
    /// byte se vuelve a leer si el primero no era inicial o el segundo es
    /// inicial o tiene carácter propio (malformado de longitud 1; si no, los
    /// dos bytes son un único carácter sin correspondencia). Un byte sin
    /// carácter al final es U+FFFD.
    fn decode(self, bytes: &[u8]) -> String {
        let table = self.table();
        let b2_min = table[0] as usize;
        let b2_max = table[1] as usize;
        let single = |b: u8| u16_at(table, 2 + 2 * b as usize);
        let rows = &table[2 + 512..2 + 512 + 256];
        let pairs = &table[2 + 512 + 256..];
        let row_len = b2_max - b2_min + 1;
        let is_lead = |b: u8| rows[b as usize] != 0xFF;
        let pair = |b1: u8, b2: u8| {
            let b2 = b2 as usize;
            if (b2_min..=b2_max).contains(&b2) {
                u16_at(
                    pairs,
                    2 * (rows[b1 as usize] as usize * row_len + b2 - b2_min),
                )
            } else {
                REPL_UNIT
            }
        };

        let mut out = String::with_capacity(bytes.len());
        let mut i = 0;
        while i < bytes.len() {
            let b1 = bytes[i];
            i += 1;
            let mut c = single(b1);
            if c == REPL_UNIT && i < bytes.len() {
                let b2 = bytes[i];
                i += 1;
                if is_lead(b1) {
                    c = pair(b1, b2);
                }
                if c == REPL_UNIT && (!is_lead(b1) || is_lead(b2) || single(b2) != REPL_UNIT) {
                    i -= 1;
                }
            }
            out.push(unit_to_char(c));
        }
        out
    }
}

/// Un juego de caracteres de la JVM.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Charset {
    /// `ISO-8859-1`: cada byte es el carácter del mismo número.
    Iso8859_1,
    /// `US-ASCII`: los bytes de 0x80 en adelante son U+FFFD.
    UsAscii,
    /// `UTF-8`, con la sustitución de `java.lang.String`.
    Utf8,
    /// `UTF-16`: BOM opcional al principio (si no hay, big endian).
    Utf16,
    /// `UTF-16BE` (`UnicodeBigUnmarked`): sin BOM; U+FEFF es un carácter.
    Utf16Be,
    SingleByte(SingleByte),
    DoubleByte(DoubleByte),
    /// `GB18030` (la de 2022, la de la JVM desde Java 21).
    Gb18030,
}

/// U+FFFD como unidad UTF-16.
const REPL_UNIT: u16 = 0xFFFD;

fn u16_at(table: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([table[offset], table[offset + 1]])
}

/// Las tablas solo tienen caracteres del plano básico fuera de los
/// sustitutos; por si acaso, cualquier otra cosa es U+FFFD.
fn unit_to_char(unit: u16) -> char {
    char::from_u32(u32::from(unit)).unwrap_or(REPL)
}

impl Charset {
    pub(crate) const ISO_8859_1: Charset = Charset::Iso8859_1;
    pub(crate) const UTF_8: Charset = Charset::Utf8;
    pub(crate) const UTF_16: Charset = Charset::Utf16;
    pub(crate) const SHIFT_JIS: Charset = Charset::DoubleByte(DoubleByte::ShiftJis);
    pub(crate) const GB2312: Charset = Charset::DoubleByte(DoubleByte::Gb2312);

    /// `new String(bytes, charset)`.
    pub(crate) fn decode(self, bytes: &[u8]) -> String {
        match self {
            Charset::Iso8859_1 => bytes.iter().map(|&b| char::from(b)).collect(),
            Charset::UsAscii => bytes
                .iter()
                .map(|&b| if b < 0x80 { char::from(b) } else { REPL })
                .collect(),
            Charset::Utf8 => decode_utf8(bytes),
            Charset::Utf16 => decode_utf16(bytes, None),
            Charset::Utf16Be => decode_utf16(bytes, Some(false)),
            Charset::SingleByte(sb) => sb.decode(bytes),
            Charset::DoubleByte(db) => db.decode(bytes),
            Charset::Gb18030 => crate::gb18030::decode(bytes),
        }
    }
}

fn is_continuation(b: u8) -> bool {
    (b & 0xC0) == 0x80
}

/// UTF-8 como `new String(bytes, UTF_8)` de OpenJDK: cada secuencia mal
/// formada es un U+FFFD, y se vuelve a leer desde el primer byte que no
/// puede ser parte de ella. A diferencia de `String::from_utf8_lossy`, un
/// sustituto codificado (ED A0 80…) es un solo U+FFFD, y una secuencia
/// cortada al final es un solo U+FFFD aunque tenga varios bytes.
fn decode_utf8(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len());
    let n = bytes.len();
    let mut sp = 0;
    while sp < n {
        let b1 = bytes[sp];
        sp += 1;
        if b1 < 0x80 {
            out.push(char::from(b1));
        } else if (0xC2..=0xDF).contains(&b1) {
            // Dos bytes.
            if sp < n {
                let b2 = bytes[sp];
                sp += 1;
                if !is_continuation(b2) {
                    out.push(REPL);
                    sp -= 1;
                } else {
                    let c = ((u32::from(b1) & 0x1F) << 6) | (u32::from(b2) & 0x3F);
                    out.push(char::from_u32(c).unwrap_or(REPL));
                }
                continue;
            }
            out.push(REPL);
            break;
        } else if (b1 >> 4) == 0xE {
            // Tres bytes.
            let overlong = |b2: u8| b1 == 0xE0 && (b2 & 0xE0) == 0x80;
            if sp + 1 < n {
                let b2 = bytes[sp];
                let b3 = bytes[sp + 1];
                sp += 2;
                if overlong(b2) || !is_continuation(b2) || !is_continuation(b3) {
                    out.push(REPL);
                    // Se vuelve a leer desde b2 (si no podía seguir a b1) o
                    // desde b3.
                    sp -= 2;
                    if !(overlong(b2) || !is_continuation(b2)) {
                        sp += 1;
                    }
                } else {
                    let c = ((u32::from(b1) & 0x0F) << 12)
                        | ((u32::from(b2) & 0x3F) << 6)
                        | (u32::from(b3) & 0x3F);
                    // Los sustitutos son un único carácter mal formado.
                    out.push(char::from_u32(c).unwrap_or(REPL));
                }
                continue;
            }
            if sp < n && (overlong(bytes[sp]) || !is_continuation(bytes[sp])) {
                out.push(REPL);
                continue;
            }
            out.push(REPL);
            break;
        } else if (b1 >> 3) == 0x1E {
            // Cuatro bytes (F0-F7).
            let bad_second = |b2: u8| {
                b1 > 0xF4
                    || (b1 == 0xF0 && !(0x90..=0xBF).contains(&b2))
                    || (b1 == 0xF4 && (b2 & 0xF0) != 0x80)
                    || !is_continuation(b2)
            };
            if sp + 2 < n {
                let b2 = bytes[sp];
                let b3 = bytes[sp + 1];
                let b4 = bytes[sp + 2];
                sp += 3;
                let uc = ((u32::from(b1) & 0x07) << 18)
                    | ((u32::from(b2) & 0x3F) << 12)
                    | ((u32::from(b3) & 0x3F) << 6)
                    | (u32::from(b4) & 0x3F);
                if !is_continuation(b2)
                    || !is_continuation(b3)
                    || !is_continuation(b4)
                    || !(0x10000..=0x10FFFF).contains(&uc)
                {
                    out.push(REPL);
                    // Longitud de lo mal formado: 1, 2 o 3 bytes.
                    sp -= 3;
                    if !bad_second(b2) {
                        sp += 1;
                        if is_continuation(b3) {
                            sp += 1;
                        }
                    }
                } else {
                    out.push(char::from_u32(uc).unwrap_or(REPL));
                }
                continue;
            }
            if b1 > 0xF4 || (sp < n && bad_second(bytes[sp])) {
                out.push(REPL);
                continue;
            }
            sp += 1;
            out.push(REPL);
            if sp < n && !is_continuation(bytes[sp]) {
                continue;
            }
            break;
        } else {
            out.push(REPL);
        }
    }
    out
}

/// UTF-16 como `sun.nio.cs.UnicodeDecoder` con sustitución. `little`:
/// `None` para `UTF-16` (un BOM al principio decide el orden; si no hay,
/// big endian); `Some(little)` fija el orden sin mirar el BOM (`UTF-16BE`
/// es `Some(false)`). Un BOM que no está al principio es un carácter.
///
/// Un sustituto alto seguido de algo que no es un sustituto bajo es un
/// único U+FFFD de 4 bytes; un sustituto bajo suelto, uno de 2; lo que
/// sobra al final (un byte suelto o un sustituto alto sin pareja), uno solo.
fn decode_utf16(bytes: &[u8], little: Option<bool>) -> String {
    let mut out = String::with_capacity(bytes.len() / 2);
    let mut order = little;
    let mut i = 0;
    let unit = |i: usize, little: bool| {
        if little {
            u16::from_le_bytes([bytes[i], bytes[i + 1]])
        } else {
            u16::from_be_bytes([bytes[i], bytes[i + 1]])
        }
    };
    while bytes.len() - i > 1 {
        let little = match order {
            Some(little) => little,
            None => {
                // Interpretación del BOM.
                let c = unit(i, false);
                if c == 0xFEFF {
                    order = Some(false);
                    i += 2;
                    continue;
                } else if c == 0xFFFE {
                    order = Some(true);
                    i += 2;
                    continue;
                }
                order = Some(false);
                false
            }
        };
        let c = unit(i, little);
        i += 2;
        if (0xD800..=0xDBFF).contains(&c) {
            // Sustituto alto.
            if bytes.len() - i < 2 {
                // Sin pareja: lo que queda, de una vez.
                out.push(REPL);
                return out;
            }
            let c2 = unit(i, little);
            i += 2;
            if (0xDC00..=0xDFFF).contains(&c2) {
                let cp = 0x10000 + ((u32::from(c) - 0xD800) << 10) + (u32::from(c2) - 0xDC00);
                out.push(char::from_u32(cp).unwrap_or(REPL));
            } else {
                out.push(REPL);
            }
        } else if (0xDC00..=0xDFFF).contains(&c) {
            // Sustituto bajo suelto.
            out.push(REPL);
        } else {
            out.push(unit_to_char(c));
        }
    }
    if i < bytes.len() {
        // Un byte suelto al final.
        out.push(REPL);
    }
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Los juegos de `tests/golden/charsets.txt`, por su nombre en ZXing.
    pub(crate) fn by_name(name: &str) -> Option<Charset> {
        Some(match name {
            "ISO8859_1" => Charset::Iso8859_1,
            "ASCII" => Charset::UsAscii,
            "UTF8" => Charset::Utf8,
            "UTF-16" => Charset::Utf16,
            "UnicodeBigUnmarked" => Charset::Utf16Be,
            "Cp437" => Charset::SingleByte(SingleByte::Cp437),
            "ISO8859_2" => Charset::SingleByte(SingleByte::Iso8859_2),
            "ISO8859_3" => Charset::SingleByte(SingleByte::Iso8859_3),
            "ISO8859_4" => Charset::SingleByte(SingleByte::Iso8859_4),
            "ISO8859_5" => Charset::SingleByte(SingleByte::Iso8859_5),
            "ISO8859_6" => Charset::SingleByte(SingleByte::Iso8859_6),
            "ISO8859_7" => Charset::SingleByte(SingleByte::Iso8859_7),
            "ISO8859_8" => Charset::SingleByte(SingleByte::Iso8859_8),
            "ISO8859_9" => Charset::SingleByte(SingleByte::Iso8859_9),
            "ISO8859_11" => Charset::SingleByte(SingleByte::Iso8859_11),
            "ISO8859_13" => Charset::SingleByte(SingleByte::Iso8859_13),
            "ISO8859_15" => Charset::SingleByte(SingleByte::Iso8859_15),
            "ISO8859_16" => Charset::SingleByte(SingleByte::Iso8859_16),
            "Cp1250" => Charset::SingleByte(SingleByte::Cp1250),
            "Cp1251" => Charset::SingleByte(SingleByte::Cp1251),
            "Cp1252" => Charset::SingleByte(SingleByte::Cp1252),
            "Cp1256" => Charset::SingleByte(SingleByte::Cp1256),
            "SJIS" => Charset::SHIFT_JIS,
            "GB2312" => Charset::GB2312,
            "EUC_KR" => Charset::DoubleByte(DoubleByte::EucKr),
            "Big5" => Charset::DoubleByte(DoubleByte::Big5),
            "GB18030" => Charset::Gb18030,
            _ => return None,
        })
    }

    /// xorshift64*, el de `tools/CharsetTables.java` (y `tests/golden.rs`).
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
    }

    /// Las familias de `CharsetTables.Family`, llamando a `f` con cada caso.
    fn for_each_case(family: &str, mut f: impl FnMut(&[u8])) -> usize {
        let mut count = 0;
        let mut call = |bytes: &[u8]| {
            count += 1;
            f(bytes)
        };
        match family {
            "single" => (0..=255u8).for_each(|b| call(&[b])),
            "pairs" => {
                for b1 in 0..=255u8 {
                    for b2 in 0..=255u8 {
                        call(&[b1, b2]);
                    }
                }
            }
            "triples" => {
                for b1 in 0..=255u8 {
                    for b2 in 0..=255u8 {
                        for b3 in 0..=255u8 {
                            call(&[b1, b2, b3]);
                        }
                    }
                }
            }
            "gb4" => {
                for b1 in 0x81..=0xFEu8 {
                    for b2 in 0x30..=0x39u8 {
                        for b3 in 0x81..=0xFEu8 {
                            for b4 in 0x30..=0x39u8 {
                                call(&[b1, b2, b3, b4]);
                            }
                        }
                    }
                }
            }
            "rand" | "high" | "cont" => {
                let k = ["rand", "high", "cont"]
                    .iter()
                    .position(|&n| n == family)
                    .unwrap() as u64;
                let mut r = Rng(0x5EED_0001 + k);
                let mut bytes = Vec::with_capacity(12);
                for _ in 0..20000 {
                    let len = 1 + r.below(12) as usize;
                    bytes.clear();
                    for _ in 0..len {
                        let v = r.next();
                        let b = ((v >> 32) & 0xFF) as u8;
                        bytes.push(match k {
                            1 if !v.is_multiple_of(4) => b | 0x80,
                            1 => b & 0x7F,
                            2 => match v % 3 {
                                0 => 0x80 | (b & 0x3F),
                                1 => 0xC0 | (b & 0x3F),
                                _ => b & 0x7F,
                            },
                            _ => b,
                        });
                    }
                    call(&bytes);
                }
            }
            _ => panic!("familia desconocida: {family}"),
        }
        count
    }

    const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const FNV_PRIME: u64 = 0x0100_0000_01b3;

    fn fnv(h: u64, b: u8) -> u64 {
        (h ^ u64::from(b)).wrapping_mul(FNV_PRIME)
    }

    fn hash_string(mut h: u64, s: &str) -> u64 {
        for unit in s.encode_utf16() {
            h = fnv(h, (unit & 0xFF) as u8);
            h = fnv(h, (unit >> 8) as u8);
        }
        h = fnv(h, 0xFF);
        fnv(h, 0xFF)
    }

    /// Cada juego y familia da el mismo hash que la JVM. Con
    /// `UNBOUND_QR_CHARSET_GOLDEN=<archivo>` se usa otro archivo (el de
    /// `CharsetTables.java golden … --exhaustive`, en `--release`).
    #[test]
    fn golden() {
        let path = std::env::var("UNBOUND_QR_CHARSET_GOLDEN").unwrap_or_else(|_| {
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden/charsets.txt").to_string()
        });
        let golden = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("no se puede leer {path}: {e}"));
        let mut checked = 0;
        let mut failures = Vec::new();
        for line in golden.lines() {
            if line.starts_with('#') || line.trim().is_empty() {
                continue;
            }
            let fields: Vec<&str> = line.split_whitespace().collect();
            let [name, family, cases, want] = fields[..] else {
                panic!("línea mal formada: {line}");
            };
            let charset = by_name(name).unwrap_or_else(|| panic!("juego desconocido: {name}"));
            let mut h = FNV_OFFSET;
            let count = for_each_case(family, |bytes| h = hash_string(h, &charset.decode(bytes)));
            assert_eq!(cases.parse::<usize>().unwrap(), count, "{line}");
            if format!("{h:016x}") != want {
                failures.push(format!("{name} {family}"));
            }
            checked += 1;
        }
        assert!(checked > 0, "{path} sin casos");
        assert!(failures.is_empty(), "distintos de la JVM: {failures:?}");
    }

    #[test]
    fn examples() {
        assert_eq!(
            "\u{ff61}\u{ff62}\u{ff63}\u{ff90}",
            Charset::SHIFT_JIS.decode(&[0xA1, 0xA2, 0xA3, 0xD0])
        );
        assert_eq!("金魚", Charset::SHIFT_JIS.decode(&[0x8b, 0xe0, 0x8b, 0x9b]));
        assert_eq!("\u{fffd}\u{20}", Charset::SHIFT_JIS.decode(&[0x81, 0x20]));
        assert_eq!("\u{fffd}", Charset::SHIFT_JIS.decode(&[0x81, 0xFD]));
        assert_eq!("\u{fffd}", Charset::Utf8.decode(&[0xED, 0xA0, 0x80]));
        assert_eq!("\u{fffd}", Charset::Utf8.decode(&[0xE0, 0xA0]));
        assert_eq!(
            "\u{fffd}\u{fffd}\u{fffd}\u{fffd}",
            Charset::Utf8.decode(&[0xF5, 0x80, 0x80, 0x80])
        );
        assert_eq!("\u{fffd}\u{fffd}", Charset::Utf8.decode(&[0xC0, 0x80]));
        assert_eq!(
            "A\u{feff}",
            Charset::Utf16.decode(&[0xFE, 0xFF, 0x00, 0x41, 0xFE, 0xFF])
        );
        assert_eq!(
            "A\u{feff}",
            Charset::Utf16.decode(&[0xFF, 0xFE, 0x41, 0x00, 0xFF, 0xFE])
        );
        assert_eq!("A\u{fffd}", Charset::Utf16.decode(&[0x00, 0x41, 0x00]));
        assert_eq!("\u{fffd}", Charset::Utf16.decode(&[0xD8, 0x00, 0x00, 0x41]));
        assert_eq!(
            "\u{fffd}A",
            Charset::Utf16.decode(&[0xDC, 0x00, 0x00, 0x41])
        );
        assert_eq!("", Charset::Utf16.decode(&[0xFF, 0xFE]));
        assert_eq!(
            "\u{feff}A",
            Charset::Utf16Be.decode(&[0xFE, 0xFF, 0x00, 0x41])
        );
        assert_eq!(
            "\u{fffe}A",
            Charset::Utf16Be.decode(&[0xFF, 0xFE, 0x00, 0x41])
        );
    }
}
