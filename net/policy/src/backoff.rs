//! Espera exponencial entre reintentos: de 1 a 60 segundos con variación
//! aleatoria de ±20 % (§5).
//!
//! Es la misma fórmula que `core/Backoff.java`, operación por operación, para
//! que con la misma fuente aleatoria den las mismas esperas:
//!
//! ```text
//! base   = min(1000 << min(intento, 6), 60000)
//! espera = clamp(Math.round(base · (0,8 + 0,4 · r)), 1000, 60000),  r ∈ [0, 1)
//! ```
//!
//! El contador de intentos es un `int` de Java: tras 2³¹ fallos seguidos da la
//! vuelta igual que en Java y la espera sigue dentro de [1 s, 60 s].
//!
//! La fuente aleatoria se recibe como parámetro para que el cálculo sea
//! determinista en las pruebas. En producción es `SecureRandom::nextDouble`.

use core::time::Duration;

use crate::jlang::math_round;

/// Espera mínima en milisegundos (`Backoff.MIN_MILLIS`).
pub const BACKOFF_MIN_MILLIS: i64 = 1_000;
/// Espera máxima en milisegundos (`Backoff.MAX_MILLIS`).
pub const BACKOFF_MAX_MILLIS: i64 = 60_000;
/// Espera mínima.
pub const BACKOFF_MIN: Duration = Duration::from_millis(BACKOFF_MIN_MILLIS as u64);
/// Espera máxima.
pub const BACKOFF_MAX: Duration = Duration::from_millis(BACKOFF_MAX_MILLIS as u64);

/// Estado de reintentos con espera exponencial.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Backoff {
    attempt: i32,
}

impl Backoff {
    /// Sin intentos fallidos.
    pub const fn new() -> Backoff {
        Backoff { attempt: 0 }
    }

    /// Número de fallos consecutivos registrados (`attempts()`).
    pub const fn attempts(&self) -> i32 {
        self.attempt
    }

    /// Espera nominal (sin variación) para el intento `attempt`:
    /// 1, 2, 4, 8, 16, 32, 60, 60… segundos.
    pub fn nominal_millis(attempt: i32) -> i64 {
        // `long << int` de Java: solo cuentan los 6 bits bajos del desplazamiento.
        let shift = (attempt.min(6) as u32) & 63;
        let base = BACKOFF_MIN_MILLIS.wrapping_shl(shift);
        if base > BACKOFF_MAX_MILLIS {
            BACKOFF_MAX_MILLIS
        } else {
            base
        }
    }

    /// Primera mitad de `nextDelayMillis()`: espera nominal del intento actual
    /// y un fallo más en la cuenta. Java cuenta el fallo antes de pedir el
    /// número aleatorio; quien use las dos mitades por separado debe respetar
    /// ese orden (lo hace [`Backoff::next_delay_millis_with`]).
    pub fn begin_attempt(&mut self) -> i64 {
        let base = Self::nominal_millis(self.attempt);
        self.attempt = self.attempt.wrapping_add(1);
        base
    }

    /// Segunda mitad: aplica la variación con `random` ∈ [0, 1) y acota.
    /// Cualquier otro valor (negativo, NaN, infinito) también queda acotado.
    pub fn delay_for(base: i64, random: f64) -> i64 {
        let jitter = 0.8 + 0.4 * random;
        let delay = math_round(base as f64 * jitter);
        BACKOFF_MIN_MILLIS.max(BACKOFF_MAX_MILLIS.min(delay))
    }

    /// Calcula la próxima espera y cuenta un fallo más.
    ///
    /// El resultado siempre está en `[BACKOFF_MIN_MILLIS, BACKOFF_MAX_MILLIS]`.
    pub fn next_delay_millis(&mut self, random: f64) -> i64 {
        let base = self.begin_attempt();
        Self::delay_for(base, random)
    }

