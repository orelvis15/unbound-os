// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
//! Identidad propia: clave estática X25519 (Noise) y semilla Ed25519 (firma de
//! paquetes). En Android debe vivir cifrada con una clave del Keystore.

use crate::crypto::{self, RandomSource, X25519KeyPair, random_array};
use crate::error::{Result, check};
use crate::neomambi::PeerId;
use crate::util::{ByteReader, ByteWriter};
use zeroize::Zeroizing;

const RECORD_VERSION: u8 = 1;

pub struct Identity {
    pub(crate) noise: X25519KeyPair,
    signing_seed: Zeroizing<[u8; 32]>,
    signing_public: [u8; 32],
    pub peer_id: PeerId,
}

impl std::fmt::Debug for Identity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Identity({})", self.peer_id.hex())
    }
}

impl Identity {
    pub fn new(noise_private: &[u8; 32], signing_seed: &[u8; 32]) -> Self {
        let noise = X25519KeyPair::from_private(noise_private);
        let peer_id = PeerId::from_noise_key(&noise.public_key());
        Identity {
            noise,
            signing_seed: Zeroizing::new(*signing_seed),
            signing_public: crypto::ed25519_public_key(signing_seed),
            peer_id,
        }
    }

    /// Consume 32 + 32 bytes, en este orden (como `Identity.generate`).
    pub fn generate(random: &dyn RandomSource) -> Self {
        let n = Zeroizing::new(random_array::<32>(random));
        let s = Zeroizing::new(random_array::<32>(random));
        Identity::new(&n, &s)
    }

    pub fn noise_public(&self) -> [u8; 32] {
        self.noise.public_key()
    }

    pub fn noise_key_pair(&self) -> &X25519KeyPair {
        &self.noise
    }

    pub fn signing_public(&self) -> [u8; 32] {
        self.signing_public
    }

    pub(crate) fn signing_seed(&self) -> &[u8; 32] {
        &self.signing_seed
    }

    pub(crate) fn encode(&self) -> Zeroizing<Vec<u8>> {
        let mut w = ByteWriter::with_capacity(70);
        w.u8(RECORD_VERSION)
            .bytes(self.noise.private_key())
            .bytes(&self.signing_seed[..]);
        Zeroizing::new(w.into_vec())
    }

    pub(crate) fn decode(b: &[u8]) -> Result<Identity> {
        let mut r = ByteReader::new(b);
        check(
            r.u8()? == RECORD_VERSION,
            "registro de identidad desconocido",
        )?;
        let n = Zeroizing::new(r.array::<32>()?);
        let s = Zeroizing::new(r.array::<32>()?);
        Ok(Identity::new(&n, &s))
    }
}
