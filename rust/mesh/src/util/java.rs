// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
//! Semántica exacta de la biblioteca estándar de Java donde meshcore depende de
//! ella: decodificación UTF-8 con sustitución, clases de caracteres, `String.hashCode`
//! y el orden de iteración de `HashMap<String, V>`. Las tablas salen de JDK 21
//! (`Character.digit`, `isLetterOrDigit`, `isWhitespace`, `isSpaceChar`).

const REPL: u16 = 0xFFFD;

/// `new String(bytes, UTF_8)`: idéntico a `String.decodeUTF8_UTF16` de JDK 21
/// (cada secuencia mal formada se sustituye por U+FFFD con las mismas longitudes).
pub fn decode_utf8(src: &[u8]) -> String {
    if let Ok(s) = std::str::from_utf8(src) {
        return s.to_owned();
    }
    let mut dst: Vec<u16> = Vec::with_capacity(src.len());
    let sl = src.len();
    let mut sp = 0usize;
    let sb = |i: usize| src[i] as i8 as i32;
    while sp < sl {
        let b1 = sb(sp);
        sp += 1;
        if b1 >= 0 {
            dst.push(b1 as u16);
        } else if (b1 >> 5) == -2 && (b1 & 0x1e) != 0 {
            if sp < sl {
                let b2 = sb(sp);
                sp += 1;
                if is_not_continuation(b2) {
                    dst.push(REPL);
                    sp -= 1;
                } else {
                    dst.push(decode2(b1, b2));
                }
                continue;
            }
            dst.push(REPL);
            break;
        } else if (b1 >> 4) == -2 {
            if sp + 1 < sl {
                let b2 = sb(sp);
                let b3 = sb(sp + 1);
                sp += 2;
                if is_malformed3(b1, b2, b3) {
                    dst.push(REPL);
                    sp -= 3;
                    sp += malformed3(src, sp);
                } else {
                    let c = decode3(b1, b2, b3);
                    if (0xD800..=0xDFFF).contains(&c) {
                        dst.push(REPL);
                    } else {
                        dst.push(c);
                    }
                }
                continue;
            }
            if sp < sl && is_malformed3_2(b1, sb(sp)) {
                dst.push(REPL);
                continue;
            }
            dst.push(REPL);
            break;
        } else if (b1 >> 3) == -2 {
            if sp + 2 < sl {
                let b2 = sb(sp);
                let b3 = sb(sp + 1);
                let b4 = sb(sp + 2);
                sp += 3;
                let uc = decode4(b1, b2, b3, b4);
                if is_malformed4(b2, b3, b4) || !(0x10000..=0x10FFFF).contains(&uc) {
                    dst.push(REPL);
                    sp -= 4;
                    sp += malformed4(src, sp);
                } else {
                    let v = (uc - 0x10000) as u32;
                    dst.push(0xD800 | (v >> 10) as u16);
                    dst.push(0xDC00 | (v & 0x3FF) as u16);
                }
                continue;
            }
            let b1u = b1 & 0xff;
            if b1u > 0xf4 || (sp < sl && is_malformed4_2(b1u, src[sp] as i32)) {
                dst.push(REPL);
                continue;
            }
            sp += 1;
            dst.push(REPL);
            if sp < sl && is_malformed4_3(sb(sp)) {
                continue;
            }
            break;
        } else {
            dst.push(REPL);
        }
    }
    String::from_utf16(&dst).unwrap_or_else(|_| String::from_utf16_lossy(&dst))
}

fn is_not_continuation(b: i32) -> bool {
    (b & 0xc0) != 0x80
}

fn is_malformed3(b1: i32, b2: i32, b3: i32) -> bool {
    (b1 == 0xe0u8 as i8 as i32 && (b2 & 0xe0) == 0x80) || (b2 & 0xc0) != 0x80 || (b3 & 0xc0) != 0x80
}

fn is_malformed3_2(b1: i32, b2: i32) -> bool {
    (b1 == 0xe0u8 as i8 as i32 && (b2 & 0xe0) == 0x80) || (b2 & 0xc0) != 0x80
}

