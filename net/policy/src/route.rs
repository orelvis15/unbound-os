//! Decisión de encaminamiento: traducción literal del modelo de referencia
//! `route(mode, active, verified, proto)` de la especificación (§10).

use crate::mode::{Mode, Proto, Route};

/// Decide por dónde sale un flujo de aplicación.
///
/// Equivale exactamente al modelo Python de la especificación:
///
/// ```text
/// def route(mode, active, verified, proto):
///     if not verified or mode != active:
///         return "BLOCK"
///     if mode == "TOR" and proto in ("TCP", "DNS"):
///         return "TOR"
///     if mode == "VPN" and proto in ("TCP", "DNS", "UDP"):
///         return "VPN"
///     return "BLOCK"
/// ```
///
/// - `requested`: modo elegido por el usuario para esta generación.
/// - `active`: modo del transporte realmente establecido.
/// - `verified`: el transporte pasó la verificación (estado READY).
pub fn route(requested: Mode, active: Mode, verified: bool, proto: Proto) -> Route {
    if !verified || requested != active {
        return Route::Block;
    }
    match (requested, proto) {
        (Mode::Tor, Proto::Tcp | Proto::Dns) => Route::Tor,
        (Mode::Vpn, Proto::Tcp | Proto::Dns | Proto::Udp) => Route::Vpn,
        _ => Route::Block,
    }
}

/// Variante con códigos enteros para `NativeEngine.route`.
///
/// Cualquier código desconocido produce `ROUTE_BLOCK`.
pub fn route_codes(requested: i32, active: i32, verified: bool, proto: i32) -> i32 {
    match (
        Mode::from_code(requested),
        Mode::from_code(active),
        Proto::from_code(proto),
    ) {
        (Some(r), Some(a), Some(p)) => route(r, a, verified, p).code(),
        _ => Route::Block.code(),
    }
}

#[cfg(test)]
mod tests {
    //! Pruebas del modelo de referencia (§10) portadas una a una. Las cuatro
    //! pruebas restantes del modelo (malla) están en `tests/reference_model.rs`.
    use super::*;

    const MODES: [Mode; 2] = [Mode::Tor, Mode::Vpn];
    const PROTOS: [Proto; 3] = [Proto::Tcp, Proto::Udp, Proto::Dns];

    /// `test_down`: sin verificación todo se bloquea.
    #[test]
    fn test_down() {
        for m in MODES {
            for p in PROTOS {
                assert_eq!(route(m, m, false, p), Route::Block);
            }
        }
    }

    /// `test_downgrade`: el modo activo no coincide con el solicitado.
    #[test]
    fn test_downgrade() {
        assert_eq!(route(Mode::Tor, Mode::Vpn, true, Proto::Tcp), Route::Block);
    }

    /// `test_protocols`: VPN admite TCP/DNS/UDP; Tor solo TCP y DNS.
    #[test]
    fn test_protocols() {
        for p in PROTOS {
            assert_eq!(route(Mode::Vpn, Mode::Vpn, true, p), Route::Vpn);
            let expected = if p == Proto::Udp {
                Route::Block
            } else {
                Route::Tor
            };
            assert_eq!(route(Mode::Tor, Mode::Tor, true, p), expected);
        }
    }

    /// Comparación exhaustiva con el modelo de referencia escrito con cadenas.
    #[test]
    fn exhaustive_matches_reference_model() {
        fn reference(mode: &str, active: &str, verified: bool, proto: &str) -> &'static str {
            if !verified || mode != active {
                return "BLOCK";
            }
            if mode == "TOR" && (proto == "TCP" || proto == "DNS") {
                return "TOR";
            }
            if mode == "VPN" && (proto == "TCP" || proto == "DNS" || proto == "UDP") {
                return "VPN";
            }
            "BLOCK"
        }
        let modes = [Mode::Block, Mode::Tor, Mode::Vpn];
        let pname = |p: Proto| match p {
            Proto::Tcp => "TCP",
            Proto::Udp => "UDP",
            Proto::Dns => "DNS",
        };
        let rname = |r: Route| match r {
            Route::Block => "BLOCK",
            Route::Tor => "TOR",
            Route::Vpn => "VPN",
        };
        for m in modes {
            for a in modes {
                for v in [false, true] {
                    for p in PROTOS {
                        assert_eq!(
                            rname(route(m, a, v, p)),
                            reference(m.name(), a.name(), v, pname(p)),
                            "{m:?} {a:?} {v} {p:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn block_mode_never_routes() {
        for p in PROTOS {
            assert_eq!(route(Mode::Block, Mode::Block, true, p), Route::Block);
        }
    }

    #[test]
    fn codes_variant_blocks_unknown_codes() {
        assert_eq!(route_codes(1, 1, true, 0), Route::Tor.code());
        assert_eq!(route_codes(2, 2, true, 1), Route::Vpn.code());
        assert_eq!(route_codes(1, 1, true, 1), Route::Block.code());
        assert_eq!(route_codes(9, 9, true, 0), Route::Block.code());
        assert_eq!(route_codes(1, 1, true, 7), Route::Block.code());
        assert_eq!(route_codes(-1, -1, true, -1), Route::Block.code());
        assert_eq!(
            route_codes(i32::MAX, i32::MIN, true, 0),
            Route::Block.code()
        );
    }
}
