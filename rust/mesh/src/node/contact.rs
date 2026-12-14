// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
//! Contacto emparejado por QR. Las claves fijadas solo cambian con una nueva
//! verificación explícita (MESH-05).

use super::json;
use crate::error::{Result, check};
use crate::neomambi::PeerId;
use crate::util::bytes::{from_utf8, utf8};
use crate::util::{ByteReader, ByteWriter, hex};

const RECORD_VERSION: u8 = 1;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Contact {
    pub id: String,
    pub nickname: String,
    noise_key: [u8; 32],
    signing_key: [u8; 32],
    pub status: i32,
    pending_noise_key: Option<[u8; 32]>,
    pending_signing_key: Option<[u8; 32]>,
    pub added_at: i64,
}

impl Contact {
    pub const VERIFIED: i32 = 0;
    /// Se vio otra clave para este contacto: no se cifra ni se entrega hasta verificar.
    pub const IDENTITY_CHANGED: i32 = 1;

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        id: String,
        nickname: String,
        noise_key: [u8; 32],
        signing_key: [u8; 32],
        status: i32,
        pending_noise_key: Option<[u8; 32]>,
        pending_signing_key: Option<[u8; 32]>,
        added_at: i64,
    ) -> Self {
        Contact {
            id,
            nickname,
            noise_key,
            signing_key,
            status,
            pending_noise_key,
            pending_signing_key,
            added_at,
        }
    }

    pub fn noise_key(&self) -> [u8; 32] {
        self.noise_key
    }

    pub fn signing_key(&self) -> [u8; 32] {
        self.signing_key
    }

    pub fn peer_id(&self) -> PeerId {
        PeerId::from_noise_key(&self.noise_key)
    }

    /// Huella hex de la clave fijada.
    pub fn fingerprint(&self) -> String {
        hex::encode(&PeerId::fingerprint(&self.noise_key))
    }

    /// Huella de la clave nueva pendiente de verificar, o `None`.
    pub fn pending_fingerprint(&self) -> Option<String> {
        self.pending_noise_key
            .map(|k| hex::encode(&PeerId::fingerprint(&k)))
    }

    pub(crate) fn pending_noise_key(&self) -> Option<[u8; 32]> {
        self.pending_noise_key
    }

    pub(crate) fn pending_signing_key(&self) -> Option<[u8; 32]> {
        self.pending_signing_key
    }

    pub(crate) fn with_identity_change(
        &self,
        new_noise: [u8; 32],
        new_signing: [u8; 32],
    ) -> Contact {
        Contact {
            status: Self::IDENTITY_CHANGED,
            pending_noise_key: Some(new_noise),
            pending_signing_key: Some(new_signing),
            ..self.clone()
        }
    }

    pub(crate) fn with_reverified(&self) -> Contact {
        Contact {
            status: Self::VERIFIED,
            pending_noise_key: None,
            pending_signing_key: None,
            ..self.clone()
        }
    }

    pub(crate) fn with_confirmed_change(&self) -> Contact {
        Contact {
            noise_key: self.pending_noise_key.unwrap_or(self.noise_key),
            signing_key: self.pending_signing_key.unwrap_or(self.signing_key),
            status: Self::VERIFIED,
            pending_noise_key: None,
            pending_signing_key: None,
            ..self.clone()
        }
    }

    /// Registro persistente `c.<id>` (mismo formato que meshcore).
    pub fn encode(&self) -> Result<Vec<u8>> {
        let mut w = ByteWriter::with_capacity(200);
        w.u8(RECORD_VERSION);
        let nick = utf8(&self.nickname);
        w.bytes(&hex::decode(&self.id)?)
            .u16_checked(nick.len())?
            .bytes(&nick)
            .bytes(&self.noise_key)
            .bytes(&self.signing_key)
            .u8(self.status as u8)
            .u64(self.added_at);
        // Las dos claves pendientes van siempre juntas (with_identity_change).
        match self.pending_noise_key {
            Some(pn) => {
                w.u8(1)
                    .bytes(&pn)
                    .bytes(&self.pending_signing_key.unwrap_or_default());
            }
            None => {
                w.u8(0);
            }
        }
        Ok(w.into_vec())
    }

    pub fn decode(b: &[u8]) -> Result<Contact> {
        let mut r = ByteReader::new(b);
        check(
            r.u8()? == RECORD_VERSION,
            "registro de contacto desconocido",
        )?;
        let id = hex::encode(&r.bytes(16)?);
        let n = r.u16()? as usize;
        let nick = from_utf8(&r.bytes(n)?);
        let nk = r.array::<32>()?;
        let sk = r.array::<32>()?;
        let status = i32::from(r.u8()?);
        let added = r.u64()?;
        let mut pn = None;
        let mut ps = None;
        if r.u8()? == 1 {
            pn = Some(r.array::<32>()?);
            ps = Some(r.array::<32>()?);
        }
        Ok(Contact::new(id, nick, nk, sk, status, pn, ps, added))
    }

    pub(crate) fn to_json(&self, present: bool) -> String {
        let mut sb = String::from("{");
        json::field(&mut sb, "id", Some(&self.id));
        sb.push(',');
        json::field(&mut sb, "nickname", Some(&self.nickname));
        sb.push(',');
        json::field(&mut sb, "peerId", Some(&self.peer_id().hex()));
        sb.push(',');
        json::field(&mut sb, "fingerprint", Some(&self.fingerprint()));
        sb.push(',');
        let status = if self.status == Self::VERIFIED {
            "VERIFIED"
        } else {
            "IDENTITY_CHANGED"
        };
        json::field(&mut sb, "status", Some(status));
        sb.push(',');
        if self.pending_noise_key.is_some() {
            json::field(
                &mut sb,
                "pendingFingerprint",
                self.pending_fingerprint().as_deref(),
            );
            sb.push(',');
        }
        sb.push_str(&format!("\"present\":{present},"));
        sb.push_str(&format!("\"addedAt\":{}", self.added_at));
        sb.push('}');
        sb
    }
}
