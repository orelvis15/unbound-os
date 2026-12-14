// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
//! Identificador de par y paquete de malla con payload lógico (descomprimido).

use super::constants::{packet_flags, protocol};
use crate::crypto;
use crate::error::{Error, Result};
use crate::util::{ByteWriter, hex};
use std::fmt;

/// Identificador de par: SHA-256(clave Noise estática pública)[0..8].
/// El orden es lexicográfico sin signo (`PeerId.compareTo`).
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PeerId([u8; 8]);

impl PeerId {
    pub fn new(bytes: [u8; 8]) -> Self {
        PeerId(bytes)
    }

    pub fn from_slice(bytes: &[u8]) -> Result<Self> {
        <[u8; 8]>::try_from(bytes)
            .map(PeerId)
            .map_err(|_| Error::InvalidArgument("PeerID de 8 bytes".into()))
    }

    pub fn from_hex(h: &str) -> Result<Self> {
        Self::from_slice(&hex::decode(h)?)
    }

    pub fn from_noise_key(noise_public_key: &[u8; 32]) -> Self {
        let fp = Self::fingerprint(noise_public_key);
        let mut b = [0u8; 8];
        b.copy_from_slice(&fp[..8]);
        PeerId(b)
    }

    /// Huella completa = SHA-256(clave Noise pública), 32 bytes.
    pub fn fingerprint(noise_public_key: &[u8; 32]) -> [u8; 32] {
        crypto::sha256(&[noise_public_key])
    }

    pub fn bytes(&self) -> [u8; 8] {
        self.0
    }

    pub fn as_bytes(&self) -> &[u8; 8] {
        &self.0
    }

    pub fn hex(&self) -> String {
        hex::encode(&self.0)
    }
}

impl fmt::Debug for PeerId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "PeerId({})", self.hex())
    }
}

/// Paquete de malla. La conversión a bytes la hace [`super::codec`]. Inmutable.
#[derive(Clone, PartialEq, Eq)]
pub struct Packet {
    pub version: u8,
    pub ty: u8,
    pub ttl: u8,
    pub timestamp: i64,
    /// Banderas sin IS_COMPRESSED (la compresión es solo del cable).
    pub flags: u8,
    pub sender: PeerId,
    pub recipient: Option<PeerId>,
    pub route: Vec<PeerId>,
    payload: Vec<u8>,
    signature: Option<[u8; 64]>,
}

impl fmt::Debug for Packet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Packet")
            .field("version", &self.version)
            .field("type", &self.ty)
            .field("ttl", &self.ttl)
            .field("timestamp", &self.timestamp)
            .field("flags", &self.flags)
            .field("sender", &self.sender)
            .field("recipient", &self.recipient)
            .field("payload_len", &self.payload.len())
            .field("signed", &self.signature.is_some())
            .finish()
    }
}

impl Packet {
    /// Constructor completo con las comprobaciones de `Packet` de meshcore.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        version: u8,
        ty: u8,
        ttl: u8,
        timestamp: i64,
        flags: u8,
        sender: PeerId,
        recipient: Option<PeerId>,
        route: Vec<PeerId>,
        payload: Vec<u8>,
        signature: Option<&[u8]>,
    ) -> Result<Self> {
        let mut f = flags & !packet_flags::IS_COMPRESSED;
        if recipient.is_some() {
            f |= packet_flags::HAS_RECIPIENT;
        }
        if signature.is_some() {
            f |= packet_flags::HAS_SIGNATURE;
        }
        if !route.is_empty() {
            f |= packet_flags::HAS_ROUTE;
        }
        if f & packet_flags::HAS_RECIPIENT != 0 && recipient.is_none() {
            return Err(Error::InvalidArgument(
                "HAS_RECIPIENT sin destinatario".into(),
            ));
        }
        if f & packet_flags::HAS_SIGNATURE != 0 && signature.is_none() {
            return Err(Error::InvalidArgument("HAS_SIGNATURE sin firma".into()));
        }
        let signature = match signature {
            None => None,
            Some(s) => Some(
                <[u8; 64]>::try_from(s)
                    .map_err(|_| Error::InvalidArgument("firma de 64 bytes".into()))?,
            ),
        };
        Ok(Packet {
            version,
            ty,
            ttl,
            timestamp,
            flags: f,
            sender,
            recipient,
            route,
            payload,
            signature,
        })
    }

    pub fn broadcast(ty: u8, sender: PeerId, payload: Vec<u8>, ttl: u8, ts: i64) -> Self {
        Packet {
            version: protocol::VERSION_V2,
            ty,
            ttl,
            timestamp: ts,
            flags: 0,
            sender,
            recipient: None,
            route: Vec::new(),
            payload,
            signature: None,
        }
    }

    pub fn directed(
        ty: u8,
        sender: PeerId,
        recipient: PeerId,
        payload: Vec<u8>,
        ttl: u8,
        ts: i64,
    ) -> Self {
        Packet {
            version: protocol::VERSION_V2,
            ty,
            ttl,
            timestamp: ts,
            flags: packet_flags::HAS_RECIPIENT,
            sender,
            recipient: Some(recipient),
            route: Vec::new(),
            payload,
            signature: None,
        }
    }

    pub fn payload(&self) -> &[u8] {
        &self.payload
    }

    pub fn payload_length(&self) -> usize {
        self.payload.len()
    }

    pub fn signature(&self) -> Option<&[u8; 64]> {
        self.signature.as_ref()
    }

    pub fn has_recipient(&self) -> bool {
        self.recipient.is_some()
    }

    pub fn is_broadcast(&self) -> bool {
        self.recipient.is_none()
    }

    pub fn with_ttl(&self, ttl: u8) -> Packet {
        Packet {
            ttl,
            ..self.clone()
        }
    }

    /// Con `None` devuelve la versión sin firmar (para recalcular la preimagen).
    pub fn with_signature(&self, sig: Option<[u8; 64]>) -> Packet {
        let flags = match sig {
            None => self.flags & !packet_flags::HAS_SIGNATURE,
            Some(_) => self.flags | packet_flags::HAS_SIGNATURE,
        };
        Packet {
            flags,
            signature: sig,
            ..self.clone()
        }
    }

    /// packetId = SHA-256(type || sender || ts u64 || payload lógico)[0..16].
    pub fn packet_id(&self) -> [u8; 16] {
        let mut head = ByteWriter::with_capacity(17);
        head.u8(self.ty)
            .bytes(self.sender.as_bytes())
            .u64(self.timestamp);
        let h = crypto::sha256(&[&head.into_vec(), &self.payload]);
        let mut out = [0u8; 16];
        out.copy_from_slice(&h[..16]);
        out
    }
}
