// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
// Límites portados de freedom-mesh (FragmentManager.kt, GPL-3.0-or-later).
//! Fragmentación, reensamblado, deduplicación y regla de relé.

use super::codec;
use super::constants::{message_type, protocol};
use super::packet::{Packet, PeerId};
use crate::crypto::RandomSource;
use crate::error::{Error, Result, check};
use crate::util::{ByteReader, ByteWriter, hex};
use hashlink::{LinkedHashMap, LinkedHashSet};
use std::collections::HashMap;

/// Payload FRAGMENT: `fragmentID(8) || index u16 || total u16 || originalType u8 || data`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FragmentPayload {
    fragment_id: [u8; 8],
    pub index: i32,
    pub total: i32,
    pub original_type: u8,
    data: Vec<u8>,
}

impl FragmentPayload {
    pub const ID_SIZE: usize = 8;
    pub const HEADER_SIZE: usize = 13;

    pub fn new(
        fragment_id: [u8; 8],
        index: i32,
        total: i32,
        original_type: u8,
        data: Vec<u8>,
    ) -> Result<Self> {
        if !(1..=0xFFFF).contains(&total) || index < 0 || index >= total {
            return Err(Error::InvalidArgument(
                "índice o total fuera de rango".into(),
            ));
        }
        Ok(FragmentPayload {
            fragment_id,
            index,
            total,
            original_type,
            data,
        })
    }

    pub fn fragment_id(&self) -> [u8; 8] {
        self.fragment_id
    }

    pub fn data(&self) -> &[u8] {
        &self.data
    }

    pub fn data_length(&self) -> usize {
        self.data.len()
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut w = ByteWriter::with_capacity(Self::HEADER_SIZE + self.data.len());
        w.bytes(&self.fragment_id)
            .u16(self.index as u16)
            .u16(self.total as u16)
            .u8(self.original_type)
            .bytes(&self.data);
        w.into_vec()
    }

    pub fn decode(bytes: &[u8], unbound_extensions: bool) -> Result<Self> {
        check(
            bytes.len() >= Self::HEADER_SIZE,
            "fragmento demasiado corto",
        )?;
        let mut r = ByteReader::new(bytes);
        let id = r.array::<8>()?;
        let index = i32::from(r.u16()?);
        let total = i32::from(r.u16()?);
        let ty = r.u8()?;
        check(
            message_type::is_known(ty, unbound_extensions),
            "tipo original desconocido",
        )?;
        check(total >= 1 && index < total, "índice o total inválidos")?;
        Self::new(id, index, total, ty, r.rest()?)
    }
}

/// Corta un paquete codificado de más de `threshold` bytes en trozos de 150 y los
/// envuelve en paquetes FRAGMENT sin firmar con el mismo emisor, destinatario,
/// TTL y marca temporal que el original (como MeshService.sendOnWire).
pub mod fragmenter {
    use super::*;

    /// Consume siempre 8 bytes aleatorios para el fragmentID, haga falta o no
    /// (igual que `Fragmenter.wireFrames(original, threshold, random)` de meshcore).
    pub fn wire_frames(
        original: &Packet,
        threshold: i32,
        random: &dyn RandomSource,
    ) -> Result<Vec<Vec<u8>>> {
        let id = crate::crypto::random_array::<8>(random);
        wire_frames_with_id(original, threshold, &id)
    }

    /// Variante con fragmentID fijo (vectores de prueba).
    pub fn wire_frames_with_id(
        original: &Packet,
        threshold: i32,
        fragment_id: &[u8; 8],
    ) -> Result<Vec<Vec<u8>>> {
        let encoded = codec::encode(original)?;
        if (encoded.len() as i64) <= i64::from(threshold) {
            return Ok(vec![encoded]);
        }
        let chunk = protocol::FRAGMENT_CHUNK;
        let total = encoded.len().div_ceil(chunk);
        if total > 0xFFFF {
            return Err(Error::InvalidArgument("demasiados fragmentos".into()));
        }
        let mut out = Vec::with_capacity(total);
        for (i, data) in encoded.chunks(chunk).enumerate() {
            let payload = FragmentPayload::new(
                *fragment_id,
                i as i32,
                total as i32,
                original.ty,
                data.to_vec(),
            )?
            .encode();
            let frag = match original.recipient {
                Some(r) => Packet::directed(
                    message_type::FRAGMENT,
                    original.sender,
                    r,
                    payload,
                    original.ttl,
                    original.timestamp,
                ),
                None => Packet::broadcast(
                    message_type::FRAGMENT,
                    original.sender,
                    payload,
                    original.ttl,
                    original.timestamp,
                ),
            };
            out.push(codec::encode(&frag)?);
        }
        Ok(out)
    }
}

#[derive(Debug)]
struct Assembly {
    total: i32,
    ty: u8,
    parts: HashMap<i32, Vec<u8>>,
    bytes: i64,
    last_update: i64,
}

/// Resultado de un reensamblado completo: tipo declarado y bytes del original.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reassembled {
    pub original_type: u8,
    pub encoded: Vec<u8>,
}

/// Reensamblado con límites: clave (emisor, fragmentID), 30 s de caducidad, 128
/// conjuntos abiertos, 2×(4 MiB+64 KiB) en total; un índice repetido con otros
/// bytes se rechaza sin destruir el conjunto legítimo.
#[derive(Debug)]
pub struct FragmentReassembler {
    assemblies: LinkedHashMap<String, Assembly>,
    max_assemblies: usize,
    max_buffered: i64,
    buffered: i64,
}

impl Default for FragmentReassembler {
    fn default() -> Self {
        Self::new(
            protocol::FRAGMENT_MAX_ASSEMBLIES,
            Self::DEFAULT_MAX_BUFFERED,
        )
    }
}

