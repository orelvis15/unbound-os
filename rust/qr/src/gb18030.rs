// SPDX-License-Identifier: Apache-2.0
//! GB18030 como `new String(bytes, "GB18030")` de OpenJDK 25 (la versión
//! 2022 de la norma, la de la JVM desde Java 21), para el ECI 29.
//!
//! La tabla `src/charset/GB18030.gb` la saca de la JVM
//! `tools/CharsetTables.java`, que antes comprueba este mismo modelo con
//! todos los bytes, todos los pares, todas las secuencias de cuatro bytes y
//! 60 000 secuencias al azar.

use std::char::REPLACEMENT_CHARACTER as REPL;

/// Pares (126 filas de primer byte 81-FE por 191 segundos bytes 40-FE, u16
/// LE; el hueco de 7F es U+FFFD), número de tramos (u16 LE) y tramos de
/// cuatro bytes del plano básico (índice lineal inicial y carácter inicial,
/// u16 LE cada uno).
static TABLE: &[u8] = include_bytes!("charset/GB18030.gb");

const PAIRS_LEN: usize = 126 * 191 * 2;
/// Último índice lineal de cuatro bytes que va al plano básico.
const BMP_MAX: u32 = 0x99FB;

fn u16_at(offset: usize) -> u16 {
    u16::from_le_bytes([TABLE[offset], TABLE[offset + 1]])
}

fn pair(b1: u8, b2: u8) -> char {
    let index = (usize::from(b1) - 0x81) * 191 + (usize::from(b2) - 0x40);
    char::from_u32(u32::from(u16_at(2 * index))).unwrap_or(REPL)
}

/// El carácter del índice lineal `off` (≤ `BMP_MAX`): el del tramo que lo
/// contiene, más la distancia al principio del tramo.
fn bmp(off: u32) -> char {
    let runs = usize::from(u16_at(PAIRS_LEN));
    let run = |i: usize| {
        let at = PAIRS_LEN + 2 + 4 * i;
        (u32::from(u16_at(at)), u32::from(u16_at(at + 2)))
    };
    // El último tramo que empieza en `off` o antes (el primero empieza en 0).
    let (mut lo, mut hi) = (0, runs - 1);
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if run(mid).0 <= off {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let (start, c) = run(lo);
    char::from_u32(c + (off - start)).unwrap_or(REPL)
}

/// `sun.nio.cs.GB18030.Decoder` con sustitución: ASCII; 0x80 y 0xFF sueltos
/// son U+FFFD; un byte inicial al final, U+FFFD; con segundo byte menor que
/// 0x30, U+FFFD de un byte; con segundo byte 30-39, secuencia de cuatro
/// (si no caben, un U+FFFD con lo que queda; tercer byte fuera de 81-FE,
/// U+FFFD de tres bytes; cuarto fuera de 30-39, U+FFFD de cuatro); con
/// segundo byte 3A-3F, 7F o FF, U+FFFD de dos; si no, el par de la tabla.
pub(crate) fn decode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len());
    let n = bytes.len();
    let mut i = 0;
    while i < n {
        let b1 = bytes[i];
        if b1 < 0x80 {
            out.push(char::from(b1));
            i += 1;
            continue;
        }
        if b1 == 0x80 || b1 == 0xFF {
            out.push(REPL);
            i += 1;
            continue;
        }
        if n - i < 2 {
            out.push(REPL);
            break;
        }
        let b2 = bytes[i + 1];
        if b2 < 0x30 {
            out.push(REPL);
            i += 1;
            continue;
        }
        if b2 <= 0x39 {
            if n - i < 4 {
                out.push(REPL);
                break;
            }
            let b3 = bytes[i + 2];
            if !(0x81..=0xFE).contains(&b3) {
                out.push(REPL);
                i += 3;
                continue;
            }
            let b4 = bytes[i + 3];
            i += 4;
            if !(0x30..=0x39).contains(&b4) {
                out.push(REPL);
                continue;
            }
            let off = (((u32::from(b1) - 0x81) * 10 + (u32::from(b2) - 0x30)) * 126
                + u32::from(b3)
                - 0x81)
                * 10
                + u32::from(b4)
                - 0x30;
            if off <= BMP_MAX {
                out.push(bmp(off));
            } else if (0x2E248..0x12E248).contains(&off) {
                out.push(char::from_u32(off - 0x1E248).unwrap_or(REPL));
            } else {
                out.push(REPL);
            }
            continue;
        }
        i += 2;
        if b2 == 0x7F || b2 == 0xFF || b2 < 0x40 {
            out.push(REPL);
            continue;
        }
        out.push(pair(b1, b2));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn examples() {
        assert_eq!("\u{80}", decode(&[0x81, 0x30, 0x81, 0x30]));
        assert_eq!("\u{10000}", decode(&[0x90, 0x30, 0x81, 0x30]));
        assert_eq!("\u{10ffff}", decode(&[0xE3, 0x32, 0x9A, 0x35]));
        assert_eq!("\u{fffd}", decode(&[0xE3, 0x32, 0x9A, 0x36]));
        assert_eq!("\u{ffff}", decode(&[0x84, 0x31, 0xA4, 0x39]));
        assert_eq!("\u{fffd}", decode(&[0x84, 0x31, 0xA5, 0x30]));
        assert_eq!("\u{fffd} ", decode(&[0x81, 0x20]));
        assert_eq!("\u{fffd}", decode(&[0x81, 0x7F]));
        assert_eq!("\u{fffd}0", decode(&[0x81, 0x30, 0x20, 0x30]));
        assert_eq!("\u{fffd}", decode(&[0x81, 0x30, 0x41]));
        assert_eq!("\u{fffd}A", decode(&[0x81, 0x3A, 0x41]));
        // 啊 es B0A1.
        assert_eq!("\u{554a}", decode(&[0xB0, 0xA1]));
    }
}