    /// Igual que [`Backoff::next_delay_millis`], con una fuente que puede
    /// fallar (en JNI, una excepción de Java). Si falla, el fallo ya quedó
    /// contado, como en Java.
    pub fn next_delay_millis_with<E>(
        &mut self,
        random: impl FnOnce() -> Result<f64, E>,
    ) -> Result<i64, E> {
        let base = self.begin_attempt();
        Ok(Self::delay_for(base, random()?))
    }

    /// Calcula la próxima espera como [`Duration`].
    pub fn next_delay(&mut self, random: f64) -> Duration {
        Duration::from_millis(self.next_delay_millis(random) as u64)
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
        let secs: Vec<i64> = (0..9).map(|a| Backoff::nominal_millis(a) / 1000).collect();
        assert_eq!(secs, [1, 2, 4, 8, 16, 32, 60, 60, 60]);
        assert_eq!(Backoff::nominal_millis(i32::MAX), BACKOFF_MAX_MILLIS);
    }

    /// `BackoffTest.exponentialWithinBounds`.
    #[test]
    fn exponential_within_bounds() {
        let mut b = Backoff::new();
        let got: Vec<i64> = (0..8).map(|_| b.next_delay_millis(0.5)).collect();
        assert_eq!(got, [1000, 2000, 4000, 8000, 16000, 32000, 60000, 60000]);
    }

    /// `BackoffTest.jitterNeverLeavesRange`.
    #[test]
    fn jitter_never_leaves_range() {
        for r in [0.0, 0.999999] {
            let mut b = Backoff::new();
            for _ in 0..20 {
                let d = b.next_delay_millis(r);
                assert!((BACKOFF_MIN_MILLIS..=BACKOFF_MAX_MILLIS).contains(&d));
            }
        }
    }

    /// `BackoffTest.resetRestartsAtOneSecond`.
    #[test]
    fn reset_restarts_at_one_second() {
        let mut b = Backoff::new();
        b.next_delay_millis(0.5);
        b.next_delay_millis(0.5);
        b.reset();
        assert_eq!(b.next_delay_millis(0.5), 1000);
    }

    #[test]
    fn jitter_bounds_with_extreme_random_values() {
        // r = 0: extremo inferior (-20 %), con mínimo de 1 s.
        let mut b = Backoff::new();
        let low: Vec<i64> = (0..8).map(|_| b.next_delay_millis(0.0)).collect();
        assert_eq!(low, [1000, 1600, 3200, 6400, 12800, 25600, 48000, 48000]);
        // r → 1: extremo superior (+20 %), tope 60 s.
        let mut b = Backoff::new();
        let high: Vec<i64> = (0..8).map(|_| b.next_delay_millis(0.999_999_9)).collect();
        assert_eq!(high, [1200, 2400, 4800, 9600, 19200, 38400, 60000, 60000]);
    }

    #[test]
    fn hostile_random_values_stay_in_range() {
        for r in [
            -1e300,
            -1.0,
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
            7.5,
            1e300,
        ] {
            let mut b = Backoff::new();
            for _ in 0..10 {
                let d = b.next_delay_millis(r);
                assert!(
                    (BACKOFF_MIN_MILLIS..=BACKOFF_MAX_MILLIS).contains(&d),
                    "{r} {d}"
                );
            }
        }
    }

    #[test]
    fn attempt_counter_wraps_like_java_int() {
        let mut b = Backoff { attempt: i32::MAX };
        assert_eq!(b.next_delay_millis(0.5), 60000);
        assert_eq!(b.attempts(), i32::MIN);
        // 1000 << (i32::MIN & 63) = 1000 << 0.
        assert_eq!(b.next_delay_millis(0.5), 1000);
    }

    #[test]
    fn failing_random_source_still_counts_the_attempt() {
        let mut b = Backoff::new();
        assert_eq!(b.next_delay_millis_with(|| Err::<f64, ()>(())), Err(()));
        assert_eq!(b.attempts(), 1);
        assert_eq!(b.next_delay_millis_with(|| Ok::<f64, ()>(0.5)), Ok(2000));
    }
}