fn is_malformed4(b2: i32, b3: i32, b4: i32) -> bool {
    (b2 & 0xc0) != 0x80 || (b3 & 0xc0) != 0x80 || (b4 & 0xc0) != 0x80
}

fn is_malformed4_2(b1: i32, b2: i32) -> bool {
    (b1 == 0xf0 && !(0x90..=0xbf).contains(&b2))
        || (b1 == 0xf4 && (b2 & 0xf0) != 0x80)
        || (b2 & 0xc0) != 0x80
}

fn is_malformed4_3(b3: i32) -> bool {
    (b3 & 0xc0) != 0x80
}

fn decode2(b1: i32, b2: i32) -> u16 {
    (((b1 << 6) ^ b2) ^ ((0xC0u8 as i8 as i32) << 6 ^ (0x80u8 as i8 as i32))) as u16
}

fn decode3(b1: i32, b2: i32, b3: i32) -> u16 {
    ((b1 << 12)
        ^ (b2 << 6)
        ^ (b3
            ^ (((0xE0u8 as i8 as i32) << 12)
                ^ ((0x80u8 as i8 as i32) << 6)
                ^ (0x80u8 as i8 as i32)))) as u16
}

fn decode4(b1: i32, b2: i32, b3: i32, b4: i32) -> i32 {
    (b1 << 18)
        ^ (b2 << 12)
        ^ (b3 << 6)
        ^ (b4
            ^ (((0xF0u8 as i8 as i32) << 18)
                ^ ((0x80u8 as i8 as i32) << 12)
                ^ ((0x80u8 as i8 as i32) << 6)
                ^ (0x80u8 as i8 as i32)))
}

fn malformed3(src: &[u8], sp: usize) -> usize {
    let b1 = src[sp] as i8 as i32;
    let b2 = src[sp + 1] as i8 as i32;
    if (b1 == 0xe0u8 as i8 as i32 && (b2 & 0xe0) == 0x80) || is_not_continuation(b2) {
        1
    } else {
        2
    }
}

fn malformed4(src: &[u8], sp: usize) -> usize {
    let b1 = src[sp] as i32;
    let b2 = src[sp + 1] as i32;
    if b1 > 0xf4
        || (b1 == 0xf0 && !(0x90..=0xbf).contains(&b2))
        || (b1 == 0xf4 && (b2 & 0xf0) != 0x80)
        || is_not_continuation(b2)
    {
        return 1;
    }
    if is_not_continuation(src[sp + 2] as i8 as i32) {
        return 2;
    }
    3
}

/// Tramos del BMP con `Character.digit(c, 16) >= 0`: (inicio, fin, valor en el inicio).
const DIGIT16: &[(u16, u16, i32)] = &[
    (0x0030, 0x0039, 0),
    (0x0041, 0x0046, 10),
    (0x0061, 0x0066, 10),
    (0x0660, 0x0669, 0),
    (0x06F0, 0x06F9, 0),
    (0x07C0, 0x07C9, 0),
    (0x0966, 0x096F, 0),
    (0x09E6, 0x09EF, 0),
    (0x0A66, 0x0A6F, 0),
    (0x0AE6, 0x0AEF, 0),
    (0x0B66, 0x0B6F, 0),
    (0x0BE6, 0x0BEF, 0),
    (0x0C66, 0x0C6F, 0),
    (0x0CE6, 0x0CEF, 0),
    (0x0D66, 0x0D6F, 0),
    (0x0DE6, 0x0DEF, 0),
    (0x0E50, 0x0E59, 0),
    (0x0ED0, 0x0ED9, 0),
    (0x0F20, 0x0F29, 0),
    (0x1040, 0x1049, 0),
    (0x1090, 0x1099, 0),
    (0x17E0, 0x17E9, 0),
    (0x1810, 0x1819, 0),
    (0x1946, 0x194F, 0),
    (0x19D0, 0x19D9, 0),
    (0x1A80, 0x1A89, 0),
    (0x1A90, 0x1A99, 0),
    (0x1B50, 0x1B59, 0),
    (0x1BB0, 0x1BB9, 0),
    (0x1C40, 0x1C49, 0),
    (0x1C50, 0x1C59, 0),
    (0xA620, 0xA629, 0),
    (0xA8D0, 0xA8D9, 0),
    (0xA900, 0xA909, 0),
    (0xA9D0, 0xA9D9, 0),
    (0xA9F0, 0xA9F9, 0),
    (0xAA50, 0xAA59, 0),
    (0xABF0, 0xABF9, 0),
    (0xFF10, 0xFF19, 0),
    (0xFF21, 0xFF26, 10),
    (0xFF41, 0xFF46, 10),
];

