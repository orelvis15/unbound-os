//! Lo que llega del servicio de malla (`IUnboundMesh` versión 2) por el
//! puente de `apps/mesh` (`MeshBridge.java`), y los textos de la app Java
//! (`apps/mesh/src/main/res/values/strings.xml`), comprobados uno a uno.

use serde_json::Value;

pub const APP_NAME: &str = "Mensajes locales";
pub const WARNING: &str = "Los mensajes locales viajan por Bluetooth entre teléfonos cercanos. Están cifrados de extremo a extremo, pero quien esté cerca puede notar que hay un teléfono usando la malla. Si otra persona reenvía tu mensaje, ve que existe un mensaje y su tamaño, no su contenido. «Aceptado por un vecino» no significa entregado.";
pub const MY_CARD: &str = "Mi tarjeta de contacto";
pub const SHOW_QR: &str = "Mostrar QR";
pub const COPY_CARD: &str = "Copiar tarjeta";
pub const ADD_CONTACT: &str = "Añadir contacto";
pub const ADD_FROM_IMAGE: &str = "Leer QR de una imagen";
pub const ADD_FROM_TEXT: &str = "Pegar tarjeta";
pub const CONTACTS: &str = "Contactos verificados";
pub const NO_CONTACTS: &str =
    "Aún no hay contactos. Escanea en persona la tarjeta de la otra persona y compara la huella.";
pub const PRESENT: &str = "cerca";
pub const ABSENT: &str = "no visible";
pub const IDENTITY_CHANGED: &str = "IDENTIDAD CAMBIADA: verificar de nuevo";
pub const RELAY_TITLE: &str = "Ayudar a reenviar mensajes de otros";
pub const DISCOVERY: &str = "Hacerme visible 10 minutos";
pub const PURGE_QUEUE: &str = "Borrar cola";
pub const PURGE_CONFIRM: &str =
    "¿Borrar todos los mensajes pendientes, propios y de otros? No se puede deshacer.";
pub const REVOKE: &str = "Revocar contacto";
pub const CONFIRM_IDENTITY: &str = "Aceptar claves nuevas";
pub const YES: &str = "Sí";
pub const CANCEL: &str = "Cancelar";
pub const OK: &str = "Aceptar";
pub const ADDED: &str = "Contacto añadido";
pub const ADD_KNOWN: &str = "Ya era un contacto";
pub const ADD_INVALID: &str = "La tarjeta no es válida";
pub const ADD_KEY_CHANGED: &str =
    "Ese contacto tiene ahora otras claves: compara la huella antes de aceptar";
pub const ADD_SELF: &str = "Es tu propia tarjeta";
pub const ADD_SAME_NAME: &str = "Ya hay un contacto con ese nombre. ¿Es otra persona?";
pub const ADD_AS_NEW: &str = "Es otra persona";
pub const PASTE_HINT: &str = "neomambi://contact?…";
pub const NO_QR: &str = "No se encontró un QR en la imagen";
pub const PERMISSIONS_NEEDED: &str =
    "Sin permiso de dispositivos cercanos la malla no puede usar Bluetooth.";
pub const SERVICE_UNAVAILABLE: &str = "Servicio de malla no disponible.";
pub const MESSAGE_HINT: &str = "Mensaje";
pub const SEND: &str = "Enviar";
pub const TTL_LABEL: &str = "Caduca en";
pub const TTL_NAMES: [&str; 3] = ["1 hora", "6 horas", "24 horas"];
pub const TOO_LONG: &str = "El mensaje es demasiado largo";
/// Prefijo de una tarjeta (`ContactUrl`); solo eso se pega del portapapeles.
pub const CARD_PREFIX: &str = "neomambi://contact";

/// `R.string.fingerprint`.
pub fn fingerprint_line(grouped: &str) -> String {
    format!("Huella: {grouped}")
}

/// `R.string.contact_line`.
pub fn contact_line(nick: &str, state: &str) -> String {
    format!("{nick} · {state}")
}

