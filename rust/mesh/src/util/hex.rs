// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
//! Hexadecimal en minúsculas, sin separadores (`Hex` de meshcore).

use crate::error::{Error, Result};
use crate::util::java;

const DIGITS: &[u8; 16] = b"0123456789abcdef";

pub fn encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push(DIGITS[(b >> 4) as usize] as char);
        out.push(DIGITS[(b & 0x0F) as usize] as char);
    }
    out
}

/// Decodifica hex con la semántica de `Character.digit(c, 16)` de Java (que
/// también acepta dígitos Unicode y letras de ancho completo).
pub fn decode(hex: &str) -> Result<Vec<u8>> {
    let units: Vec<u16> = hex.encode_utf16().collect();
    if !units.len().is_multiple_of(2) {
        return Err(Error::InvalidArgument("hex de longitud impar".into()));
    }
    let mut out = Vec::with_capacity(units.len() / 2);
    for pair in units.chunks(2) {
        let hi = java::digit16(pair[0]);
        let lo = java::digit16(pair[1]);
        if hi < 0 || lo < 0 {
            return Err(Error::InvalidArgument("carácter no hexadecimal".into()));
        }
        out.push(((hi << 4) | lo) as u8);
    }
    Ok(out)
}

/// true si la cadena tiene exactamente `chars` dígitos hexadecimales ASCII.
pub fn is_hex(s: &str, chars: usize) -> bool {
    s.len() == chars && s.bytes().all(|c| c.is_ascii_hexdigit())
}

/// Decodifica hex que ya se sabe válido y de N bytes.
pub(crate) fn decode_array<const N: usize>(hex: &str) -> Result<[u8; N]> {
    let v = decode(hex)?;
    v.try_into()
        .map_err(|_| Error::InvalidArgument("longitud hex inesperada".into()))
}