/// `Character.digit(char, 16)`: valor del dígito o −1.
pub fn digit16(c: u16) -> i32 {
    for &(start, end, value) in DIGIT16 {
        if c < start {
            return -1;
        }
        if c <= end {
            return value + i32::from(c - start);
        }
    }
    -1
}

/// `Character.isLetterOrDigit((char) b)` para un octeto (Latin-1).
pub fn is_letter_or_digit_latin1(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, 170 | 181 | 186 | 192..=214 | 216..=246 | 248..=255)
}

/// `Character.isWhitespace(int)`.
pub fn is_whitespace(c: u32) -> bool {
    matches!(
        c,
        0x09..=0x0D | 0x1C..=0x20 | 0x1680 | 0x2000..=0x2006 | 0x2008..=0x200A | 0x2028 | 0x2029 | 0x205F | 0x3000
    )
}

/// `Character.isSpaceChar(int)`.
pub fn is_space_char(c: u32) -> bool {
    matches!(
        c,
        0x20 | 0xA0 | 0x1680 | 0x2000..=0x200A | 0x2028 | 0x2029 | 0x202F | 0x205F | 0x3000
    )
}

/// `String.strip()`.
pub fn strip(s: &str) -> &str {
    s.trim_matches(|c: char| is_whitespace(c as u32))
}

/// `String.isBlank()` de Java 11.
pub fn is_blank(s: &str) -> bool {
    s.chars().all(|c| is_whitespace(c as u32))
}

/// `isBlank()` de Kotlin: espacios según isWhitespace o isSpaceChar (por unidad UTF-16).
pub fn is_blank_kotlin(s: &str) -> bool {
    s.encode_utf16()
        .all(|u| is_whitespace(u32::from(u)) || is_space_char(u32::from(u)))
}

/// `String.hashCode()`.
pub fn string_hash(s: &str) -> i32 {
    let mut h: i32 = 0;
    for u in s.encode_utf16() {
        h = h.wrapping_mul(31).wrapping_add(i32::from(u));
    }
    h
}

/// `HashMap<String, V>` de Java con su orden de iteración: tabla de potencia de
/// dos, `hash ^ (hash >>> 16)`, colisiones en orden de inserción y división
/// lo/hi al crecer (factor de carga 0,75). No reproduce la conversión a árbol
/// de un cubo con 8 o más colisiones en tablas de 64 o más (imposible en la
/// práctica con identificadores aleatorios); en ese caso el orden sigue siendo
/// el de inserción dentro del cubo.
#[derive(Debug, Clone)]
pub struct JavaStringHashMap<V> {
    table: Vec<Vec<(String, i32, V)>>,
    size: usize,
    threshold: usize,
    initial_capacity: usize,
}

impl<V> Default for JavaStringHashMap<V> {
    fn default() -> Self {
        Self::new()
    }
}

fn spread(s: &str) -> i32 {
    let h = string_hash(s);
    h ^ ((h as u32) >> 16) as i32
}

impl<V> JavaStringHashMap<V> {
    pub fn new() -> Self {
        Self::with_capacity(16)
    }

    /// `new HashMap<>(initialCapacity)`: la tabla se crea en el primer `put` con
    /// la potencia de dos ≥ `initial_capacity`.
    pub fn with_capacity(initial_capacity: usize) -> Self {
        let cap = initial_capacity.max(1).next_power_of_two();
        JavaStringHashMap {
            table: Vec::new(),
            size: 0,
            threshold: 0,
            initial_capacity: cap,
        }
    }

