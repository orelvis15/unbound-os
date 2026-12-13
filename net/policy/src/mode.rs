//! Modos, estados, protocolos y rutas con los códigos de `NativeEngine.java`.
//!
//! Los códigos enteros forman parte del contrato JNI: no cambiarlos sin
//! cambiar también `NativeEngine.java`.

/// Modo de transporte solicitado por el usuario o activo en el motor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Mode {
    /// Todo bloqueado. Modo por defecto y respaldo ante cualquier error.
    Block,
    /// Tráfico TCP y DNS por Tor (Arti).
    Tor,
    /// Tráfico IP por WireGuard.
    Vpn,
}

impl Mode {
    /// `NativeEngine.MODE_BLOCK`.
    pub const CODE_BLOCK: i32 = 0;
    /// `NativeEngine.MODE_TOR`.
    pub const CODE_TOR: i32 = 1;
    /// `NativeEngine.MODE_VPN`.
    pub const CODE_VPN: i32 = 2;

    /// Código entero del contrato JNI.
    pub const fn code(self) -> i32 {
        match self {
            Mode::Block => Self::CODE_BLOCK,
            Mode::Tor => Self::CODE_TOR,
            Mode::Vpn => Self::CODE_VPN,
        }
    }

    /// Convierte un código JNI. Un código desconocido no es un modo válido.
    pub const fn from_code(code: i32) -> Option<Mode> {
        match code {
            Self::CODE_BLOCK => Some(Mode::Block),
            Self::CODE_TOR => Some(Mode::Tor),
            Self::CODE_VPN => Some(Mode::Vpn),
            _ => None,
        }
    }

    /// Nombre usado en `configJson` y en las estadísticas.
    pub const fn name(self) -> &'static str {
        match self {
            Mode::Block => "BLOCK",
            Mode::Tor => "TOR",
            Mode::Vpn => "VPN",
        }
    }

    /// Analiza el nombre exacto (mayúsculas) usado en `configJson`.
    pub fn from_name(name: &str) -> Option<Mode> {
        match name {
            "BLOCK" => Some(Mode::Block),
            "TOR" => Some(Mode::Tor),
            "VPN" => Some(Mode::Vpn),
            _ => None,
        }
    }
}

/// Estado verificado del motor (§5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum State {
    /// Sin tráfico de aplicaciones.
    Blocked,
    /// Solo sockets del motor hacia destinos autorizados.
    Connecting,
    /// Solo sondas internas por el túnel.
    Verifying,
    /// TCP compatible y resolución interna por Tor.
    ReadyTor,
    /// IPv4/IPv6 autorizados por WireGuard.
    ReadyVpn,
    /// Sin Internet; malla local únicamente.
    LocalOnly,
}

impl State {
    /// `NativeEngine.STATE_BLOCKED`.
    pub const CODE_BLOCKED: i32 = 0;
    /// `NativeEngine.STATE_CONNECTING`.
    pub const CODE_CONNECTING: i32 = 1;
    /// `NativeEngine.STATE_VERIFYING`.
    pub const CODE_VERIFYING: i32 = 2;
    /// `NativeEngine.STATE_READY_TOR`.
    pub const CODE_READY_TOR: i32 = 3;
    /// `NativeEngine.STATE_READY_VPN`.
    pub const CODE_READY_VPN: i32 = 4;
    /// `NativeEngine.STATE_LOCAL_ONLY`.
    pub const CODE_LOCAL_ONLY: i32 = 5;

    /// Código entero del contrato JNI.
    pub const fn code(self) -> i32 {
        match self {
            State::Blocked => Self::CODE_BLOCKED,
            State::Connecting => Self::CODE_CONNECTING,
            State::Verifying => Self::CODE_VERIFYING,
            State::ReadyTor => Self::CODE_READY_TOR,
            State::ReadyVpn => Self::CODE_READY_VPN,
            State::LocalOnly => Self::CODE_LOCAL_ONLY,
        }
    }

    /// Convierte un código JNI.
    pub const fn from_code(code: i32) -> Option<State> {
        match code {
            Self::CODE_BLOCKED => Some(State::Blocked),
            Self::CODE_CONNECTING => Some(State::Connecting),
            Self::CODE_VERIFYING => Some(State::Verifying),
            Self::CODE_READY_TOR => Some(State::ReadyTor),
            Self::CODE_READY_VPN => Some(State::ReadyVpn),
            Self::CODE_LOCAL_ONLY => Some(State::LocalOnly),
            _ => None,
        }
    }

