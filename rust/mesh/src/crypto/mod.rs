// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
//! Fachada única sobre RustCrypto y dalek (equivalente a `Crypto` de meshcore,
//! que usa BouncyCastle). Aquí no se implementa ninguna primitiva.

use crate::error::{Error, Result};
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};
use curve25519_dalek::edwards::CompressedEdwardsY;
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use hkdf::Hkdf;
use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

mod random;

pub use random::{OsRandom, RandomSource, random_array};

pub const KEY_SIZE: usize = 32;
pub const TAG_SIZE: usize = 16;
pub const NONCE_SIZE: usize = 12;
pub const SIGNATURE_SIZE: usize = 64;

// ---- Hash y MAC ----

pub fn sha256(parts: &[&[u8]]) -> [u8; 32] {
    let mut d = Sha256::new();
    for p in parts {
        d.update(p);
    }
    d.finalize().into()
}

pub fn hmac_sha256(key: &[u8], parts: &[&[u8]]) -> [u8; 32] {
    let mut mac =
        <Hmac<Sha256> as hmac::KeyInit>::new_from_slice(key).expect("HMAC admite cualquier clave");
    for p in parts {
        mac.update(p);
    }
    mac.finalize().into_bytes().into()
}

/// HKDF-SHA-256 (RFC 5869).
pub fn hkdf(ikm: &[u8], salt: &[u8], info: &[u8], length: usize) -> Zeroizing<Vec<u8>> {
    let h = Hkdf::<Sha256>::new(Some(salt), ikm);
    let mut out = Zeroizing::new(vec![0u8; length]);
    h.expand(info, &mut out)
        .expect("longitud HKDF dentro de 255 bloques");
    out
}

// ---- X25519 ----

pub fn x25519_public_key(private_key: &[u8; 32]) -> [u8; 32] {
    x25519_dalek::x25519(*private_key, x25519_dalek::X25519_BASEPOINT_BYTES)
}

/// Acuerdo X25519. Rechaza el resultado todo ceros (punto de orden bajo), como
/// permite la especificación de Noise; un par legítimo nunca lo produce.
pub fn x25519(private_key: &[u8; 32], public_key: &[u8; 32]) -> Result<Zeroizing<[u8; 32]>> {
    let out = Zeroizing::new(x25519_dalek::x25519(*private_key, *public_key));
    if out.iter().all(|b| *b == 0) {
        return Err(Error::Crypto("X25519: clave pública de orden bajo".into()));
    }
    Ok(out)
}

// ---- Ed25519 ----

pub fn ed25519_public_key(seed: &[u8; 32]) -> [u8; 32] {
    SigningKey::from_bytes(seed).verifying_key().to_bytes()
}

pub fn ed25519_sign(seed: &[u8; 32], message: &[u8]) -> [u8; 64] {
    SigningKey::from_bytes(seed).sign(message).to_bytes()
}

/// Nunca falla: cualquier anomalía (clave o firma mal formadas) devuelve false.
///
/// Reproduce las comprobaciones de BouncyCastle 1.87: la clave pública debe ser
/// una codificación canónica (RFC 8032) de un punto que no sea de orden bajo, R
/// una codificación canónica, S < L, y la ecuación sin cofactor `[S]B = R + [k]A`.
pub fn ed25519_verify(public_key: &[u8], message: &[u8], signature: &[u8]) -> bool {
    let (Ok(pk), Ok(sig)) = (
        <[u8; 32]>::try_from(public_key),
        <[u8; 64]>::try_from(signature),
    ) else {
        return false;
    };
    match CompressedEdwardsY(pk).decompress_rfc8032() {
        Some(a) if !a.is_small_order() => {}
        _ => return false,
    }
    let mut r = [0u8; 32];
    r.copy_from_slice(&sig[..32]);
    if CompressedEdwardsY(r).decompress_rfc8032().is_none() {
        return false;
    }
    let Ok(vk) = VerifyingKey::from_bytes(&pk) else {
        return false;
    };
    vk.verify(message, &Signature::from_bytes(&sig)).is_ok()
}

// ---- ChaCha20-Poly1305 (RFC 8439) ----

pub fn chacha_poly_seal(key: &[u8; 32], nonce: &[u8; 12], ad: &[u8], plaintext: &[u8]) -> Vec<u8> {
    let c = ChaCha20Poly1305::new(&Key::from(*key));
    c.encrypt(
        &Nonce::from(*nonce),
        Payload {
            msg: plaintext,
            aad: ad,
        },
    )
    .expect("cifrado AEAD imposible")
}

pub fn chacha_poly_open(
    key: &[u8; 32],
    nonce: &[u8; 12],
    ad: &[u8],
    ciphertext: &[u8],
) -> Result<Vec<u8>> {
    if ciphertext.len() < TAG_SIZE {
        return Err(Error::Crypto(
            "texto cifrado más corto que la etiqueta".into(),
        ));
    }
    let c = ChaCha20Poly1305::new(&Key::from(*key));
    c.decrypt(
        &Nonce::from(*nonce),
        Payload {
            msg: ciphertext,
            aad: ad,
        },
    )
    .map_err(|_| Error::Crypto("etiqueta AEAD inválida".into()))
}

/// Par de claves X25519 (privada de 32 bytes y su pública). La privada se borra al soltarse.
#[derive(Clone)]
pub struct X25519KeyPair {
    private_key: Zeroizing<[u8; 32]>,
    public_key: [u8; 32],
}

impl std::fmt::Debug for X25519KeyPair {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "X25519KeyPair({})",
            crate::util::hex::encode(&self.public_key)
        )
    }
}

impl X25519KeyPair {
    pub fn from_private(private_key: &[u8; 32]) -> Self {
        X25519KeyPair {
            private_key: Zeroizing::new(*private_key),
            public_key: x25519_public_key(private_key),
        }
    }

    pub fn generate(random: &dyn RandomSource) -> Self {
        let mut k = Zeroizing::new([0u8; 32]);
        random.next_bytes(&mut k[..]);
        Self::from_private(&k)
    }

    pub fn private_key(&self) -> &[u8; 32] {
        &self.private_key
    }

    pub fn public_key(&self) -> [u8; 32] {
        self.public_key
    }
}