    /// `new HashSet<>(c)` / `new HashMap<>(m)`: capacidad para `c.size()` y
    /// copia en el orden de iteración del original.
    pub fn copy_of(other: &Self) -> Self
    where
        V: Clone,
    {
        let n = ((other.size as f32 / 0.75f32) as usize + 1).max(16);
        let mut out = Self::with_capacity(n);
        for (k, v) in other.iter() {
            out.insert(k.to_string(), v.clone());
        }
        out
    }

    pub fn len(&self) -> usize {
        self.size
    }

    pub fn is_empty(&self) -> bool {
        self.size == 0
    }

    fn index(&self, hash: i32) -> usize {
        (hash as u32 as usize) & (self.table.len() - 1)
    }

    fn resize(&mut self) {
        let old_cap = self.table.len();
        let new_cap = if old_cap == 0 {
            self.initial_capacity
        } else {
            old_cap * 2
        };
        self.threshold = new_cap * 3 / 4;
        let old = std::mem::take(&mut self.table);
        let mut table: Vec<Vec<(String, i32, V)>> = (0..new_cap).map(|_| Vec::new()).collect();
        for (j, bin) in old.into_iter().enumerate() {
            for e in bin {
                if old_cap == 0 || (e.1 as u32 as usize) & old_cap == 0 {
                    table[j].push(e);
                } else {
                    table[j + old_cap].push(e);
                }
            }
        }
        self.table = table;
    }

    pub fn get(&self, key: &str) -> Option<&V> {
        if self.table.is_empty() {
            return None;
        }
        let h = spread(key);
        self.table[self.index(h)]
            .iter()
            .find(|e| e.1 == h && e.0 == key)
            .map(|e| &e.2)
    }

    pub fn get_mut(&mut self, key: &str) -> Option<&mut V> {
        if self.table.is_empty() {
            return None;
        }
        let h = spread(key);
        let i = self.index(h);
        self.table[i]
            .iter_mut()
            .find(|e| e.1 == h && e.0 == key)
            .map(|e| &mut e.2)
    }

    pub fn contains_key(&self, key: &str) -> bool {
        self.get(key).is_some()
    }

    /// `put`: sustituye el valor sin mover la entrada o la añade al final del cubo.
    pub fn insert(&mut self, key: String, value: V) -> Option<V> {
        if self.table.is_empty() {
            self.resize();
        }
        let h = spread(&key);
        let i = self.index(h);
        if let Some(e) = self.table[i].iter_mut().find(|e| e.1 == h && e.0 == key) {
            return Some(std::mem::replace(&mut e.2, value));
        }
        self.table[i].push((key, h, value));
        if self.table[i].len() >= 9 && self.table.len() < 64 {
            self.resize();
        }
        self.size += 1;
        if self.size > self.threshold {
            self.resize();
        }
        None
    }

    pub fn remove(&mut self, key: &str) -> Option<V> {
        if self.table.is_empty() {
            return None;
        }
        let h = spread(key);
        let i = self.index(h);
        let pos = self.table[i].iter().position(|e| e.1 == h && e.0 == key)?;
        self.size -= 1;
        Some(self.table[i].remove(pos).2)
    }

    /// Claves en el orden de iteración de Java.
    pub fn keys(&self) -> Vec<String> {
        self.table.iter().flatten().map(|e| e.0.clone()).collect()
    }

    pub fn values(&self) -> impl Iterator<Item = &V> {
        self.table.iter().flatten().map(|e| &e.2)
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, &V)> {
        self.table.iter().flatten().map(|e| (e.0.as_str(), &e.2))
    }
}

/// `java.util.Random` (generador congruencial de 48 bits), para la red en memoria
/// y las pruebas reproducibles. Nunca para claves.
#[derive(Debug, Clone)]
pub struct JavaRandom {
    seed: i64,
}

const MULTIPLIER: i64 = 0x5DEECE66D;
const MASK: i64 = (1 << 48) - 1;

impl JavaRandom {
    pub fn new(seed: i64) -> Self {
        JavaRandom {
            seed: (seed ^ MULTIPLIER) & MASK,
        }
    }

