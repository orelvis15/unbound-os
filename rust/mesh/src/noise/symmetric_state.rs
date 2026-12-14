// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
//! SymmetricState de Noise (§5.2) con SHA-256 y HKDF de RFC 5869 (sal = ck, info vacía).

use super::CipherState;
use crate::crypto;
use crate::error::Result;
use zeroize::Zeroizing;

const HASHLEN: usize = 32;

pub(crate) struct SymmetricState {
    ck: Zeroizing<[u8; 32]>,
    h: [u8; 32],
    cipher: CipherState,
}

fn slice(b: &[u8], off: usize) -> [u8; 32] {
    let mut out = [0u8; HASHLEN];
    out.copy_from_slice(&b[off..off + HASHLEN]);
    out
}

impl SymmetricState {
    pub(crate) fn new(protocol_name: &str) -> Self {
        let name = protocol_name.as_bytes();
        let h = if name.len() <= HASHLEN {
            let mut h = [0u8; HASHLEN];
            h[..name.len()].copy_from_slice(name);
            h
        } else {
            crypto::sha256(&[name])
        };
        SymmetricState {
            ck: Zeroizing::new(h),
            h,
            cipher: CipherState::new(),
        }
    }

    pub(crate) fn mix_key(&mut self, ikm: &[u8]) {
        let out = crypto::hkdf(ikm, &self.ck[..], &[], 2 * HASHLEN);
        self.ck = Zeroizing::new(slice(&out, 0));
        let k = Zeroizing::new(slice(&out, HASHLEN));
        self.cipher.initialize_key(Some(&k));
    }

    pub(crate) fn mix_hash(&mut self, data: &[u8]) {
        self.h = crypto::sha256(&[&self.h, data]);
    }

    pub(crate) fn has_key(&self) -> bool {
        self.cipher.has_key()
    }

    pub(crate) fn encrypt_and_hash(&mut self, plaintext: &[u8]) -> Result<Vec<u8>> {
        let ct = self.cipher.encrypt_with_ad(&self.h.clone(), plaintext)?;
        self.mix_hash(&ct);
        Ok(ct)
    }

    pub(crate) fn decrypt_and_hash(&mut self, ciphertext: &[u8]) -> Result<Vec<u8>> {
        let pt = self.cipher.decrypt_with_ad(&self.h.clone(), ciphertext)?;
        self.mix_hash(ciphertext);
        Ok(pt)
    }

    pub(crate) fn handshake_hash(&self) -> [u8; 32] {
        self.h
    }

    pub(crate) fn split(&mut self) -> (CipherState, CipherState) {
        let out = crypto::hkdf(&[], &self.ck[..], &[], 2 * HASHLEN);
        let mut c1 = CipherState::new();
        let mut c2 = CipherState::new();
        c1.initialize_key(Some(&Zeroizing::new(slice(&out, 0))));
        c2.initialize_key(Some(&Zeroizing::new(slice(&out, HASHLEN))));
        self.ck = Zeroizing::new([0u8; 32]);
        (c1, c2)
    }
}
