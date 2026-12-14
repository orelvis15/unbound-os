// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
// Formato de cable portado de freedom-mesh (BinaryProtocol.kt, GPL-3.0-or-later).
//! Codificador del paquete Neo Mambí (big-endian):
//!
//! ```text
//! v2: version(1) type(1) ttl(1) ts(8) flags(1) len(4) | v1: ... len(2)
//! sender(8) [recipient(8)] [routeCount(1) hops(N*8), solo v2] payload(len) [firma(64)]
//! ```
//!
//! Se emite siempre v2; se acepta v1. `len` son los bytes del cable (tras comprimir).
//! También la firma (preimagen de PacketSigning.kt) y la compresión.

use super::constants::{message_type, packet_flags, protocol};
use super::packet::{Packet, PeerId};
use crate::crypto;
use crate::error::{Error, Result, check};
use crate::util::{ByteReader, ByteWriter};
use flate2::{Compress, Compression, Decompress, FlushCompress, FlushDecompress, Status};

pub fn encode(p: &Packet) -> Result<Vec<u8>> {
    encode_with(p, true)
}

pub fn encode_with(p: &Packet, compress_if_beneficial: bool) -> Result<Vec<u8>> {
    let logical = p.payload();
    let mut flags = p.flags;
    let compressed = if compress_if_beneficial {
        compression::maybe_compress(logical)
    } else {
        None
    };
    let wire_payload: &[u8] = match &compressed {
        Some(c) => {
            flags |= packet_flags::IS_COMPRESSED;
            c
        }
        None => logical,
    };
    let v2 = p.version == protocol::VERSION_V2;
    if !v2 && p.version != protocol::VERSION_V1 {
        return Err(Error::InvalidArgument("versión no soportada".into()));
    }
    let mut w = ByteWriter::with_capacity(64 + wire_payload.len());
    w.u8(p.version)
        .u8(p.ty)
        .u8(p.ttl)
        .u64(p.timestamp)
        .u8(flags);
    if v2 {
        w.u32_checked(wire_payload.len())?;
    } else {
        if wire_payload.len() > 0xFFFF {
            return Err(Error::InvalidArgument(
                "payload demasiado grande para v1".into(),
            ));
        }
        w.u16(wire_payload.len() as u16);
    }
    w.bytes(p.sender.as_bytes());
    if flags & packet_flags::HAS_RECIPIENT != 0 {
        let r = p
            .recipient
            .ok_or_else(|| Error::InvalidArgument("HAS_RECIPIENT sin destinatario".into()))?;
        w.bytes(r.as_bytes());
    }
    if flags & packet_flags::HAS_ROUTE != 0 {
        if !v2 {
            return Err(Error::InvalidArgument("HAS_ROUTE solo en v2".into()));
        }
        if p.route.len() > 255 {
            return Err(Error::InvalidArgument("ruta demasiado larga".into()));
        }
        w.u8(p.route.len() as u8);
        for hop in &p.route {
            w.bytes(hop.as_bytes());
        }
    }
    w.bytes(wire_payload);
    if flags & packet_flags::HAS_SIGNATURE != 0 {
        let s = p
            .signature()
            .ok_or_else(|| Error::InvalidArgument("HAS_SIGNATURE sin firma".into()))?;
        w.bytes(s);
    }
    Ok(w.into_vec())
}

/// Como [`decode`] pero devuelve `None` en vez de fallar (errores de formato o de argumento).
pub fn try_decode(wire: &[u8], unbound_extensions: bool) -> Option<Packet> {
    match decode(wire, unbound_extensions) {
        Ok(p) => Some(p),
        Err(Error::Wire(_) | Error::InvalidArgument(_)) => None,
        Err(_) => None,
    }
}

