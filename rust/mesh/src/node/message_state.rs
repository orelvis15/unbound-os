// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
//! Estados de un mensaje propio (§9). RELAY_ACCEPTED nunca se muestra como
//! entregado: solo DELIVERED (recibo autenticado del destinatario) lo es.

pub const UNKNOWN: i32 = 0;
pub const QUEUED: i32 = 1;
pub const RELAY_ACCEPTED: i32 = 2;
pub const DELIVERED: i32 = 3;
pub const EXPIRED: i32 = 4;
pub const REJECTED: i32 = 5;

pub fn name(s: i32) -> &'static str {
    match s {
        QUEUED => "QUEUED",
        RELAY_ACCEPTED => "RELAY_ACCEPTED",
        DELIVERED => "DELIVERED",
        EXPIRED => "EXPIRED",
        REJECTED => "REJECTED",
        _ => "UNKNOWN",
    }
}

/// Etiqueta en español para la interfaz.
pub fn label(s: i32) -> &'static str {
    match s {
        QUEUED => "En cola",
        RELAY_ACCEPTED => "Aceptado por relé",
        DELIVERED => "Entregado",
        EXPIRED => "Caducado",
        REJECTED => "Cancelado",
        _ => "Desconocido",
    }
}
