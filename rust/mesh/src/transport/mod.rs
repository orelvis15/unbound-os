// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
//! Abstracciones de transporte: un enlace es un vecino directo que entrega
//! tramas completas (Bluetooth, Wi-Fi Aware, Wi-Fi Direct o la red en memoria de
//! las pruebas). El núcleo no conoce Android.

mod framing;
mod memory;

pub use framing::LengthPrefixedFraming;
pub use memory::InMemoryNetwork;

use std::sync::Arc;

/// Vecino directo (`Link`).
pub trait Link: Send + Sync {
    /// Identificador estable mientras el enlace esté arriba.
    fn id(&self) -> String;
    /// Tamaño máximo de trama que el enlace entrega de una vez.
    fn max_frame_size(&self) -> i32;
    /// Envía una trama completa. false si el enlace ya no está.
    fn send(&self, frame: &[u8]) -> bool;
}

/// Eventos de un transporte hacia el nodo (`TransportListener`).
pub trait TransportListener: Send + Sync {
    fn on_link_up(&self, link: Arc<dyn Link>);
    fn on_link_down(&self, link_id: &str);
    fn on_frame(&self, link_id: &str, frame: &[u8]);
}

/// Transporte que descubre vecinos y abre enlaces (`Transport`).
pub trait Transport: Send + Sync {
    fn start(&self, listener: Arc<dyn TransportListener>);
    fn stop(&self);
}
