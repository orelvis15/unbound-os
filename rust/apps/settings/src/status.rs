//! Estado del túnel tal como lo entrega el adaptador Java
//! (`apps/ui-settings/.../StatusPayload.java`) y sus textos para la persona
//! usuaria, portados de `apps/common/.../TunnelStatus.java` y comprobados
//! contra ella (`tests/golden/status-text.tsv`).
//!
//! Formato (little endian), versión 1:
//!
//! ```text
//! evento = 1 tipo:u8 época:u32 [estado]
//! tipo   = 1 (instantánea) | 2 (vinculación perdida; sin estado)
//! estado = modo:i32 estado:i32 causa:cadena último_fallo:cadena generación:i64
//!          recibido:i64 enviado:i64 descartados:i64 desde_ms:i64 banderas:u8
//!          recibido_texto:cadena enviado_texto:cadena
//! banderas = bloqueo_sin_vpn(1) | aislamiento_por_app(2) | motor(4)
//! cadena = n:u32 utf8[n]
//! ```

pub const STATE_BLOCKED: i32 = 0;
pub const STATE_CONNECTING: i32 = 1;
pub const STATE_VERIFYING: i32 = 2;
pub const STATE_READY_TOR: i32 = 3;
pub const STATE_READY_VPN: i32 = 4;
pub const STATE_LOCAL_ONLY: i32 = 5;

pub const MODE_BLOCK: i32 = 0;
pub const MODE_TOR: i32 = 1;
pub const MODE_VPN: i32 = 2;
pub const MODE_LOCAL: i32 = 3;

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct TunnelStatus {
    pub requested_mode: i32,
    pub state: i32,
    pub cause: String,
    pub last_failure: String,
    pub generation: i64,
    pub bytes_in: i64,
    pub bytes_out: i64,
    pub dropped_packets: i64,
    pub since_millis: i64,
    pub lockdown: bool,
    pub per_app_isolation: bool,
    pub engine_available: bool,
    /// `Formatter.formatShortFileSize` de Android para `bytes_in` (locale del sistema).
    pub bytes_in_text: String,
    pub bytes_out_text: String,
}

impl TunnelStatus {
    pub fn is_ready(&self) -> bool {
        self.state == STATE_READY_TOR || self.state == STATE_READY_VPN
    }
}

/// Evento de la fuente `unbound.tunnel.status`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// Instantánea de la vinculación `epoch`.
    Status { epoch: u32, status: TunnelStatus },
    /// La vinculación `epoch` murió o no se pudo establecer.
    Lost { epoch: u32 },
}

#[derive(Debug, PartialEq, Eq)]
pub struct DecodeError(pub &'static str);

struct R<'a> {
    b: &'a [u8],
    i: usize,
}

impl<'a> R<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], DecodeError> {
        let end = self.i.checked_add(n).ok_or(DecodeError("len"))?;
        let s = self.b.get(self.i..end).ok_or(DecodeError("eof"))?;
        self.i = end;
        Ok(s)
    }
    fn u8(&mut self) -> Result<u8, DecodeError> {
        Ok(self.take(1)?[0])
    }
    fn u32(&mut self) -> Result<u32, DecodeError> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().expect("4")))
    }
    fn i32(&mut self) -> Result<i32, DecodeError> {
        Ok(i32::from_le_bytes(self.take(4)?.try_into().expect("4")))
    }
    fn i64(&mut self) -> Result<i64, DecodeError> {
        Ok(i64::from_le_bytes(self.take(8)?.try_into().expect("8")))
    }
    fn string(&mut self) -> Result<String, DecodeError> {
        let n = self.u32()? as usize;
        String::from_utf8(self.take(n)?.to_vec()).map_err(|_| DecodeError("utf8"))
    }
}

