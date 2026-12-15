// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
//! Reglas del servicio Android de la malla (`MeshService`), sin Android.
//!
//! El servicio reúne los datos (uid del llamante, argumentos de la API,
//! extras de `ACTION_BATTERY_CHANGED`) y aplica lo que decide este módulo.
//! El oráculo es `com.neomambi.unbound.meshcore.ServiceRules` (Java), y las
//! pruebas de la JVM comparan las dos implementaciones.

/// Uids por usuario de Android (`UserHandle.PER_USER_RANGE`).
pub const PER_USER_RANGE: i32 = 100_000;

/// El llamante puede usar el servicio.
pub const CALLER_OK: i32 = 0;
/// El llamante es de otro usuario o perfil.
pub const CALLER_OTHER_USER: i32 = 1;
/// El llamante es del mismo usuario pero con otra firma.
pub const CALLER_BAD_SIGNATURE: i32 = 2;

/// Cuerpo máximo de `sendLocal` (`IUnboundMesh.MAX_BODY_BYTES`).
pub const MAX_BODY_BYTES: i32 = 16_275;
/// Vida máxima de un mensaje en `sendLocal` (`IUnboundMesh.MAX_TTL_MILLIS`, 24 h).
pub const MAX_TTL_MILLIS: i64 = 86_400_000;

/// `BatteryManager.BATTERY_STATUS_CHARGING`.
pub const BATTERY_STATUS_CHARGING: i32 = 2;
/// `BatteryManager.BATTERY_STATUS_FULL`.
pub const BATTERY_STATUS_FULL: i32 = 5;

/// Quién puede llamar al servicio (§4): el propio proceso; si no, alguien del
/// mismo usuario con la misma firma (Ajustes). La firma solo se consulta
/// cuando hace falta, porque cuesta una llamada al gestor de paquetes.
pub fn caller_verdict<E>(
    caller_uid: i32,
    my_uid: i32,
    same_signature: impl FnOnce() -> Result<bool, E>,
) -> Result<i32, E> {
    if caller_uid == my_uid {
        return Ok(CALLER_OK);
    }
    // División entera de Java: trunca hacia cero, igual que `/` en Rust.
    if caller_uid / PER_USER_RANGE != my_uid / PER_USER_RANGE {
        return Ok(CALLER_OTHER_USER);
    }
    Ok(if same_signature()? {
        CALLER_OK
    } else {
        CALLER_BAD_SIGNATURE
    })
}

/// Argumentos de `sendLocal`: contacto presente, cuerpo de 1 a
/// [`MAX_BODY_BYTES`] octetos (`body_len` es -1 si es nulo) y vida en
/// (0, [`MAX_TTL_MILLIS`]].
pub fn send_args_valid(has_contact: bool, body_len: i32, ttl_millis: i64) -> bool {
    has_contact
        && body_len > 0
        && body_len <= MAX_BODY_BYTES
        && ttl_millis > 0
        && ttl_millis <= MAX_TTL_MILLIS
}

/// Nivel de batería para el nodo a partir de los extras de
/// `ACTION_BATTERY_CHANGED`: `None` si faltan (nivel negativo o escala no
/// positiva). El porcentaje se calcula como en Java (`level * 100 / scale`
/// en `int`, con el mismo desbordamiento) y carga también con la batería
/// llena.
pub fn battery(level: i32, scale: i32, status: i32) -> Option<(i32, bool)> {
    if level < 0 || scale <= 0 {
        return None;
    }
    let percent = level.wrapping_mul(100) / scale;
    let charging = status == BATTERY_STATUS_CHARGING || status == BATTERY_STATUS_FULL;
    Some((percent, charging))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::convert::Infallible;

    fn verdict(caller: i32, mine: i32, sig: bool) -> (i32, bool) {
        let asked = Cell::new(false);
        let v = caller_verdict(caller, mine, || {
            asked.set(true);
            Ok::<_, Infallible>(sig)
        })
        .unwrap();
        (v, asked.get())
    }

    #[test]
    fn callers() {
        // El propio proceso, sin consultar la firma.
        assert_eq!(verdict(10_123, 10_123, false), (CALLER_OK, false));
        // Mismo usuario: decide la firma.
        assert_eq!(verdict(10_001, 10_123, true), (CALLER_OK, true));
        assert_eq!(verdict(10_001, 10_123, false), (CALLER_BAD_SIGNATURE, true));
        // Sistema (uid 1000) en el usuario 0: también por firma.
        assert_eq!(verdict(1000, 10_123, false), (CALLER_BAD_SIGNATURE, true));
        // Otro usuario o perfil, sin consultar la firma aunque coincida.
        assert_eq!(verdict(1_010_123, 10_123, true), (CALLER_OTHER_USER, false));
        assert_eq!(verdict(10_123, 1_010_123, true), (CALLER_OTHER_USER, false));
        // Límite exacto entre usuarios.
        assert_eq!(verdict(99_999, 10_123, true), (CALLER_OK, true));
        assert_eq!(verdict(100_000, 10_123, true), (CALLER_OTHER_USER, false));
        // Uids negativos: truncamiento hacia cero, como Java (-1 / 100000 == 0).
        assert_eq!(verdict(-1, 10_123, false), (CALLER_BAD_SIGNATURE, true));
        assert_eq!(verdict(-100_000, 10_123, true), (CALLER_OTHER_USER, false));
    }

    #[test]
    fn signature_errors_propagate() {
        let r = caller_verdict(10_001, 10_123, || Err::<bool, &str>("excepción"));
        assert_eq!(r, Err("excepción"));
        // Sin consulta, el error no aparece.
        let r = caller_verdict(1_010_001, 10_123, || Err::<bool, &str>("excepción"));
        assert_eq!(r, Ok(CALLER_OTHER_USER));
    }

    #[test]
    fn send_args() {
        assert!(send_args_valid(true, 1, 1));
        assert!(send_args_valid(true, MAX_BODY_BYTES, MAX_TTL_MILLIS));
        assert!(!send_args_valid(false, 1, 1), "sin contacto");
        assert!(!send_args_valid(true, -1, 1), "cuerpo nulo");
        assert!(!send_args_valid(true, 0, 1), "cuerpo vacío");
        assert!(!send_args_valid(true, MAX_BODY_BYTES + 1, 1));
        assert!(!send_args_valid(true, 1, 0));
        assert!(!send_args_valid(true, 1, -1));
        assert!(!send_args_valid(true, 1, MAX_TTL_MILLIS + 1));
        assert!(!send_args_valid(true, i32::MAX, i64::MAX));
    }

    #[test]
    fn battery_levels() {
        assert_eq!(battery(50, 100, 1), Some((50, false)));
        assert_eq!(battery(3, 7, BATTERY_STATUS_CHARGING), Some((42, true)));
        assert_eq!(battery(100, 100, BATTERY_STATUS_FULL), Some((100, true)));
        assert_eq!(battery(0, 100, 3), Some((0, false)));
        assert_eq!(battery(-1, 100, 2), None);
        assert_eq!(battery(50, 0, 2), None);
        assert_eq!(battery(50, -100, 2), None);
        // Desbordamiento de int como en Java: 30.000.000 * 100 da negativo.
        assert_eq!(battery(30_000_000, 1, 4), Some((-1_294_967_296, false)));
        assert_eq!(
            battery(i32::MAX, 1, 2),
            Some((i32::MAX.wrapping_mul(100), true))
        );
    }
}