impl FragmentReassembler {
    pub const DEFAULT_MAX_BUFFERED: i64 =
        2 * message_type::max_payload(message_type::FILE_TRANSFER) as i64;

    pub fn new(max_assemblies: usize, max_buffered: i64) -> Self {
        FragmentReassembler {
            assemblies: LinkedHashMap::new(),
            max_assemblies,
            max_buffered,
            buffered: 0,
        }
    }

    pub fn accept(
        &mut self,
        sender: &PeerId,
        f: &FragmentPayload,
        now: i64,
    ) -> Option<Reassembled> {
        if f.data_length() > 4 * 1024 {
            return None;
        }
        let max_encoded = message_type::max_encoded(f.original_type) as i64;
        if i64::from(f.total) > max_encoded {
            return None;
        }
        let key = format!("{}{}", sender.hex(), hex::encode(&f.fragment_id));
        let is_new = !self.assemblies.contains_key(&key);
        if is_new {
            if self.assemblies.len() >= self.max_assemblies {
                self.evict_oldest(None);
            }
            self.assemblies.insert(
                key.clone(),
                Assembly {
                    total: f.total,
                    ty: f.original_type,
                    parts: HashMap::new(),
                    bytes: 0,
                    last_update: 0,
                },
            );
        }
        let a = self.assemblies.get_mut(&key)?;
        if a.total != f.total || a.ty != f.original_type {
            return None;
        }
        let held = a.parts.get(&f.index);
        if let Some(h) = held
            && h.as_slice() != f.data()
        {
            return None;
        }
        let previous = held.map_or(0, |h| h.len() as i64);
        let projected = a.bytes - previous + f.data_length() as i64;
        if projected > max_encoded {
            if is_new {
                self.drop_key(&key);
            }
            return None;
        }
        a.parts.insert(f.index, f.data().to_vec());
        a.bytes = projected;
        a.last_update = now;
        self.buffered += f.data_length() as i64 - previous;
        while self.buffered > self.max_buffered && self.assemblies.len() > 1 {
            self.evict_oldest(Some(&key));
        }
        if self.buffered > self.max_buffered {
            self.drop_key(&key);
            return None;
        }
        let a = self.assemblies.get(&key)?;
        if (a.parts.len() as i64) < i64::from(a.total) {
            return None;
        }
        let mut out = Vec::with_capacity(a.bytes as usize);
        for i in 0..a.total {
            out.extend_from_slice(a.parts.get(&i)?);
        }
        let ty = a.ty;
        self.drop_key(&key);
        Some(Reassembled {
            original_type: ty,
            encoded: out,
        })
    }

    pub fn cleanup(&mut self, now: i64) {
        let limit = now.wrapping_sub(protocol::FRAGMENT_TIMEOUT_MS);
        let mut freed = 0;
        self.assemblies.retain(|_, a| {
            if a.last_update < limit {
                freed += a.bytes;
                false
            } else {
                true
            }
        });
        self.buffered -= freed;
    }

    pub fn pending_count(&self) -> usize {
        self.assemblies.len()
    }

    pub fn buffered_bytes(&self) -> i64 {
        self.buffered
    }

    fn drop_key(&mut self, key: &str) {
        if let Some(a) = self.assemblies.remove(key) {
            self.buffered -= a.bytes;
        }
    }

    fn evict_oldest(&mut self, except: Option<&str>) {
        let mut victim: Option<String> = None;
        let mut oldest = i64::MAX;
        for (k, a) in self.assemblies.iter() {
            if Some(k.as_str()) == except {
                continue;
            }
            if a.last_update < oldest {
                oldest = a.last_update;
                victim = Some(k.clone());
            }
        }
        if let Some(v) = victim {
            self.drop_key(&v);
        }
    }
}

/// LRU de packetId vistos (2048 entradas por defecto).
#[derive(Debug)]
pub struct PacketDeduplicator {
    seen: LinkedHashSet<[u8; 16]>,
    capacity: usize,
}

impl Default for PacketDeduplicator {
    fn default() -> Self {
        Self::new(protocol::DEDUP_CAPACITY)
    }
}

impl PacketDeduplicator {
    pub fn new(capacity: usize) -> Self {
        PacketDeduplicator {
            seen: LinkedHashSet::new(),
            capacity,
        }
    }

    /// true si ya se vio (descartar). Si es nuevo, lo registra.
    pub fn should_drop(&mut self, packet_id: &[u8; 16]) -> bool {
        if self.seen.contains(packet_id) {
            self.seen.to_back(packet_id);
            return true;
        }
        self.seen.insert(*packet_id);
        while self.seen.len() > self.capacity {
            self.seen.pop_front();
        }
        false
    }

    pub fn size(&self) -> usize {
        self.seen.len()
    }

    pub fn clear(&mut self) {
        self.seen.clear();
    }
}

/// Regla de retransmisión de Neo Mambí: 1 < TTL ≤ 15, no propio, no dirigido a
/// nosotros; se decrementa el TTL y se inunda a todos los enlaces menos el de llegada.
/// En Unbound además requiere consentimiento de relé (lo decide el nodo).
pub mod relay_rule {
    use super::*;

    pub fn should_relay(p: &Packet, me: &PeerId) -> bool {
        if p.ttl <= 1 || p.ttl > protocol::MAX_TTL {
            return false;
        }
        if p.sender == *me {
            return false;
        }
        p.recipient.is_none_or(|r| r != *me)
    }

    pub fn decrement(p: &Packet) -> Packet {
        p.with_ttl(p.ttl.saturating_sub(1))
    }
}
