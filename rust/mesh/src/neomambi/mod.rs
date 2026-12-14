// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
//! Capa de compatibilidad con Neo Mambí Mesh Chat (wire v2, freedom-mesh 0.1.0):
//! paquetes, firma, compresión, TLV, ANNOUNCE, QR, fragmentos, deduplicación,
//! regla de relé y sesiones Noise XX.

pub mod codec;
pub mod constants;
pub mod contact_url;
pub mod fragment;
pub mod packet;
pub mod payloads;
pub mod session;

pub use codec::{compression, signing, tlv};
pub use constants::{message_type, packet_flags, protocol};
pub use contact_url::ContactUrl;
pub use fragment::{
    FragmentPayload, FragmentReassembler, PacketDeduplicator, Reassembled, fragmenter, relay_rule,
};
pub use packet::{Packet, PeerId};
pub use payloads::{Announcement, FilePacket, NoisePayload, PrivateMessage};
pub use session::{NoiseSession, NoiseSessionManager, SessionState, Step};