    fn next(&mut self, bits: u32) -> i32 {
        self.seed = (self.seed.wrapping_mul(MULTIPLIER).wrapping_add(0xB)) & MASK;
        (self.seed >> (48 - bits)) as i32
    }

    pub fn next_int(&mut self) -> i32 {
        self.next(32)
    }

    /// `nextInt(bound)` con el algoritmo heredado de `java.util.Random`.
    pub fn next_int_bound(&mut self, bound: i32) -> i32 {
        assert!(bound > 0, "bound must be positive");
        let mut r = self.next(31);
        let m = bound - 1;
        if bound & m == 0 {
            r = ((i64::from(bound) * i64::from(r)) >> 31) as i32;
        } else {
            let mut u = r;
            loop {
                r = u % bound;
                if u.wrapping_sub(r).wrapping_add(m) >= 0 {
                    break;
                }
                u = self.next(31);
            }
        }
        r
    }

    pub fn next_long(&mut self) -> i64 {
        (i64::from(self.next(32)) << 32).wrapping_add(i64::from(self.next(32)))
    }

    pub fn next_double(&mut self) -> f64 {
        let hi = i64::from(self.next(26)) << 27;
        let lo = i64::from(self.next(27));
        (hi + lo) as f64 * (1.0f64 / (1u64 << 53) as f64)
    }

    pub fn next_bytes(&mut self, out: &mut [u8]) {
        let mut i = 0;
        let len = out.len();
        while i < len {
            let mut rnd = self.next_int();
            let mut n = (len - i).min(4);
            while n > 0 {
                out[i] = rnd as u8;
                i += 1;
                rnd >>= 8;
                n -= 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_matches_java() {
        assert_eq!(string_hash(""), 0);
        assert_eq!(string_hash("Aa"), 2112);
        assert_eq!(string_hash("BB"), 2112);
        assert_eq!(
            string_hash("0123456789abcdef0123456789abcdef"),
            -1_783_317_168
        );
    }

    #[test]
    fn hashmap_iteration_order_matches_java() {
        // Mismo programa en Java 21: 257 entradas y huella 807974165136089884.
        let mut m: JavaStringHashMap<i64> = JavaStringHashMap::new();
        let mut r = JavaRandom::new(42);
        for i in 0..300i64 {
            let mut b = [0u8; 16];
            r.next_bytes(&mut b);
            m.insert(crate::util::hex::encode(&b), i);
            if i % 7 == 3 {
                let first = m.keys()[0].clone();
                m.remove(&first);
            }
        }
        let mut acc: i64 = 0;
        let keys = m.keys();
        for k in &keys {
            acc = acc.wrapping_mul(31).wrapping_add(*m.get(k).unwrap());
        }
        assert_eq!(keys.len(), 257);
        assert_eq!(acc, 807_974_165_136_089_884);
    }

    #[test]
    fn random_matches_java() {
        // `new Random(42).nextInt()` en cualquier JDK.
        assert_eq!(JavaRandom::new(42).next_int(), -1_170_105_035);
        let mut r = JavaRandom::new(42);
        let mut b = [0u8; 4];
        r.next_bytes(&mut b);
        assert_eq!(i32::from_le_bytes(b), -1_170_105_035);
    }

    #[test]
    fn digits_follow_java() {
        assert_eq!(digit16(u16::from(b'7')), 7);
        assert_eq!(digit16(u16::from(b'f')), 15);
        assert_eq!(digit16(u16::from(b'G')), -1);
        assert_eq!(digit16(0x0663), 3);
        assert_eq!(digit16(0xFF26), 15);
    }

    #[test]
    fn utf8_replacement_like_jdk() {
        assert_eq!(decode_utf8(&[0xED, 0xA0, 0x80]), "\u{FFFD}");
        assert_eq!(decode_utf8(&[0xE2, 0x82]), "\u{FFFD}");
        assert_eq!(decode_utf8(&[0xE2, 0x41]), "\u{FFFD}A");
        assert_eq!(decode_utf8(&[0xC0, 0x80]), "\u{FFFD}\u{FFFD}");
        assert_eq!(decode_utf8(&[0xF0, 0x9F, 0x98, 0x80]), "\u{1F600}");
    }
}
