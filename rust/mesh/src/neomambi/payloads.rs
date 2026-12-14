// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
//! Cargas de Neo Mambí: ANNOUNCE, FILE_TRANSFER, PRIVATE_MESSAGE y la carga
//! interior de NOISE_ENCRYPTED.

use super::codec::tlv;
use super::constants::protocol;
use super::packet::PeerId;
use crate::error::{Error, Result, check};
use crate::util::bytes::{from_utf8, utf8};
use crate::util::{ByteReader, ByteWriter, java};

/// Payload de ANNOUNCE (TLV-8): 01 apodo, 02 clave Noise (32), 03 clave de firma (32),
/// 04 vecinos (N×8, nunca se emite), 05 capacidades (1 byte; 0x01 CAP_SIGNED_PUBLIC).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Announcement {
    pub nickname: String,
    noise_key: [u8; 32],
    signing_key: [u8; 32],
    pub neighbors: Vec<PeerId>,
    pub capabilities: i32,
}

impl Announcement {
    pub const TLV_NICKNAME: u8 = 0x01;
    pub const TLV_NOISE_KEY: u8 = 0x02;
    pub const TLV_SIGNING_KEY: u8 = 0x03;
    pub const TLV_NEIGHBORS: u8 = 0x04;
    pub const TLV_CAPABILITIES: u8 = 0x05;
    pub const CAP_SIGNED_PUBLIC: i32 = 0x01;

    pub fn new(
        nickname: &str,
        noise_key: &[u8],
        signing_key: &[u8],
        neighbors: Vec<PeerId>,
        capabilities: i32,
    ) -> Result<Self> {
        let nb = nickname.len();
        if !(1..=255 * 4).contains(&nb) {
            return Err(Error::InvalidArgument(
                "apodo vacío o demasiado largo".into(),
            ));
        }
        let (Ok(noise_key), Ok(signing_key)) = (
            <[u8; 32]>::try_from(noise_key),
            <[u8; 32]>::try_from(signing_key),
        ) else {
            return Err(Error::InvalidArgument("claves de 32 bytes".into()));
        };
        if neighbors.len() > 10 {
            return Err(Error::InvalidArgument("máximo 10 vecinos".into()));
        }
        Ok(Announcement {
            nickname: nickname.to_string(),
            noise_key,
            signing_key,
            neighbors,
            capabilities,
        })
    }

    pub fn noise_key(&self) -> [u8; 32] {
        self.noise_key
    }

    pub fn signing_key(&self) -> [u8; 32] {
        self.signing_key
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut e = vec![
            tlv::Entry::new(Self::TLV_NICKNAME, utf8(&self.nickname)),
            tlv::Entry::new(Self::TLV_NOISE_KEY, self.noise_key.to_vec()),
            tlv::Entry::new(Self::TLV_SIGNING_KEY, self.signing_key.to_vec()),
        ];
        if !self.neighbors.is_empty() {
            let n: Vec<u8> = self.neighbors.iter().flat_map(|p| p.bytes()).collect();
            e.push(tlv::Entry::new(Self::TLV_NEIGHBORS, n));
        }
        if self.capabilities != 0 {
            e.push(tlv::Entry::new(
                Self::TLV_CAPABILITIES,
                vec![self.capabilities as u8],
            ));
        }
        tlv::encode8(&e)
    }

    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let m = tlv::decode8(bytes)?;
        let (Some(nick), Some(nk), Some(sk)) = (
            m.get(Self::TLV_NICKNAME),
            m.get(Self::TLV_NOISE_KEY),
            m.get(Self::TLV_SIGNING_KEY),
        ) else {
            return Err(Error::Wire("ANNOUNCE incompleto".into()));
        };
        let mut neighbors = Vec::new();
        if let Some(nb) = m.get(Self::TLV_NEIGHBORS) {
            check(nb.len() % 8 == 0, "vecinos no múltiplo de 8")?;
            for c in nb.chunks(8) {
                neighbors.push(PeerId::from_slice(c)?);
            }
        }
        let mut caps: i32 = 0;
        if let Some(cb) = m.get(Self::TLV_CAPABILITIES) {
            for b in &cb[cb.len().saturating_sub(4)..] {
                caps = (caps << 8) | i32::from(*b);
            }
        }
        Announcement::new(&from_utf8(nick), nk, sk, neighbors, caps)
            .map_err(|e| Error::Wire(format!("ANNOUNCE inválido: {}", e.message())))
    }

    /// Apodo para mostrar: como mucho 64 caracteres, "Anónimo" si queda vacío.
    pub fn display_nickname(&self) -> String {
        let n = java::strip(&self.nickname);
        if n.is_empty() {
            return protocol::FALLBACK_NICKNAME.to_string();
        }
        n.chars().take(protocol::MAX_NICKNAME_CHARS).collect()
    }
}

/// FILE_TRANSFER: 01 nombre (len16), 02 tamaño (len16=4, u32), 03 MIME (len16),
/// 04 contenido (len32), 05 messageID (len16, opcional). TLV desconocidos: len16.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilePacket {
    pub file_name: String,
    pub mime_type: String,
    pub size: u32,
    content: Vec<u8>,
    pub message_id: Option<String>,
}

