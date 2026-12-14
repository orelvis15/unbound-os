// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
//! CipherState de Noise (§5.1) con ChaChaPoly.

use crate::crypto;
use crate::error::{Error, Result};
use zeroize::Zeroizing;

/// Clave de 32 bytes y contador. Nonce = 4 bytes a cero || contador u64
/// little-endian (§12.3 de Noise). El contador no avanza si el descifrado falla.
/// El valor 2^64−1 está reservado.
#[derive(Clone, Default)]
pub struct CipherState {
    key: Option<Zeroizing<[u8; 32]>>,
    nonce: u64,
}

impl std::fmt::Debug for CipherState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CipherState")
            .field("has_key", &self.key.is_some())
            .field("nonce", &self.nonce)
            .finish()
    }
}

impl CipherState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn initialize_key(&mut self, k: Option<&[u8; 32]>) {
        self.key = k.map(|k| Zeroizing::new(*k));
        self.nonce = 0;
    }

    pub fn has_key(&self) -> bool {
        self.key.is_some()
    }

    /// Contador (como `long` de Java).
    pub fn nonce(&self) -> i64 {
        self.nonce as i64
    }

    pub fn set_nonce(&mut self, n: i64) {
        self.nonce = n as u64;
    }

    pub fn format_nonce(n: i64) -> [u8; 12] {
        let mut out = [0u8; 12];
        out[4..].copy_from_slice(&(n as u64).to_le_bytes());
        out
    }

    pub fn encrypt_with_ad(&mut self, ad: &[u8], plaintext: &[u8]) -> Result<Vec<u8>> {
        let Some(key) = &self.key else {
            return Ok(plaintext.to_vec());
        };
        if self.nonce == u64::MAX {
            return Err(Error::IllegalState("nonce agotado".into()));
        }
        let ct =
            crypto::chacha_poly_seal(key, &Self::format_nonce(self.nonce as i64), ad, plaintext);
        self.nonce += 1;
        Ok(ct)
    }

    pub fn decrypt_with_ad(&mut self, ad: &[u8], ciphertext: &[u8]) -> Result<Vec<u8>> {
        let Some(key) = &self.key else {
            return Ok(ciphertext.to_vec());
        };
        if self.nonce == u64::MAX {
            return Err(Error::Crypto("nonce agotado".into()));
        }
        let pt =
            crypto::chacha_poly_open(key, &Self::format_nonce(self.nonce as i64), ad, ciphertext)?;
        self.nonce += 1;
        Ok(pt)
    }
}
