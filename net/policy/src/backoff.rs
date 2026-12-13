//! Espera exponencial entre reintentos: de 1 a 60 segundos con variación
//! aleatoria (§5).
//!
//! La fuente aleatoria se recibe como parámetro para que el cálculo sea
//! determinista en las pruebas. En producción se pasa un generador del
//! sistema.

use core::time::Duration;

/// Espera mínima.
pub const BACKOFF_MIN: Duration = Duration::from_secs(1);
/// Espera máxima.
pub const BACKOFF_MAX: Duration = Duration::from_secs(60);

/// Variación aplicada: ±20 % de la espera nominal.
const JITTER_DIVISOR: u64 = 5;

/// Estado de reintentos con espera exponencial.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Backoff {
    attempt: u32,
}

impl Backoff {
    /// Sin intentos fallidos.
    pub const fn new() -> Backoff {
        Backoff { attempt: 0 }
    }

    /// Número de fallos consecutivos registrados.
    pub const fn attempt(&self) -> u32 {
        self.attempt
    }

    /// Espera nominal (sin variación) para el intento `attempt`:
    /// 1, 2, 4, 8, 16, 32, 60, 60… segundos.
    pub fn nominal(attempt: u32) -> Duration {
        let secs = if attempt >= 6 { 64 } else { 1u64 << attempt };
        Duration::from_secs(secs).min(BACKOFF_MAX)
    }

    /// Calcula la próxima espera y cuenta un fallo más.
    ///
    /// `random` debe devolver valores uniformes en todo el rango de `u64`.
    /// El resultado siempre está en `[BACKOFF_MIN, BACKOFF_MAX]`.
    pub fn next_delay<R: FnMut() -> u64>(&mut self, mut random: R) -> Duration {
        let nominal_ms = Self::nominal(self.attempt).as_millis() as u64;
        self.attempt = self.attempt.saturating_add(1);
        let span = nominal_ms / JITTER_DIVISOR;
        // Desplazamiento uniforme en [-span, +span].
        let offset = random() % (2 * span + 1);
        let ms = (nominal_ms - span).saturating_add(offset);
        let min = BACKOFF_MIN.as_millis() as u64;
        let max = BACKOFF_MAX.as_millis() as u64;
        Duration::from_millis(ms.clamp(min, max))
    }

    /// Vuelve al primer intento (tras una conexión verificada).
    pub fn reset(&mut self) {
        self.attempt = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nominal_sequence() {
        let secs: Vec<u64> = (0..9).map(|a| Backoff::nominal(a).as_secs()).collect();
        assert_eq!(secs, [1, 2, 4, 8, 16, 32, 60, 60, 60]);
        assert_eq!(Backoff::nominal(u32::MAX), BACKOFF_MAX);
    }

    #[test]
    fn jitter_bounds_with_extreme_random_values() {
        // random = 0: extremo inferior (-20 %), con mínimo de 1 s.
        let mut b = Backoff::new();
        let low: Vec<u128> = (0..8).map(|_| b.next_delay(|| 0).as_millis()).collect();
        assert_eq!(low, [1000, 1600, 3200, 6400, 12800, 25600, 48000, 48000]);
        // random = máximo del rango de variación: extremo superior (+20 %), tope 60 s.
        let mut b = Backoff::new();
        let high: Vec<u128> = (0..8)
            .map(|a| {
                let span = Backoff::nominal(a).as_millis() as u64 / 5;
                b.next_delay(|| 2 * span).as_millis()
            })
            .collect();
        assert_eq!(high, [1200, 2400, 4800, 9600, 19200, 38400, 60000, 60000]);
    }

    #[test]
    fn always_within_one_and_sixty_seconds() {
        // Generador congruencial simple: suficiente para recorrer el rango.
        let mut x: u64 = 0x9E37_79B9_7F4A_7C15;
        let mut rng = move || {
            x = x
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            x
        };
        let mut b = Backoff::new();
        for _ in 0..10_000 {
            let d = b.next_delay(&mut rng);
            assert!(d >= BACKOFF_MIN && d <= BACKOFF_MAX, "{d:?}");
        }
        assert!(b.next_delay(|| u64::MAX) <= BACKOFF_MAX);
    }

    #[test]
    fn jitter_actually_varies() {
        let mut seen = std::collections::BTreeSet::new();
        for r in 0..50u64 {
            let mut b = Backoff { attempt: 5 };
            seen.insert(b.next_delay(|| r * 997));
        }
        assert!(seen.len() > 10);
    }

    #[test]
    fn reset_restarts_sequence() {
        let mut b = Backoff::new();
        for _ in 0..5 {
            b.next_delay(|| 0);
        }
        assert_eq!(b.attempt(), 5);
        b.reset();
        assert_eq!(b.next_delay(|| 0), BACKOFF_MIN);
    }

    #[test]
    fn attempt_counter_saturates() {
        let mut b = Backoff { attempt: u32::MAX };
        assert!(b.next_delay(|| 0) <= BACKOFF_MAX);
        assert_eq!(b.attempt(), u32::MAX);
    }
}