/// `R.string.relay_text` con la cuota ya formateada.
pub fn relay_text(quota: &str) -> String {
    format!(
        "Guarda hasta {quota} de mensajes cifrados de otras personas durante 24 h y los entrega cuando se encuentra con su destino. No puedes leerlos. Se desactiva con batería baja."
    )
}

/// `R.string.discovery_active`.
pub fn discovery_active(time: &str) -> String {
    format!("Visible hasta {time}")
}

/// `R.string.queue`.
pub fn queue_line(own: i64, relay: i64, size: &str) -> String {
    format!("Cola: {own} propios, {relay} de otros, {size}")
}

/// `R.string.revoke_confirm`.
pub fn revoke_confirm(nick: &str) -> String {
    format!(
        "¿Revocar a {nick}? Se cancelan sus sesiones y los mensajes pendientes para esa persona."
    )
}

/// `R.string.confirm_identity_text`.
pub fn confirm_identity_text(nick: &str, grouped: &str) -> String {
    format!(
        "{nick} presenta claves nuevas.\n\nHuella nueva:\n{grouped}\n\nAcéptalas solo si la habéis comparado en persona."
    )
}

/// `R.string.send_error`.
pub fn send_error(reason: &str) -> String {
    format!("No se pudo enviar: {reason}")
}

/// `MeshActivity.group`: la huella en grupos de 4 para compararla en voz
/// alta, con un salto de línea cada 32 cifras.
pub fn group(hex: &str) -> String {
    let mut b = String::with_capacity(hex.len() + hex.len() / 4);
    let chars: Vec<char> = hex.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if i > 0 {
            b.push(if i % 32 == 0 { '\n' } else { ' ' });
        }
        b.extend(&chars[i..(i + 4).min(chars.len())]);
        i += 4;
    }
    b
}

/// `IUnboundMesh.STATE_*`.
pub const STATE_QUEUED: i32 = 1;
pub const STATE_RELAY_ACCEPTED: i32 = 2;
pub const STATE_DELIVERED: i32 = 3;
pub const STATE_EXPIRED: i32 = 4;
pub const STATE_REJECTED: i32 = 5;

/// `ConversationActivity.stateLabel`.
pub fn state_label(state: i32) -> &'static str {
    match state {
        STATE_QUEUED => "En cola",
        STATE_RELAY_ACCEPTED => "Aceptado por un vecino (no entregado)",
        STATE_DELIVERED => "Entregado",
        STATE_EXPIRED => "Caducado",
        STATE_REJECTED => "Cancelado",
        _ => "—",
    }
}

/// `IUnboundMesh.ADD_*`.
pub const ADD_OK: i32 = 0;
pub const ADD_ALREADY_KNOWN: i32 = 1;
pub const ADD_KEY_CHANGED_CODE: i32 = 3;
pub const ADD_SELF_CODE: i32 = 4;

/// `IUnboundMesh.MAX_BODY_BYTES`.
pub const MAX_BODY_BYTES: usize = 16275;
/// `ConversationActivity.TTL`: 1 h, 6 h y `MAX_TTL_MILLIS` (24 h).
pub const TTL_MILLIS: [i64; 3] = [3_600_000, 6 * 3_600_000, 86_400_000];
/// Opción elegida al abrir una conversación (24 horas).
pub const DEFAULT_TTL: usize = 2;
/// `MeshActivity.RELAY_QUOTA` y `RELAY_DURATION`.
pub const RELAY_QUOTA: i64 = 2 * 1024 * 1024;
pub const RELAY_DURATION: i64 = 24 * 3600 * 1000;
/// `MeshActivity.DISCOVERY_DURATION`.
pub const DISCOVERY_DURATION: i64 = 10 * 60 * 1000;

