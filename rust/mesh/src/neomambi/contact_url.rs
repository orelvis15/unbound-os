// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
// Formato portado de freedom-mesh (ContactShareUrl.kt, GPL-3.0-or-later).
//! Tarjeta de contacto para QR:
//! `neomambi://contact?p=<peerId16>&f=<huella64>[&n=<apodo>][&np=<noise64>][&sp=<firma64>]`.
//!
//! La codificación reproduce la de freedom-mesh byte a byte, incluida su
//! peculiaridad: los bytes UTF-8 ≥ 0x80 que en Latin-1 son letras se emiten sin
//! escapar. A diferencia de freedom-mesh, [`ContactUrl::parse_verified`] exige np y
//! comprueba que p = SHA-256(np)[0..8] y f = SHA-256(np).

use super::packet::PeerId;
use crate::util::bytes::{from_utf8, utf8};
use crate::util::{hex, java};

pub const SCHEME: &str = "neomambi://contact";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContactUrl {
    pub peer_id_hex: String,
    pub fingerprint_hex: String,
    pub nickname: String,
    pub noise_key_hex: Option<String>,
    pub signing_key_hex: Option<String>,
}

impl ContactUrl {
    /// Construye la tarjeta propia a partir de las claves públicas.
    pub fn of(
        noise_public_key: &[u8; 32],
        signing_public_key: Option<&[u8; 32]>,
        nickname: Option<&str>,
    ) -> Self {
        let fp = PeerId::fingerprint(noise_public_key);
        ContactUrl {
            peer_id_hex: hex::encode(&fp[..8]),
            fingerprint_hex: hex::encode(&fp),
            nickname: nickname.unwrap_or("").to_string(),
            noise_key_hex: Some(hex::encode(noise_public_key)),
            signing_key_hex: signing_public_key.map(|k| hex::encode(k)),
        }
    }

    pub fn encode(&self) -> String {
        let mut sb = String::from(SCHEME);
        sb.push_str("?p=");
        sb.push_str(&self.peer_id_hex);
        sb.push_str("&f=");
        sb.push_str(&self.fingerprint_hex);
        if !java::is_blank_kotlin(&self.nickname) {
            sb.push_str("&n=");
            sb.push_str(&percent_encode(&self.nickname));
        }
        if let Some(np) = &self.noise_key_hex {
            sb.push_str("&np=");
            sb.push_str(np);
        }
        if let Some(sp) = &self.signing_key_hex {
            sb.push_str("&sp=");
            sb.push_str(sp);
        }
        sb
    }

    /// Análisis tolerante, como freedom-mesh (sin comprobaciones cruzadas). `None` si no es válida.
    pub fn parse(input: &str) -> Option<Self> {
        let t = java::strip(input);
        let prefix = format!("{SCHEME}?");
        let rest = t.strip_prefix(&prefix)?;
        // LinkedHashMap: la última aparición de una clave gana, en la posición de la primera.
        let mut params: Vec<(String, String)> = Vec::new();
        for pair in rest.split('&') {
            let Some(eq) = pair.find('=') else { continue };
            if eq == 0 {
                continue;
            }
            let key = pair[..eq].to_string();
            let value = percent_decode(&pair[eq + 1..]);
            match params.iter_mut().find(|(k, _)| *k == key) {
                Some(entry) => entry.1 = value,
                None => params.push((key, value)),
            }
        }
        let get = |k: &str| {
            params
                .iter()
                .find(|(key, _)| key == k)
                .map(|(_, v)| v.clone())
        };
        let p = lower(get("p"));
        let f = lower(get("f"));
        let np = lower(get("np"));
        let sp = lower(get("sp"));
        let (Some(p), Some(f)) = (p, f) else {
            return None;
        };
        if !hex::is_hex(&p, 16) || !hex::is_hex(&f, 64) {
            return None;
        }
        if np.as_ref().is_some_and(|v| !hex::is_hex(v, 64))
            || sp.as_ref().is_some_and(|v| !hex::is_hex(v, 64))
        {
            return None;
        }
        let n = get("n").unwrap_or_default();
        Some(ContactUrl {
            peer_id_hex: p,
            fingerprint_hex: f,
            nickname: n,
            noise_key_hex: np,
            signing_key_hex: sp,
        })
    }

    /// Análisis estricto de Unbound: exige la clave Noise y comprueba las tres
    /// derivaciones. `None` si algo no cuadra (QR alterado o incompleto).
    pub fn parse_verified(input: &str) -> Option<Self> {
        let c = Self::parse(input)?;
        let nk = c.noise_key()?;
        let fp = PeerId::fingerprint(&nk);
        if hex::encode(&fp) != c.fingerprint_hex || hex::encode(&fp[..8]) != c.peer_id_hex {
            return None;
        }
        Some(c)
    }

    pub fn noise_key(&self) -> Option<[u8; 32]> {
        self.noise_key_hex
            .as_deref()
            .and_then(|h| hex::decode_array::<32>(h).ok())
    }

    pub fn signing_key(&self) -> Option<[u8; 32]> {
        self.signing_key_hex
            .as_deref()
            .and_then(|h| hex::decode_array::<32>(h).ok())
    }
}

/// `toLowerCase(Locale.ROOT)`. Solo importa en cadenas que luego deben ser hex ASCII:
/// cualquier carácter no ASCII hace fallar esa comprobación en ambas versiones.
fn lower(s: Option<String>) -> Option<String> {
    s.map(|s| {
        if s.is_ascii() {
            s.to_ascii_lowercase()
        } else {
            s.to_lowercase()
        }
    })
}

/// Codificación de freedom-mesh: por cada byte UTF-8, el carácter Latin-1 si es
/// letra o dígito (o `-_.~`), si no `%XX`.
pub fn percent_encode(value: &str) -> String {
    let mut sb = String::new();
    for b in utf8(value) {
        if java::is_letter_or_digit_latin1(b) || matches!(b, b'-' | b'_' | b'.' | b'~') {
            sb.push(char::from(b));
        } else {
            sb.push_str(&format!("%{b:02X}"));
        }
    }
    sb
}

/// Decodificación sobre unidades UTF-16, como la de meshcore (`Character.digit`,
/// `(byte) c`). Si un escape no es hexadecimal se devuelve la cadena tal cual.
pub fn percent_decode(value: &str) -> String {
    let units: Vec<u16> = value.encode_utf16().collect();
    let mut out: Vec<u8> = Vec::with_capacity(units.len());
    let mut i = 0;
    while i < units.len() {
        let c = units[i];
        if c == u16::from(b'%') && i + 2 < units.len() {
            let hi = java::digit16(units[i + 1]);
            let lo = java::digit16(units[i + 2]);
            if hi < 0 || lo < 0 {
                return value.to_string();
            }
            out.push(((hi << 4) | lo) as u8);
            i += 3;
        } else if c == u16::from(b'+') {
            out.push(b' ');
            i += 1;
        } else {
            out.push(c as u8);
            i += 1;
        }
    }
    from_utf8(&out)
}
