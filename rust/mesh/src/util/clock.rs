// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
//! Reloj inyectable (milisegundos desde la época UTC) para pruebas deterministas.

use std::time::{SystemTime, UNIX_EPOCH};

/// Reloj (`Clock` de meshcore).
pub trait Clock: Send + Sync {
    fn now_millis(&self) -> i64;
}

/// Reloj del sistema (`Clock.SYSTEM`, `System.currentTimeMillis`).
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now_millis(&self) -> i64 {
        match SystemTime::now().duration_since(UNIX_EPOCH) {
            Ok(d) => i64::try_from(d.as_millis()).unwrap_or(i64::MAX),
            Err(e) => -i64::try_from(e.duration().as_millis()).unwrap_or(i64::MAX),
        }
    }
}
