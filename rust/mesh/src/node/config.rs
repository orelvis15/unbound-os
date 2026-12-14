// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
//! Configuración del nodo (`MeshConfig`). Los valores por defecto son los de la
//! especificación (§6 límites, §8 batería).

use crate::error::{Error, Result};
use crate::neomambi::protocol;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MeshConfig {
    /// Apodo propio (ANNOUNCE y tarjeta QR).
    pub nickname: Option<String>,
    /// Habla la extensión 0x30 (entrega diferida). Con false se comporta como Neo Mambí.
    pub unbound_extensions: bool,
    /// Si el destinatario está en alcance, entrega también por Noise XX.
    pub live_noise_delivery: bool,
    pub max_hops: i32,
    pub profile_queue_bytes: i64,
    pub neighbour_queue_bytes: i64,
    pub low_battery_percent: i32,
    pub relay_on_low_battery: bool,
    /// Reintento de oferta al mismo vecino.
    pub offer_retry_ms: i64,
    /// Reintento tras un rechazo por política.
    pub policy_retry_ms: i64,
    pub announce_interval_ms: i64,
    /// Bytes de paquete codificado a partir de los que se fragmenta.
    pub fragment_threshold: i32,
    /// Margen de reloj aceptado en caducidades ajenas.
    pub max_clock_skew_ms: i64,
    /// Tope de IDs vistos persistidos (§6: ≥ 65 536 o 24 h).
    pub max_seen_ids: i32,
    /// Cuánto se recuerda el estado de un mensaje propio tras caducar.
    pub state_retention_ms: i64,
    /// Vida de los recibos autenticados.
    pub receipt_lifetime_ms: i64,
}

impl Default for MeshConfig {
    fn default() -> Self {
        MeshConfig {
            nickname: Some(protocol::FALLBACK_NICKNAME.to_string()),
            unbound_extensions: true,
            live_noise_delivery: true,
            max_hops: 4,
            profile_queue_bytes: 32 * 1024 * 1024,
            neighbour_queue_bytes: 2 * 1024 * 1024,
            low_battery_percent: 20,
            relay_on_low_battery: false,
            offer_retry_ms: 5_000,
            policy_retry_ms: 60_000,
            announce_interval_ms: protocol::ANNOUNCE_INTERVAL_MS,
            fragment_threshold: protocol::FRAGMENT_THRESHOLD,
            max_clock_skew_ms: 10 * 60_000,
            max_seen_ids: 65_536,
            state_retention_ms: 24 * 3600 * 1000,
            receipt_lifetime_ms: 24 * 3600 * 1000,
        }
    }
}

impl MeshConfig {
    pub fn nickname(mut self, n: &str) -> Self {
        self.nickname = Some(n.to_string());
        self
    }

    pub fn unbound_extensions(mut self, v: bool) -> Self {
        self.unbound_extensions = v;
        self
    }

    pub fn live_noise_delivery(mut self, v: bool) -> Self {
        self.live_noise_delivery = v;
        self
    }

    pub fn profile_queue_bytes(mut self, v: i64) -> Self {
        self.profile_queue_bytes = v;
        self
    }

    pub fn neighbour_queue_bytes(mut self, v: i64) -> Self {
        self.neighbour_queue_bytes = v;
        self
    }

    pub fn max_hops(mut self, v: i32) -> Result<Self> {
        if !(1..=4).contains(&v) {
            return Err(Error::InvalidArgument("maxHops fuera de 1..4".into()));
        }
        self.max_hops = v;
        Ok(self)
    }

    pub fn offer_retry_ms(mut self, v: i64) -> Self {
        self.offer_retry_ms = v;
        self
    }

    pub fn policy_retry_ms(mut self, v: i64) -> Self {
        self.policy_retry_ms = v;
        self
    }

    pub fn relay_on_low_battery(mut self, v: bool) -> Self {
        self.relay_on_low_battery = v;
        self
    }

    pub fn max_seen_ids(mut self, v: i32) -> Self {
        self.max_seen_ids = v;
        self
    }
}
