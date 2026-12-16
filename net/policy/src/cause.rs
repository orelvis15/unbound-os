//! Texto para la persona usuaria a partir de la causa del estado: puerto de
//! `TunnelStatus.describeCause` y `describeWithLastFailure` (apps/common).
//!
//! Las causas del motor son códigos (net/engine/README.md): se traducen y se
//! deja el código entre paréntesis para soporte. Las del servicio ya son texto
//! y se devuelven tal cual, igual que un código desconocido.

use crate::jlang::{starts_with, utf16, JavaString};
use crate::tunnel::{STATE_READY_TOR, STATE_READY_VPN};

fn cause_text(c: &[u16]) -> Option<&'static str> {
    if starts_with(c, "invalid-config:") {
        return Some("Configuración no válida. Importa otra configuración firmada.");
    }
    if starts_with(c, "bootstrap ") {
        return Some("Conectando con Tor…");
    }
    let code = String::from_utf16(c).ok()?;
    Some(match code.as_str() {
        "mode-block" => "Bloqueo elegido: no sale tráfico.",
        "stale-generation" | "superseded" | "network-changed" => "Reconectando…",
        "handshake" => "Conectando con el servidor VPN…",
        "dns-probe" | "tor-probe" => "Comprobando la conexión…",
        "verified" => "Conexión comprobada.",
        "handshake-timeout" => {
            "El servidor VPN no responde; puede que la red lo bloquee. Se reintentará."
        }
        "wg-expired" | "wg-no-reply" => {
            "El servidor VPN dejó de responder; puede que la red lo bloquee. Se reintentará."
        }
        "bootstrap-timeout" | "bootstrap-failed" => {
            "No se pudo conectar con Tor; puede que la red lo bloquee. \
             Se reintentará. Si sigue igual, prueba con otros puentes."
        }
        "tor-clock" => {
            "La fecha y la hora del teléfono no son correctas y Tor no puede conectar así. \
             Corrígelas en los ajustes del sistema."
        }
        "verify-timeout" | "verify-failed" => "No se pudo comprobar la conexión. Se reintentará.",
        "bridges-locked" => {
            "Desbloquea el teléfono: los puentes de Tor están cifrados y Tor no sale sin ellos."
        }
        "bridges-expired" => {
            "Los puentes de Tor venían en una configuración que ya no está vigente. \
             Añade otros en Ajustes o importa otra configuración."
        }
        "bridges-lost" => {
            "Los puentes de Tor que usabas ya no están. Añade otros en Ajustes o elige dejar de usar puentes."
        }
        "pt-unsupported" => "Este tipo de puente aún no está soportado. Usa puentes webtunnel, obfs4 o snowflake.",
        "pt-unavailable" => "Esta versión solo admite puentes directos.",
        "pt-start" | "pt-config" | "pt-random" => {
            "No arrancó el transporte de los puentes. Se reintentará."
        }
        "verify-config" | "tor-init" | "tor-config" | "tor-storage" | "tor-runtime"
        | "protect-failed" | "socket-error" | "tun-error" => "Error interno. Se reintentará.",
        _ => return None,
    })
}

/// `TunnelStatus.describeCause(cause)`; `None` es `null`.
pub fn describe_cause(cause: Option<&[u16]>) -> JavaString {
    let Some(cause) = cause.filter(|c| !c.is_empty()) else {
        return Vec::new();
    };
    match cause_text(cause) {
        None => cause.to_vec(),
        Some(text) => {
            let mut out = utf16(text);
            out.extend(utf16(" ("));
            out.extend_from_slice(cause);
            out.push(u16::from(b')'));
            out
        }
    }
}

/// `TunnelStatus.describeWithLastFailure(state, cause, lastFailure)`: causa
/// actual y, si aún no hay conexión y el último fallo es otro, ese fallo en
/// una segunda línea.
pub fn describe_with_last_failure(
    state: i32,
    cause: Option<&[u16]>,
    last_failure: Option<&[u16]>,
) -> JavaString {
    let now = describe_cause(cause);
    let ready = state == STATE_READY_TOR || state == STATE_READY_VPN;
    let Some(last) = last_failure else { return now };
    if ready || last.is_empty() || Some(last) == cause {
        return now;
    }
    let mut out = now;
    out.extend(utf16("\nÚltimo fallo: "));
    out.extend(describe_cause(Some(last)));
    out
}

#[cfg(test)]
mod tests {
    //! Casos de `CauseTextTest.java`.
    use super::*;
    use crate::jlang::lossy;
    use crate::tunnel::{STATE_BLOCKED, STATE_CONNECTING};

    fn d(c: &str) -> String {
        lossy(&describe_cause(Some(&utf16(c))))
    }

    fn dl(state: i32, cause: &str, last: &str) -> String {
        lossy(&describe_with_last_failure(
            state,
            Some(&utf16(cause)),
            Some(&utf16(last)),
        ))
    }

    #[test]
    fn engine_codes_are_explained_and_kept_for_support() {
        let t = d("bootstrap-timeout");
        assert!(t.contains("puentes"), "{t}");
        assert!(t.ends_with("(bootstrap-timeout)"), "{t}");
        assert!(d("pt-unsupported").contains("obfs4"));
        assert!(d("invalid-config:tor.bridges").ends_with("(invalid-config:tor.bridges)"));
        assert!(d("bootstrap 40%").starts_with("Conectando con Tor"));
    }

    #[test]
    fn service_text_and_unknown_codes_pass_through() {
        assert_eq!(d("sin red"), "sin red");
        assert_eq!(d("cambio de modo"), "cambio de modo");
        assert_eq!(d("algo-nuevo"), "algo-nuevo");
        assert_eq!(lossy(&describe_cause(None)), "");
        assert_eq!(d(""), "");
    }

    #[test]
    fn last_failure_is_shown_only_while_not_connected() {
        let t = dl(STATE_CONNECTING, "bootstrap 0%", "bootstrap-timeout");
        assert!(t.starts_with("Conectando con Tor"), "{t}");
        assert!(t.contains("\nÚltimo fallo: "), "{t}");
        assert!(t.ends_with("(bootstrap-timeout)"), "{t}");
        assert_eq!(
            d("verified"),
            dl(STATE_READY_TOR, "verified", "bootstrap-timeout")
        );
        assert_eq!(
            d("bootstrap-timeout"),
            dl(STATE_BLOCKED, "bootstrap-timeout", "bootstrap-timeout")
        );
        assert_eq!(dl(STATE_BLOCKED, "sin red", ""), "sin red");
        // Causa nula con último fallo: solo la segunda línea tras un texto vacío.
        let t = lossy(&describe_with_last_failure(
            STATE_BLOCKED,
            None,
            Some(&utf16("x")),
        ));
        assert_eq!(t, "\nÚltimo fallo: x");
    }
}
