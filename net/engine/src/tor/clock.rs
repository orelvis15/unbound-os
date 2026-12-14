//! Suelo del reloj: una fecha por debajo de la cual el reloj del teléfono
//! está mal sin ninguna duda, porque este motor se compiló después.
//!
//! Sirve para explicar un arranque de Tor fallido con el reloj atrasado. En
//! ese caso Arti no lo sabe decir: los certificados de los relés solo tienen
//! fecha de caducidad, así que el saludo con ellos sale bien, y lo que falla
//! es el consenso, que parece de un futuro lejano (`BlockageKind::CantBootstrap`
//! de Arti, como cualquier otro atasco). El caso contrario, el reloj
//! adelantado, sí lo detecta Arti por la caducidad de esos certificados.
//!
//! El suelo es la fecha de [`FLOOR_SECS`], o `SOURCE_DATE_EPOCH` al compilar
//! si es posterior (las compilaciones reproducibles la fijan a la del commit).
//! Un suelo viejo no da falsos avisos, solo detecta menos.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// 2026-12-01T00:00:00Z. Se adelanta al publicar versiones.
const FLOOR_SECS: u64 = 1_796_083_200;

/// Margen: el consenso de Tor se acepta hasta un día antes de su
/// `valid-after` (`pre_valid_tolerance` de Arti); con menos desfase que eso
/// Tor funciona y el aviso no tendría sentido.
pub const TOLERANCE: Duration = Duration::from_secs(24 * 3600);

/// Plazo de arranque con el reloj por debajo del suelo: el mismo que espera
/// Arti antes de declarar un atasco.
pub const BOOTSTRAP_BUDGET: Duration = Duration::from_secs(60);

/// Segundos desde 1970 de una cadena decimal; `None` si no lo es.
const fn parse_secs(s: &str) -> Option<u64> {
    let b = s.as_bytes();
    if b.is_empty() || b.len() > 19 {
        return None;
    }
    let mut v: u64 = 0;
    let mut i = 0;
    while i < b.len() {
        let d = b[i];
        if d < b'0' || d > b'9' {
            return None;
        }
        v = v * 10 + (d - b'0') as u64;
        i += 1;
    }
    Some(v)
}

/// El suelo efectivo, en segundos desde 1970.
pub const fn floor_secs() -> u64 {
    match option_env!("SOURCE_DATE_EPOCH") {
        Some(s) => match parse_secs(s) {
            Some(v) if v > FLOOR_SECS => v,
            _ => FLOOR_SECS,
        },
        None => FLOOR_SECS,
    }
}

/// `Some("tor-clock")` si `now` queda más de [`TOLERANCE`] por debajo de
/// `floor` (segundos desde 1970).
pub fn cause_at(now: SystemTime, floor: u64) -> Option<&'static str> {
    let floor = UNIX_EPOCH + Duration::from_secs(floor);
    match floor.duration_since(now) {
        Ok(behind) if behind > TOLERANCE => Some("tor-clock"),
        _ => None,
    }
}

/// [`cause_at`] con la hora del sistema y el suelo de esta compilación.
pub fn cause() -> Option<&'static str> {
    cause_at(SystemTime::now(), floor_secs())
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: u64 = 24 * 3600;

    fn at(secs: u64) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(secs)
    }

    #[test]
    fn two_years_behind_the_floor_is_a_wrong_clock() {
        assert_eq!(
            cause_at(at(FLOOR_SECS - 730 * DAY), FLOOR_SECS),
            Some("tor-clock")
        );
    }

    #[test]
    fn within_a_day_of_the_floor_or_after_it_says_nothing() {
        assert_eq!(cause_at(at(FLOOR_SECS - DAY + 1), FLOOR_SECS), None);
        assert_eq!(cause_at(at(FLOOR_SECS - DAY), FLOOR_SECS), None);
        assert_eq!(
            cause_at(at(FLOOR_SECS - DAY - 1), FLOOR_SECS),
            Some("tor-clock")
        );
        assert_eq!(cause_at(at(FLOOR_SECS), FLOOR_SECS), None);
        // Adelantado: no se puede saber desde aquí (lo dice Arti).
        assert_eq!(cause_at(at(FLOOR_SECS + 730 * DAY), FLOOR_SECS), None);
    }

    #[test]
    fn the_effective_floor_is_never_below_the_constant() {
        assert!(floor_secs() >= FLOOR_SECS);
        // Y el reloj del equipo que compila no está por debajo de él.
        assert_eq!(cause(), None);
    }

    #[test]
    fn source_date_epoch_parsing() {
        assert_eq!(parse_secs("1796083200"), Some(1_796_083_200));
        assert_eq!(parse_secs(""), None);
        assert_eq!(parse_secs("17x"), None);
        assert_eq!(parse_secs("-1"), None);
        assert_eq!(parse_secs("99999999999999999999"), None);
    }
}