/// Un contacto de `listContactsJson`, leído con la misma tolerancia que la
/// app Java (`optString`, `optBoolean`: lo que falta queda vacío o falso).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Contact {
    pub id: String,
    pub nickname: String,
    /// `status` es `IDENTITY_CHANGED`.
    pub changed: bool,
    pub pending_fingerprint: String,
    pub present: bool,
}

/// `getQueueStatsJson`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Queue {
    pub own_items: i64,
    pub relay_items: i64,
    pub total_bytes: i64,
    pub relaying: bool,
}

/// `getStatusJson` (versión 2).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Status {
    pub permissions: bool,
    pub discovery_active: bool,
    pub discovery_until: i64,
}

/// Lo que muestra la pantalla principal, leído de una vez.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub identity_url: String,
    pub fingerprint: String,
    pub contacts: Vec<Contact>,
    pub queue: Queue,
    pub status: Status,
}

/// Un mensaje de `getConversationJson`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: String,
    pub outgoing: bool,
    pub text: String,
    pub at: i64,
    pub state: i32,
}

fn str_of(v: &Value, k: &str) -> String {
    v.get(k)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

fn bool_of(v: &Value, k: &str) -> bool {
    v.get(k).and_then(Value::as_bool).unwrap_or(false)
}

fn int_of(v: &Value, k: &str) -> i64 {
    v.get(k).and_then(Value::as_i64).unwrap_or(0)
}

/// `listContactsJson`. Un JSON ilegible es una lista vacía, como en la app
/// Java (que vacía la lista antes de leerlo); lo que no es un objeto se
/// salta.
pub fn parse_contacts(json: &str) -> Vec<Contact> {
    let Ok(Value::Array(a)) = serde_json::from_str::<Value>(json) else {
        return Vec::new();
    };
    a.iter()
        .filter(|c| c.is_object())
        .map(|c| Contact {
            id: str_of(c, "id"),
            nickname: str_of(c, "nickname"),
            changed: c.get("status").and_then(Value::as_str) == Some("IDENTITY_CHANGED"),
            pending_fingerprint: str_of(c, "pendingFingerprint"),
            present: bool_of(c, "present"),
        })
        .collect()
}

pub fn parse_queue(json: &str) -> Queue {
    let v: Value = serde_json::from_str(json).unwrap_or(Value::Null);
    Queue {
        own_items: int_of(&v, "ownItems"),
        relay_items: int_of(&v, "relayItems"),
        total_bytes: int_of(&v, "totalBytes"),
        relaying: bool_of(&v, "relaying"),
    }
}

pub fn parse_status(json: &str) -> Status {
    let v: Value = serde_json::from_str(json).unwrap_or(Value::Null);
    Status {
        permissions: bool_of(&v, "permissions"),
        discovery_active: bool_of(&v, "discoveryActive"),
        discovery_until: int_of(&v, "discoveryUntil"),
    }
}

/// `getConversationJson`: `None` si no es un array JSON.
pub fn parse_history(json: &str) -> Option<Vec<Entry>> {
    let Ok(Value::Array(a)) = serde_json::from_str::<Value>(json) else {
        return None;
    };
    Some(
        a.iter()
            .filter(|e| e.is_object())
            .map(|e| Entry {
                id: str_of(e, "id"),
                outgoing: bool_of(e, "out"),
                text: str_of(e, "text"),
                at: int_of(e, "at"),
                state: int_of(e, "state") as i32,
            })
            .collect(),
    )
}

/// Cadenas `n:u32 utf8[n]` seguidas.
fn strings(b: &[u8], count: usize) -> Option<Vec<&str>> {
    let mut out = Vec::with_capacity(count);
    let mut rest = b;
    for _ in 0..count {
        let (n, r) = rest.split_first_chunk::<4>()?;
        let n = u32::from_le_bytes(*n) as usize;
        out.push(std::str::from_utf8(r.get(..n)?).ok()?);
        rest = &r[n..];
    }
    rest.is_empty().then_some(out)
}

/// Instantánea de la fuente `unbound.mesh.state`: `1` y cinco cadenas
/// (tarjeta, huella, contactos, cola y estado).
pub fn decode_snapshot(b: &[u8]) -> Option<Snapshot> {
    let (&1, rest) = b.split_first()? else {
        return None;
    };
    let s = strings(rest, 5)?;
    Some(Snapshot {
        identity_url: s[0].to_string(),
        fingerprint: s[1].to_string(),
        contacts: parse_contacts(s[2]),
        queue: parse_queue(s[3]),
        status: parse_status(s[4]),
    })
}

/// Historial de la fuente `unbound.mesh.conversation`: `1 json`.
pub fn decode_history(b: &[u8]) -> Option<Vec<Entry>> {
    let (&1, rest) = b.split_first()? else {
        return None;
    };
    parse_history(std::str::from_utf8(rest).ok()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Mismos grupos que `MeshActivity.group` (ver `MeshBridgeTest`).
    #[test]
    fn fingerprint_groups_match_the_java_screen() {
        let hex = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        assert_eq!(
            group(hex),
            "0123 4567 89ab cdef 0123 4567 89ab cdef\n0123 4567 89ab cdef 0123 4567 89ab cdef"
        );
        assert_eq!(group("abcdef"), "abcd ef");
        assert_eq!(group(""), "");
    }

    #[test]
    fn contacts_are_read_leniently_like_opt_string() {
        let c = parse_contacts(
            r#"[{"id":"aa","nickname":"Ana","status":"VERIFIED","present":true},
                {"id":"bb","status":"IDENTITY_CHANGED","pendingFingerprint":"ff"},
                7]"#,
        );
        assert_eq!(c.len(), 2);
        assert_eq!(c[0].nickname, "Ana");
        assert!(c[0].present && !c[0].changed);
        assert_eq!(c[1].nickname, "");
        assert!(c[1].changed && !c[1].present);
        assert_eq!(c[1].pending_fingerprint, "ff");
        assert!(parse_contacts("no").is_empty());
    }

    #[test]
    fn snapshot_layout_matches_the_bridge() {
        let mut b = vec![1u8];
        for s in [
            "neomambi://contact?p=1",
            "ab",
            "[]",
            r#"{"ownItems":2,"relayItems":1,"totalBytes":300,"relaying":true}"#,
            r#"{"permissions":true,"discoveryActive":true,"discoveryUntil":99}"#,
        ] {
            b.extend_from_slice(&(s.len() as u32).to_le_bytes());
            b.extend_from_slice(s.as_bytes());
        }
        let s = decode_snapshot(&b).expect("instantánea");
        assert_eq!(s.fingerprint, "ab");
        assert_eq!(
            s.queue,
            Queue {
                own_items: 2,
                relay_items: 1,
                total_bytes: 300,
                relaying: true
            }
        );
        assert_eq!(s.status.discovery_until, 99);
        assert!(decode_snapshot(&b[..b.len() - 1]).is_none());
        b[0] = 2;
        assert!(decode_snapshot(&b).is_none());
    }

    #[test]
    fn history_is_the_log_file_format() {
        let h = decode_history(
            br#"[{"id":"a","out":true,"text":"hola","at":5,"state":3},{"id":"b","out":false,"text":"ey","at":6,"state":0}]"#
                .iter()
                .copied()
                .fold(vec![1u8], |mut v, c| {
                    v.push(c);
                    v
                })
                .as_slice(),
        )
        .expect("historial");
        assert_eq!(h.len(), 2);
        assert!(h[0].outgoing);
        assert_eq!(h[0].state, STATE_DELIVERED);
        assert_eq!(h[1].text, "ey");
        assert!(decode_history(b"\x01{}").is_none());
    }

    #[test]
    fn state_labels_match_strings_xml() {
        assert_eq!(
            state_label(STATE_RELAY_ACCEPTED),
            "Aceptado por un vecino (no entregado)"
        );
        assert_eq!(state_label(0), "—");
        assert_eq!(state_label(9), "—");
    }
}