/// Decodifica con todas las comprobaciones de freedom-mesh: tipo conocido, TTL ≤ 15,
/// longitudes, límites por tipo antes y después de descomprimir y firma completa.
/// Con `unbound_extensions = false` se comporta como un nodo Neo Mambí (0x30 inválido).
pub fn decode(wire: &[u8], unbound_extensions: bool) -> Result<Packet> {
    check(
        wire.len() >= protocol::HEADER_LEN_V1,
        "paquete demasiado corto",
    )?;
    let mut r = ByteReader::new(wire);
    let version = r.u8()?;
    let ty = r.u8()?;
    check(
        message_type::is_known(ty, unbound_extensions),
        "tipo desconocido",
    )?;
    let ttl = r.u8()?;
    check(ttl <= protocol::MAX_TTL, "TTL fuera de rango")?;
    let ts = r.u64()?;
    let flags = r.u8()?;
    let len: u64 = if version == protocol::VERSION_V1 {
        u64::from(r.u16()?)
    } else if version == protocol::VERSION_V2 {
        u64::from(r.u32()?)
    } else {
        return Err(Error::Wire("versión no soportada".into()));
    };
    check(len <= i32::MAX as u64, "longitud negativa")?;
    let sender = PeerId::new(r.array::<8>()?);
    let mut recipient = None;
    if flags & packet_flags::HAS_RECIPIENT != 0 {
        recipient = Some(PeerId::new(r.array::<8>()?));
    }
    let mut route = Vec::new();
    if flags & packet_flags::HAS_ROUTE != 0 {
        check(version == protocol::VERSION_V2, "HAS_ROUTE en cabecera v1")?;
        let n = r.u8()? as usize;
        check(r.remaining() >= n * protocol::PEER_ID_SIZE, "ruta truncada")?;
        for _ in 0..n {
            route.push(PeerId::new(r.array::<8>()?));
        }
    }
    check(r.remaining() as u64 >= len, "payload truncado")?;
    let max = message_type::max_payload(ty);
    check(len <= max as u64, "payload demasiado grande para el tipo")?;
    let mut payload = r.bytes(len as usize)?;
    if flags & packet_flags::IS_COMPRESSED != 0 {
        payload = compression::decompress(&payload, max)?;
    }
    let mut sig = None;
    if flags & packet_flags::HAS_SIGNATURE != 0 {
        sig = Some(r.bytes(protocol::SIGNATURE_SIZE)?);
    }
    // Igual que freedom-mesh: los bytes sobrantes tras la firma se ignoran.
    Packet::new(
        version,
        ty,
        ttl,
        ts,
        flags,
        sender,
        recipient,
        route,
        payload,
        sig.as_deref(),
    )
}

/// Firma Ed25519 sobre los campos inmutables (PacketSigning.kt):
/// `"neomambi/pkt-sig/v1\0" || ver || type || ts(8) || sender(8) ||
/// (0x01||recipient | 0x00) || u32 len || payload lógico`. TTL, banderas y ruta quedan fuera.
pub mod signing {
    use super::*;

    const DOMAIN: &[u8] = b"neomambi/pkt-sig/v1\0";

    pub fn preimage(p: &Packet) -> Vec<u8> {
        let mut w = ByteWriter::with_capacity(DOMAIN.len() + 32 + p.payload_length());
        w.bytes(DOMAIN)
            .u8(p.version)
            .u8(p.ty)
            .u64(p.timestamp)
            .bytes(p.sender.as_bytes());
        match p.recipient {
            Some(r) => w.u8(1).bytes(r.as_bytes()),
            None => w.u8(0),
        };
        w.u32(p.payload_length() as u32).bytes(p.payload());
        w.into_vec()
    }

    pub fn sign(p: &Packet, ed25519_seed: &[u8; 32]) -> Packet {
        p.with_signature(Some(crypto::ed25519_sign(ed25519_seed, &preimage(p))))
    }

    /// Nunca falla: firma ausente o inválida devuelve false.
    pub fn verify(p: &Packet, signing_public_key: &[u8]) -> bool {
        match p.signature() {
            Some(sig) => crypto::ed25519_verify(signing_public_key, &preimage(p), sig),
            None => false,
        }
    }
}

/// Compresión del payload: `origSize u16 BE || DEFLATE crudo (nowrap)` si
/// 256 ≤ payload ≤ 65535 y ahorra bytes. Al recibir se limita la razón a 1032:1
/// y se exigen exactamente `origSize` bytes de salida. Usa la zlib del sistema
/// con los parámetros de `java.util.zip.Deflater(DEFAULT_COMPRESSION, true)`.
pub mod compression {
    use super::*;

    /// Devuelve el payload comprimido o `None` si no conviene comprimir.
    pub fn maybe_compress(payload: &[u8]) -> Option<Vec<u8>> {
        if payload.len() < protocol::COMPRESSION_MIN || payload.len() > 0xFFFF {
            return None;
        }
        let deflated = deflate(payload);
        if deflated.len() + 2 >= payload.len() {
            return None;
        }
        let mut out = Vec::with_capacity(deflated.len() + 2);
        out.extend_from_slice(&(payload.len() as u16).to_be_bytes());
        out.extend_from_slice(&deflated);
        Some(out)
    }