pub fn decode(bytes: &[u8]) -> Result<Event, DecodeError> {
    let mut r = R { b: bytes, i: 0 };
    if r.u8()? != 1 {
        return Err(DecodeError("version"));
    }
    let kind = r.u8()?;
    let epoch = r.u32()?;
    let ev = match kind {
        1 => {
            let requested_mode = r.i32()?;
            let state = r.i32()?;
            let cause = r.string()?;
            let last_failure = r.string()?;
            let generation = r.i64()?;
            let bytes_in = r.i64()?;
            let bytes_out = r.i64()?;
            let dropped_packets = r.i64()?;
            let since_millis = r.i64()?;
            let flags = r.u8()?;
            let bytes_in_text = r.string()?;
            let bytes_out_text = r.string()?;
            Event::Status {
                epoch,
                status: TunnelStatus {
                    requested_mode,
                    state,
                    cause,
                    last_failure,
                    generation,
                    bytes_in,
                    bytes_out,
                    dropped_packets,
                    since_millis,
                    lockdown: flags & 1 != 0,
                    per_app_isolation: flags & 2 != 0,
                    engine_available: flags & 4 != 0,
                    bytes_in_text,
                    bytes_out_text,
                },
            }
        }
        2 => Event::Lost { epoch },
        _ => return Err(DecodeError("kind")),
    };
    if r.i != bytes.len() {
        return Err(DecodeError("trailing"));
    }
    Ok(ev)
}

/// `TunnelStatus.label(state)`.
pub fn label(state: i32) -> &'static str {
    match state {
        STATE_CONNECTING | STATE_VERIFYING => "Conectando",
        STATE_READY_TOR => "Protegido por Tor",
        STATE_READY_VPN => "Protegido por VPN",
        STATE_LOCAL_ONLY => "Solo malla",
        _ => "Bloqueado",
    }
}

/// `TunnelStatus.causeText(cause)`.
fn cause_text(c: &str) -> Option<&'static str> {
    if c.starts_with("invalid-config:") {
        return Some("Configuración no válida. Importa otra configuración firmada.");
    }
    if c.starts_with("bootstrap ") {
        return Some("Conectando con Tor…");
    }
    Some(match c {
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
            "No se pudo conectar con Tor; puede que la red lo bloquee. Se reintentará. Si sigue igual, prueba con otros puentes."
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
        "pt-unsupported" => {
            "Este tipo de puente aún no está soportado. Usa puentes webtunnel, obfs4 o snowflake."
        }
        "pt-unavailable" => "Esta versión solo admite puentes directos.",
        "pt-start" | "pt-config" | "pt-random" => {
            "No arrancó el transporte de los puentes. Se reintentará."
        }
        "verify-config" | "tor-init" | "tor-config" | "tor-storage" | "tor-runtime"
        | "protect-failed" | "socket-error" | "tun-error" => "Error interno. Se reintentará.",
        _ => return None,
    })
}

/// `TunnelStatus.describeCause(cause)`.
pub fn describe_cause(cause: &str) -> String {
    if cause.is_empty() {
        return String::new();
    }
    match cause_text(cause) {
        Some(t) => format!("{t} ({cause})"),
        None => cause.to_string(),
    }
}

/// `TunnelStatus.describeWithLastFailure(state, cause, lastFailure)`.
pub fn describe_with_last_failure(state: i32, cause: &str, last_failure: &str) -> String {
    let now = describe_cause(cause);
    let ready = state == STATE_READY_TOR || state == STATE_READY_VPN;
    if ready || last_failure.is_empty() || last_failure == cause {
        return now;
    }
    format!("{now}\nÚltimo fallo: {}", describe_cause(last_failure))
}

