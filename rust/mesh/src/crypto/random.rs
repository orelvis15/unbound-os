// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
//! Fuente de aleatoriedad inyectable (`RandomSource` de meshcore).

/// Fuente de aleatoriedad. En producción [`OsRandom`]; en pruebas, una determinista.
///
/// El núcleo pide siempre los mismos tamaños y en el mismo orden que meshcore,
/// así una misma fuente con semilla produce los mismos bytes en ambas versiones.
pub trait RandomSource: Send + Sync {
    fn next_bytes(&self, out: &mut [u8]);

    fn bytes(&self, n: usize) -> Vec<u8> {
        let mut b = vec![0u8; n];
        self.next_bytes(&mut b);
        b
    }
}

/// Aleatoriedad criptográfica del sistema operativo (getrandom).
#[derive(Debug, Clone, Copy, Default)]
pub struct OsRandom;

impl RandomSource for OsRandom {
    fn next_bytes(&self, out: &mut [u8]) {
        getrandom::fill(out).expect("getrandom no disponible");
    }
}

/// N bytes de una fuente como array (también para `&dyn RandomSource`).
pub fn random_array<const N: usize>(random: &dyn RandomSource) -> [u8; N] {
    let mut b = [0u8; N];
    random.next_bytes(&mut b);
    b
}