    /// DEFLATE crudo con nivel por defecto (6), ventana de 15 bits y memLevel 8.
    pub fn deflate(data: &[u8]) -> Vec<u8> {
        let mut c = Compress::new(Compression::new(6), false);
        let mut out = Vec::with_capacity(data.len().max(64) + 64);
        loop {
            let consumed = c.total_in() as usize;
            match c.compress_vec(&data[consumed..], &mut out, FlushCompress::Finish) {
                Ok(Status::StreamEnd) => break,
                Ok(_) => {
                    if out.len() == out.capacity() {
                        out.reserve(out.capacity().max(64));
                    }
                }
                Err(_) => break,
            }
        }
        out
    }

    /// Descomprime con límites; error de formato si los datos no cuadran.
    pub fn decompress(wire: &[u8], max_output: usize) -> Result<Vec<u8>> {
        check(wire.len() >= 2, "falta el tamaño original")?;
        let orig = usize::from(u16::from_be_bytes([wire[0], wire[1]]));
        check(orig > 0, "tamaño original inválido")?;
        let deflated_len = wire.len() - 2;
        check(
            (orig as i64) <= (deflated_len as i64) * protocol::COMPRESSION_MAX_RATIO,
            "razón de compresión imposible (bomba)",
        )?;
        check(orig <= max_output, "payload descomprimido demasiado grande")?;
        let input = &wire[2..];
        let mut inf = Decompress::new(false);
        let mut out = vec![0u8; orig];
        let mut produced = 0usize;
        let mut finished = false;
        let invalid = |_| Error::Wire("DEFLATE inválido".into());
        // Mismo bucle que Inflater.inflate de Java (zlib con Z_PARTIAL_FLUSH).
        while produced < orig {
            let in_before = inf.total_in() as usize;
            let out_before = inf.total_out() as usize;
            let status = inf.decompress(
                &input[in_before..],
                &mut out[produced..orig],
                FlushDecompress::None,
            );
            let n = inf.total_out() as usize - out_before;
            match status {
                Ok(Status::StreamEnd) => finished = true,
                Ok(_) => {}
                Err(e) => return Err(invalid(e)),
            }
            if n == 0 {
                let needs_input = inf.total_in() as usize >= input.len();
                if finished || needs_input {
                    break;
                }
            }
            produced += n;
        }
        check(
            produced == orig,
            "DEFLATE produce menos bytes de los declarados",
        )?;
        if !finished {
            let mut extra = [0u8; 1];
            let in_pos = inf.total_in() as usize;
            let out_before = inf.total_out();
            inf.decompress(&input[in_pos..], &mut extra, FlushDecompress::None)
                .map_err(invalid)?;
            check(
                inf.total_out() == out_before,
                "DEFLATE produce más bytes de los declarados",
            )?;
        }
        Ok(out)
    }
}

/// TLV-8 de Neo Mambí: `type(1) len(1) value`. Un valor de más de 255 bytes se
/// parte en TLV consecutivos del mismo tipo que el lector concatena en orden.
pub mod tlv {
    use super::*;

    /// Entrada TLV (tipo y valor).
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct Entry {
        pub ty: u8,
        pub value: Vec<u8>,
    }

    impl Entry {
        pub fn new(ty: u8, value: Vec<u8>) -> Self {
            Entry { ty, value }
        }
    }

    pub fn encode8(entries: &[Entry]) -> Vec<u8> {
        let mut w = ByteWriter::new();
        for e in entries {
            if e.value.is_empty() {
                w.u8(e.ty).u8(0);
                continue;
            }
            for chunk in e.value.chunks(255) {
                w.u8(e.ty).u8(chunk.len() as u8).bytes(chunk);
            }
        }
        w.into_vec()
    }

    /// Valores decodificados en orden de primera aparición.
    #[derive(Debug, Clone, Default)]
    pub struct Map(Vec<(u8, Vec<u8>)>);

    impl Map {
        pub fn get(&self, ty: u8) -> Option<&[u8]> {
            self.0
                .iter()
                .find(|(t, _)| *t == ty)
                .map(|(_, v)| v.as_slice())
        }

        pub fn entries(&self) -> &[(u8, Vec<u8>)] {
            &self.0
        }
    }

    /// Decodifica y concatena valores repetidos; conserva el orden de primera aparición.
    pub fn decode8(bytes: &[u8]) -> Result<Map> {
        let mut r = ByteReader::new(bytes);
        let mut parts: Vec<(u8, Vec<u8>)> = Vec::new();
        while !r.is_exhausted() {
            check(r.remaining() >= 2, "cabecera TLV-8 truncada")?;
            let ty = r.u8()?;
            let len = r.u8()? as usize;
            let v = r.bytes(len)?;
            match parts.iter_mut().find(|(t, _)| *t == ty) {
                Some((_, acc)) => acc.extend_from_slice(&v),
                None => parts.push((ty, v)),
            }
        }
        Ok(Map(parts))
    }
}