/// Nombre del modo elegido (`R.string.mode_*` de la app Java).
pub fn mode_name(mode: i32) -> &'static str {
    match mode {
        MODE_TOR => "Tor (recomendado)",
        MODE_VPN => "VPN rápida (WireGuard)",
        MODE_LOCAL => "Solo malla",
        _ => "Bloquear todo",
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Codificador de prueba (el de producción está en Java; misma forma).
    pub(crate) fn encode(ev: &Event) -> Vec<u8> {
        let mut w = vec![1u8];
        let s = |w: &mut Vec<u8>, s: &str| {
            w.extend_from_slice(&(s.len() as u32).to_le_bytes());
            w.extend_from_slice(s.as_bytes());
        };
        match ev {
            Event::Status { epoch, status: st } => {
                w.push(1);
                w.extend_from_slice(&epoch.to_le_bytes());
                w.extend_from_slice(&st.requested_mode.to_le_bytes());
                w.extend_from_slice(&st.state.to_le_bytes());
                s(&mut w, &st.cause);
                s(&mut w, &st.last_failure);
                for v in [
                    st.generation,
                    st.bytes_in,
                    st.bytes_out,
                    st.dropped_packets,
                    st.since_millis,
                ] {
                    w.extend_from_slice(&v.to_le_bytes());
                }
                w.push(
                    u8::from(st.lockdown)
                        | u8::from(st.per_app_isolation) << 1
                        | u8::from(st.engine_available) << 2,
                );
                s(&mut w, &st.bytes_in_text);
                s(&mut w, &st.bytes_out_text);
            }
            Event::Lost { epoch } => {
                w.push(2);
                w.extend_from_slice(&epoch.to_le_bytes());
            }
        }
        w
    }

    fn unesc(s: &str) -> String {
        let mut out = String::new();
        let mut it = s.chars();
        while let Some(c) = it.next() {
            if c == '\\' {
                match it.next() {
                    Some('n') => out.push('\n'),
                    Some('t') => out.push('\t'),
                    Some('\\') => out.push('\\'),
                    Some(o) => {
                        out.push('\\');
                        out.push(o);
                    }
                    None => out.push('\\'),
                }
            } else {
                out.push(c);
            }
        }
        out
    }

    #[test]
    fn texts_match_the_java_implementation() {
        let golden = include_str!("../tests/golden/status-text.tsv");
        let mut n = 0;
        for line in golden.lines() {
            let f: Vec<&str> = line.split('\t').collect();
            assert_eq!(f.len(), 5, "línea mal formada: {line}");
            let state: i32 = f[1].parse().unwrap();
            let (cause, last, want) = (unesc(f[2]), unesc(f[3]), unesc(f[4]));
            let got = match f[0] {
                "label" => label(state).to_string(),
                "cause" => describe_cause(&cause),
                "full" => describe_with_last_failure(state, &cause, &last),
                k => panic!("tipo {k}"),
            };
            assert_eq!(got, want, "{line}");
            n += 1;
        }
        assert!(n > 200, "{n} casos");
    }

    fn unhex(s: &str) -> Vec<u8> {
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
            .collect()
    }

    /// Bytes que genera el adaptador Java (`StatusPayloadTest`).
    #[test]
    fn decodes_the_java_encoder_output() {
        let lines: Vec<&str> = include_str!("../tests/golden/status-payload-v1.hex")
            .lines()
            .collect();
        assert_eq!(lines.len(), 3);
        assert_eq!(
            decode(&unhex(lines[0])),
            Ok(Event::Status {
                epoch: 7,
                status: TunnelStatus {
                    requested_mode: MODE_TOR,
                    state: STATE_READY_TOR,
                    cause: "verified".into(),
                    last_failure: "bootstrap-timeout".into(),
                    generation: 0x0102_0304_0506_0708,
                    bytes_in: 12_345_678_901,
                    bytes_out: 42,
                    dropped_packets: -1,
                    since_millis: 1_765_000_000_000,
                    lockdown: true,
                    per_app_isolation: false,
                    engine_available: true,
                    bytes_in_text: "12,35 GB".into(),
                    bytes_out_text: "42 B".into(),
                },
            })
        );
        assert_eq!(decode(&unhex(lines[1])), Ok(Event::Lost { epoch: 8 }));
        assert_eq!(
            decode(&unhex(lines[2])),
            Ok(Event::Status {
                epoch: 0,
                status: TunnelStatus {
                    bytes_in_text: "0 B".into(),
                    bytes_out_text: "ñ".into(),
                    ..TunnelStatus::default()
                },
            })
        );
        // Y el codificador de prueba coincide byte a byte con el de Java.
        assert_eq!(encode(&decode(&unhex(lines[0])).unwrap()), unhex(lines[0]));
    }

    #[test]
    fn payload_round_trip_and_rejections() {
        let ev = Event::Status {
            epoch: 3,
            status: TunnelStatus {
                requested_mode: MODE_TOR,
                state: STATE_READY_TOR,
                cause: "verified".into(),
                lockdown: true,
                engine_available: true,
                bytes_in_text: "1,2 MB".into(),
                ..TunnelStatus::default()
            },
        };
        let b = encode(&ev);
        assert_eq!(decode(&b), Ok(ev));
        assert_eq!(
            decode(&encode(&Event::Lost { epoch: 9 })),
            Ok(Event::Lost { epoch: 9 })
        );
        assert_eq!(decode(&[2, 1, 0, 0, 0, 0]), Err(DecodeError("version")));
        assert_eq!(decode(&b[..b.len() - 1]), Err(DecodeError("eof")));
        let mut extra = b.clone();
        extra.push(0);
        assert_eq!(decode(&extra), Err(DecodeError("trailing")));
    }
}
