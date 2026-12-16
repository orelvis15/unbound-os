// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
//! Protocolo de malla de Unbound OS (compatibilidad Neo Mambí wire v2 y entrega diferida).
//!
//! Port uno a uno de `apps/meshcore` (Java): mismos formatos de cable, mismos
//! registros persistentes, mismo consumo de aleatoriedad y mismos eventos. La
//! implementación Java es el oráculo (docs/RUST-NATIVO.md): cada módulo se prueba
//! contra los mismos vectores y contra la JVM por JNI (característica `jni`).
//!
//! El núcleo no usa `unsafe`; solo la frontera JNI (`jni_api`) lo necesita.
#![deny(unsafe_code)]

pub mod ble;
pub mod crypto;
pub mod egress;
pub mod envelope;
pub mod error;
pub mod history;
pub mod neomambi;
pub mod node;
pub mod noise;
pub mod service;
pub mod store;
pub mod transport;
pub mod util;

#[cfg(feature = "jni")]
#[allow(unsafe_code)]
mod jni_api;

pub use error::{Error, Result};
pub use node::{
    ADD_ALREADY_KNOWN, ADD_INVALID, ADD_KEY_CHANGED, ADD_OK, ADD_SELF, Contact, MeshConfig,
    MeshError, MeshListener, MeshNode, NodeError, QueueStats, Reason, RuntimeKind, message_state,
};