    /// Nombre usado en las estadísticas.
    pub const fn name(self) -> &'static str {
        match self {
            State::Blocked => "BLOCKED",
            State::Connecting => "CONNECTING",
            State::Verifying => "VERIFYING",
            State::ReadyTor => "READY_TOR",
            State::ReadyVpn => "READY_VPN",
            State::LocalOnly => "LOCAL_ONLY",
        }
    }

    /// Modo activo (verificado) que corresponde a este estado.
    ///
    /// Solo los estados READY tienen un modo activo distinto de BLOCK.
    pub const fn active_mode(self) -> Mode {
        match self {
            State::ReadyTor => Mode::Tor,
            State::ReadyVpn => Mode::Vpn,
            _ => Mode::Block,
        }
    }

    /// `true` solo en READY_TOR y READY_VPN.
    pub const fn is_ready(self) -> bool {
        matches!(self, State::ReadyTor | State::ReadyVpn)
    }
}

/// Protocolo de un flujo de aplicación, tal como lo ve la política.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Proto {
    /// TCP.
    Tcp,
    /// UDP genérico (incluye QUIC y STUN).
    Udp,
    /// Consulta DNS al resolvedor virtual del túnel.
    Dns,
}

impl Proto {
    /// `NativeEngine.PROTO_TCP`.
    pub const CODE_TCP: i32 = 0;
    /// `NativeEngine.PROTO_UDP`.
    pub const CODE_UDP: i32 = 1;
    /// `NativeEngine.PROTO_DNS`.
    pub const CODE_DNS: i32 = 2;

    /// Código entero del contrato JNI.
    pub const fn code(self) -> i32 {
        match self {
            Proto::Tcp => Self::CODE_TCP,
            Proto::Udp => Self::CODE_UDP,
            Proto::Dns => Self::CODE_DNS,
        }
    }

    /// Convierte un código JNI.
    pub const fn from_code(code: i32) -> Option<Proto> {
        match code {
            Self::CODE_TCP => Some(Proto::Tcp),
            Self::CODE_UDP => Some(Proto::Udp),
            Self::CODE_DNS => Some(Proto::Dns),
            _ => None,
        }
    }
}

/// Decisión de encaminamiento.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Route {
    /// Descartar.
    Block,
    /// Enviar por Tor.
    Tor,
    /// Enviar por WireGuard.
    Vpn,
}

impl Route {
    /// `NativeEngine.ROUTE_BLOCK`.
    pub const CODE_BLOCK: i32 = 0;
    /// `NativeEngine.ROUTE_TOR`.
    pub const CODE_TOR: i32 = 1;
    /// `NativeEngine.ROUTE_VPN`.
    pub const CODE_VPN: i32 = 2;

    /// Código entero del contrato JNI.
    pub const fn code(self) -> i32 {
        match self {
            Route::Block => Self::CODE_BLOCK,
            Route::Tor => Self::CODE_TOR,
            Route::Vpn => Self::CODE_VPN,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_match_native_engine_java() {
        // Valores copiados de NativeEngine.java.
        assert_eq!(Mode::Block.code(), 0);
        assert_eq!(Mode::Tor.code(), 1);
        assert_eq!(Mode::Vpn.code(), 2);
        assert_eq!(State::Blocked.code(), 0);
        assert_eq!(State::Connecting.code(), 1);
        assert_eq!(State::Verifying.code(), 2);
        assert_eq!(State::ReadyTor.code(), 3);
        assert_eq!(State::ReadyVpn.code(), 4);
        assert_eq!(State::LocalOnly.code(), 5);
        assert_eq!(Proto::Tcp.code(), 0);
        assert_eq!(Proto::Udp.code(), 1);
        assert_eq!(Proto::Dns.code(), 2);
        assert_eq!(Route::Block.code(), 0);
        assert_eq!(Route::Tor.code(), 1);
        assert_eq!(Route::Vpn.code(), 2);
    }

    #[test]
    fn codes_round_trip_and_reject_unknown() {
        for m in [Mode::Block, Mode::Tor, Mode::Vpn] {
            assert_eq!(Mode::from_code(m.code()), Some(m));
            assert_eq!(Mode::from_name(m.name()), Some(m));
        }
        for s in [
            State::Blocked,
            State::Connecting,
            State::Verifying,
            State::ReadyTor,
            State::ReadyVpn,
            State::LocalOnly,
        ] {
            assert_eq!(State::from_code(s.code()), Some(s));
        }
        for p in [Proto::Tcp, Proto::Udp, Proto::Dns] {
            assert_eq!(Proto::from_code(p.code()), Some(p));
        }
        assert_eq!(Mode::from_code(3), None);
        assert_eq!(Mode::from_code(-1), None);
        assert_eq!(Mode::from_name("tor"), None);
        assert_eq!(Mode::from_name("DIRECT"), None);
        assert_eq!(State::from_code(6), None);
        assert_eq!(Proto::from_code(3), None);
    }

    #[test]
    fn only_ready_states_have_an_active_mode() {
        assert_eq!(State::ReadyTor.active_mode(), Mode::Tor);
        assert_eq!(State::ReadyVpn.active_mode(), Mode::Vpn);
        for s in [
            State::Blocked,
            State::Connecting,
            State::Verifying,
            State::LocalOnly,
        ] {
            assert_eq!(s.active_mode(), Mode::Block);
            assert!(!s.is_ready());
        }
    }
}