impl FilePacket {
    pub fn new(
        file_name: &str,
        mime_type: &str,
        size: u32,
        content: Vec<u8>,
        message_id: Option<String>,
    ) -> Self {
        FilePacket {
            file_name: file_name.into(),
            mime_type: mime_type.into(),
            size,
            content,
            message_id,
        }
    }

    pub fn content(&self) -> &[u8] {
        &self.content
    }

    pub fn encode(&self) -> Result<Vec<u8>> {
        let name = utf8(&self.file_name);
        let mime = utf8(&self.mime_type);
        let mut w = ByteWriter::with_capacity(32 + name.len() + mime.len() + self.content.len());
        w.u8(0x01).u16_checked(name.len())?.bytes(&name);
        w.u8(0x02).u16(4).u32(self.size);
        w.u8(0x03).u16_checked(mime.len())?.bytes(&mime);
        w.u8(0x04)
            .u32_checked(self.content.len())?
            .bytes(&self.content);
        if let Some(id) = &self.message_id {
            let id = utf8(id);
            w.u8(0x05).u16_checked(id.len())?.bytes(&id);
        }
        Ok(w.into_vec())
    }

    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let mut r = ByteReader::new(bytes);
        let mut name = None;
        let mut mime = None;
        let mut size = None;
        let mut content = None;
        let mut id = None;
        while !r.is_exhausted() {
            let t = r.u8()?;
            match t {
                0x01 => {
                    let n = r.u16()? as usize;
                    name = Some(from_utf8(&r.bytes(n)?));
                }
                0x02 => {
                    let len = r.u16()?;
                    check(len == 4, "FILE_SIZE debe ser de 4 bytes")?;
                    size = Some(r.u32()?);
                }
                0x03 => {
                    let n = r.u16()? as usize;
                    mime = Some(from_utf8(&r.bytes(n)?));
                }
                0x04 => {
                    let len = r.u32()?;
                    check(len <= i32::MAX as u32, "longitud negativa")?;
                    content = Some(r.bytes(len as usize)?);
                }
                0x05 => {
                    let n = r.u16()? as usize;
                    id = Some(from_utf8(&r.bytes(n)?));
                }
                _ => {
                    let n = r.u16()? as usize;
                    r.skip(n)?;
                }
            }
        }
        let (Some(name), Some(mime), Some(size), Some(content)) = (name, mime, size, content)
        else {
            return Err(Error::Wire("FILE_TRANSFER incompleto".into()));
        };
        Ok(FilePacket {
            file_name: name,
            mime_type: mime,
            size,
            content,
            message_id: id,
        })
    }
}

/// PRIVATE_MESSAGE (TLV-8): 00 messageID UTF-8, 01 contenido UTF-8, 02 marca original u64 (opcional).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrivateMessage {
    pub message_id: String,
    pub content: String,
    /// `None` si no viene.
    pub original_timestamp: Option<i64>,
}

impl PrivateMessage {
    pub fn new(message_id: &str, content: &str, original_timestamp: Option<i64>) -> Self {
        PrivateMessage {
            message_id: message_id.into(),
            content: content.into(),
            original_timestamp,
        }
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut e = vec![
            tlv::Entry::new(0x00, utf8(&self.message_id)),
            tlv::Entry::new(0x01, utf8(&self.content)),
        ];
        if let Some(ts) = self.original_timestamp {
            e.push(tlv::Entry::new(0x02, ts.to_be_bytes().to_vec()));
        }
        tlv::encode8(&e)
    }

    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let m = tlv::decode8(bytes)?;
        let (Some(id), Some(content)) = (m.get(0x00), m.get(0x01)) else {
            return Err(Error::Wire("PRIVATE_MESSAGE incompleto".into()));
        };
        let t = match m.get(0x02) {
            Some(ts) if ts.len() == 8 => Some(ByteReader::new(ts).u64()?),
            _ => None,
        };
        Ok(PrivateMessage {
            message_id: from_utf8(id),
            content: from_utf8(content),
            original_timestamp: t,
        })
    }
}

/// Carga interior de NOISE_ENCRYPTED: `[tipo][cuerpo]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoisePayload {
    pub ty: u8,
    body: Vec<u8>,
}

impl NoisePayload {
    pub const PRIVATE_MESSAGE: u8 = 0x01;
    pub const READ_RECEIPT: u8 = 0x02;
    pub const DELIVERED: u8 = 0x03;
    pub const FILE_TRANSFER: u8 = 0x04;

    pub fn new(ty: u8, body: Vec<u8>) -> Self {
        NoisePayload { ty, body }
    }

    pub fn body(&self) -> &[u8] {
        &self.body
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(1 + self.body.len());
        out.push(self.ty);
        out.extend_from_slice(&self.body);
        out
    }

    /// Tipos que freedom-mesh decodifica (06–0A, 10, 11 y 20 se ignoran después).
    fn known(t: u8) -> bool {
        (0x01..=0x04).contains(&t)
            || (0x06..=0x0A).contains(&t)
            || t == 0x10
            || t == 0x11
            || t == 0x20
    }

    pub fn decode(bytes: &[u8]) -> Result<Self> {
        check(!bytes.is_empty(), "NoisePayload vacío")?;
        let t = bytes[0];
        check(Self::known(t), "tipo de NoisePayload desconocido")?;
        Ok(NoisePayload {
            ty: t,
            body: bytes[1..].to_vec(),
        })
    }
}
