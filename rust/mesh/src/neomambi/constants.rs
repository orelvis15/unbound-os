// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
// Valores canónicos del protocolo de Neo Mambí Mesh Chat (freedom-mesh 0.1.0).
//! Constantes del formato v2, tipos de paquete y banderas. Cambiarlas rompe la
//! interoperabilidad.

/// `ProtocolConstants`.
pub mod protocol {
    pub const VERSION_V1: u8 = 0x01;
    pub const VERSION_V2: u8 = 0x02;
    pub const HEADER_LEN_V1: usize = 13;
    pub const HEADER_LEN_V2: usize = 15;

    pub const PEER_ID_SIZE: usize = 8;
    pub const SIGNATURE_SIZE: usize = 64;
    pub const KEY_SIZE: usize = 32;

    pub const DEFAULT_TTL: u8 = 7;
    pub const MAX_TTL: u8 = 15;

    pub const COMPRESSION_MIN: usize = 256;
    pub const COMPRESSION_MAX_RATIO: i64 = 1032;

    pub const FRAGMENT_THRESHOLD: i32 = 512;
    pub const FRAGMENT_CHUNK: usize = 150;
    pub const FRAGMENT_TIMEOUT_MS: i64 = 30_000;
    pub const FRAGMENT_MAX_ASSEMBLIES: usize = 128;

    pub const TIMESTAMP_PAST_TOLERANCE_MS: i64 = 120_000;
    pub const TIMESTAMP_FUTURE_TOLERANCE_MS: i64 = 30_000;

    pub const DEDUP_CAPACITY: usize = 2048;

    pub const ANNOUNCE_INTERVAL_MS: i64 = 10_000;
    pub const PEER_TIMEOUT_MS: i64 = 20_000;
    pub const MAX_PEERS: usize = 512;
    pub const MAX_NICKNAME_CHARS: usize = 64;
    pub const FALLBACK_NICKNAME: &str = "Anónimo";

    pub const MAX_FILE_TRANSFER_BYTES: usize = 4 * 1024 * 1024;

    /// Ventana de marca temporal −120 s / +30 s aplicada a todo paquete recibido.
    pub fn timestamp_acceptable(packet_ts: i64, now: i64) -> bool {
        let drift = packet_ts.wrapping_sub(now);
        drift <= TIMESTAMP_FUTURE_TOLERANCE_MS
            && drift.wrapping_neg() <= TIMESTAMP_PAST_TOLERANCE_MS
    }
}

/// `MessageType`: tipos de paquete. Los valores son parte del protocolo de cable.
pub mod message_type {
    use super::protocol;

    pub const ANNOUNCE: u8 = 0x01;
    pub const MESSAGE: u8 = 0x02;
    pub const LEAVE: u8 = 0x03;
    pub const NOISE_HANDSHAKE: u8 = 0x10;
    pub const NOISE_ENCRYPTED: u8 = 0x11;
    pub const FRAGMENT: u8 = 0x20;
    pub const REQUEST_SYNC: u8 = 0x21;
    pub const FILE_TRANSFER: u8 = 0x22;
    /// Extensión de Unbound (versionada, ver EXTENSION.md). Los nodos Neo Mambí
    /// actuales no la conocen: la descartan al decodificar y no la retransmiten.
    pub const UNBOUND_ENVELOPE: u8 = 0x30;

    /// Tipos que entiende freedom-mesh 0.1.0.
    pub fn is_neo_mambi(t: u8) -> bool {
        matches!(
            t,
            ANNOUNCE
                | MESSAGE
                | LEAVE
                | NOISE_HANDSHAKE
                | NOISE_ENCRYPTED
                | FRAGMENT
                | REQUEST_SYNC
                | FILE_TRANSFER
        )
    }

    pub fn is_known(t: u8, unbound_extensions: bool) -> bool {
        is_neo_mambi(t) || (unbound_extensions && t == UNBOUND_ENVELOPE)
    }

    /// Contenido de usuario que puede ir en claro (y por tanto firmado).
    pub fn is_plain_content(t: u8) -> bool {
        t == MESSAGE || t == FILE_TRANSFER
    }

    /// Límite del payload lógico (descomprimido) aceptado al recibir.
    pub const fn max_payload(t: u8) -> usize {
        match t {
            FILE_TRANSFER | NOISE_ENCRYPTED => protocol::MAX_FILE_TRANSFER_BYTES + 64 * 1024,
            MESSAGE => 64 * 1024,
            FRAGMENT => 4 * 1024 + 13,
            UNBOUND_ENVELOPE => 20 * 1024,
            _ => 8 * 1024,
        }
    }

    /// Límite de bytes codificados de un original reconstruido a partir de fragmentos.
    pub const fn max_encoded(t: u8) -> usize {
        max_payload(t)
            + protocol::HEADER_LEN_V2
            + 2 * protocol::PEER_ID_SIZE
            + 1
            + 255 * protocol::PEER_ID_SIZE
            + protocol::SIGNATURE_SIZE
    }
}

/// `PacketFlags`: bits de la cabecera. Los reservados no se comprueban y se
/// conservan al retransmitir.
pub mod packet_flags {
    pub const HAS_RECIPIENT: u8 = 0x01;
    pub const HAS_SIGNATURE: u8 = 0x02;
    pub const IS_COMPRESSED: u8 = 0x04;
    pub const HAS_ROUTE: u8 = 0x08;
}
