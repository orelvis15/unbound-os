// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
//! Registros persistentes del nodo: estado de un mensaje propio (`o.<id>`),
//! elemento de la cola de almacenamiento y reenvío (`q.<id>`) y política de relé
//! (`policy`). Mismos formatos de bytes que meshcore.

use super::config::MeshConfig;
use crate::envelope::{self, Envelope};
use crate::error::{Result, check};
use crate::util::bytes::{from_utf8, utf8};
use crate::util::{ByteReader, ByteWriter};
use std::collections::HashSet;

/// Estado persistido de un mensaje propio:
/// `u8 1 | u8 estado | u64 caduca | u64 actualizado | u16 len | contactId`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OutboundRecord {
    pub id: String,
    pub contact_id: String,
    pub state: i32,
    pub expires_at: i64,
    pub updated_at: i64,
}

impl OutboundRecord {
    pub fn key(&self) -> String {
        format!("o.{}", self.id)
    }

    pub fn encode(&self) -> Result<Vec<u8>> {
        let c = utf8(&self.contact_id);
        let mut w = ByteWriter::with_capacity(64);
        w.u8(1)
            .u8(self.state as u8)
            .u64(self.expires_at)
            .u64(self.updated_at)
            .u16_checked(c.len())?
            .bytes(&c);
        Ok(w.into_vec())
    }

    pub fn decode(id: &str, b: &[u8]) -> Result<OutboundRecord> {
        let mut r = ByteReader::new(b);
        check(r.u8()? == 1, "registro de estado desconocido")?;
        let state = i32::from(r.u8()?);
        let exp = r.u64()?;
        let upd = r.u64()?;
        let n = r.u16()? as usize;
        let c = from_utf8(&r.bytes(n)?);
        Ok(OutboundRecord {
            id: id.to_string(),
            contact_id: c,
            state,
            expires_at: exp,
            updated_at: upd,
        })
    }
}

/// Elemento de la cola: sobre + metadatos locales (nunca viajan).
/// `u8 1 | u8 kind | u64 aceptado | u16 n | vecino | u16 c | contactId | u32 len | sobre`.
#[derive(Debug, Clone)]
pub(crate) struct QueueItem {
    pub kind: i32,
    pub envelope: Envelope,
    /// Enlace del que se recibió (relé) o "".
    pub neighbour: String,
    /// Contacto destinatario (propios) o "".
    pub contact_id: String,
    pub accepted_at: i64,
    /// Enlaces que ya respondieron (HOP_ACK): no se les vuelve a ofrecer.
    pub answered_by: HashSet<String>,
}

impl QueueItem {
    pub const OWN_MESSAGE: i32 = 1;
    pub const OWN_RECEIPT: i32 = 2;
    pub const RELAY: i32 = 3;
    const RECORD_VERSION: u8 = 1;

    pub fn new(
        kind: i32,
        envelope: Envelope,
        neighbour: &str,
        contact_id: &str,
        accepted_at: i64,
    ) -> Self {
        QueueItem {
            kind,
            envelope,
            neighbour: neighbour.to_string(),
            contact_id: contact_id.to_string(),
            accepted_at,
            answered_by: HashSet::new(),
        }
    }

    pub fn is_own(&self) -> bool {
        self.kind != Self::RELAY
    }

    pub fn size(&self) -> i64 {
        self.envelope.encoded_length() as i64
    }

    pub fn key(&self) -> String {
        format!("q.{}", self.envelope.id_hex())
    }

    pub fn encode(&self) -> Result<Vec<u8>> {
        let n = utf8(&self.neighbour);
        let c = utf8(&self.contact_id);
        let e = self.envelope.encode();
        let mut w = ByteWriter::with_capacity(e.len() + 40);
        w.u8(Self::RECORD_VERSION)
            .u8(self.kind as u8)
            .u64(self.accepted_at)
            .u16_checked(n.len())?
            .bytes(&n)
            .u16_checked(c.len())?
            .bytes(&c)
            .u32_checked(e.len())?
            .bytes(&e);
        Ok(w.into_vec())
    }

    pub fn decode(b: &[u8]) -> Result<QueueItem> {
        let mut r = ByteReader::new(b);
        check(
            r.u8()? == Self::RECORD_VERSION,
            "registro de cola desconocido",
        )?;
        let kind = i32::from(r.u8()?);
        let at = r.u64()?;
        let nl = r.u16()? as usize;
        let n = from_utf8(&r.bytes(nl)?);
        let cl = r.u16()? as usize;
        let c = from_utf8(&r.bytes(cl)?);
        let len = r.u32()?;
        check(
            len as usize <= envelope::MAX_ENCODED,
            "sobre persistido demasiado grande",
        )?;
        let env = Envelope::decode(&r.bytes(len as usize)?)?;
        Ok(QueueItem::new(kind, env, &n, &c, at))
    }
}

/// Consentimiento de relé (§7.1) y estado de batería (§8).
/// `u8 1 | u8 enabled | u64 quota | u64 expires`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RelayPolicy {
    pub enabled: bool,
    pub quota_bytes: i64,
    pub expires_at: i64,
    pub battery_percent: i32,
    pub charging: bool,
}

impl Default for RelayPolicy {
    fn default() -> Self {
        RelayPolicy {
            enabled: false,
            quota_bytes: 0,
            expires_at: 0,
            battery_percent: -1,
            charging: false,
        }
    }
}

impl RelayPolicy {
    pub fn consent_active(&self, now: i64) -> bool {
        self.enabled && self.quota_bytes > 0 && now < self.expires_at
    }

    pub fn battery_allows(&self, cfg: &MeshConfig) -> bool {
        if cfg.relay_on_low_battery || self.charging || self.battery_percent < 0 {
            return true;
        }
        self.battery_percent >= cfg.low_battery_percent
    }

    pub fn relay_allowed(&self, now: i64, cfg: &MeshConfig) -> bool {
        self.consent_active(now) && self.battery_allows(cfg)
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut w = ByteWriter::with_capacity(20);
        w.u8(1)
            .u8(u8::from(self.enabled))
            .u64(self.quota_bytes)
            .u64(self.expires_at);
        w.into_vec()
    }

    /// Un registro ausente o de otra versión da la política por defecto; uno
    /// truncado falla con error de formato (como en meshcore).
    pub fn decode(b: Option<&[u8]>) -> Result<RelayPolicy> {
        let mut p = RelayPolicy::default();
        let Some(b) = b else { return Ok(p) };
        let mut r = ByteReader::new(b);
        if r.u8()? != 1 {
            return Ok(p);
        }
        p.enabled = r.u8()? == 1;
        p.quota_bytes = r.u64()?;
        p.expires_at = r.u64()?;
        Ok(p)
    }
}
