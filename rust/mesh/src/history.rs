// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
//! Historial local de conversaciones: el `MessageLog` de `apps/mesh` (el
//! oráculo), con los mismos ficheros para que una actualización no pierda
//! nada.
//!
//! Un fichero JSON por contacto (`<id>.json`, solo identificadores
//! hexadecimales de hasta 128 caracteres) en el almacenamiento cifrado por
//! credenciales de la app, sin copia de seguridad. Cada fichero es un array de
//! `{"id","out","text","at","state"}` con los últimos [`MAX_PER_CONTACT`]
//! mensajes. Se escribe en un temporal y se renombra, así que un corte deja el
//! fichero anterior entero.
//!
//! Diferencias con Java, a propósito:
//! - Revocar un contacto ([`MessageLog::forget`]) olvida también a quién
//!   pertenecían sus mensajes. En Java, un cambio de estado tardío de uno de
//!   ellos volvía a crear `<id>.json` vacío: el identificador del contacto
//!   revocado quedaba en el disco. (Corregido también en Java.)
//! - Un cuerpo con UTF-8 mal formado se muestra con U+FFFD como en Java, pero
//!   el número de sustituciones puede no coincidir con el del decodificador
//!   de Android en algunas secuencias.
//! - Un fichero con un campo de otro tipo (solo si alguien lo edita a mano)
//!   se descarta entero; Java intentaba convertir el valor.

use serde_json::Value;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

/// Mensajes que se guardan por contacto; se descartan los más antiguos.
pub const MAX_PER_CONTACT: usize = 500;
/// Estado con el que se anota un mensaje recibido.
pub const STATE_RECEIVED: i32 = 0;
/// Estado con el que se anota un mensaje enviado antes de saber más.
pub const STATE_SENT: i32 = 1;
/// Longitud máxima del identificador de contacto que da nombre al fichero.
pub const MAX_CONTACT_ID: usize = 128;

/// Un mensaje del historial.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Identificador del mensaje (único).
    pub id: String,
    /// Enviado por este teléfono.
    pub outgoing: bool,
    /// Texto (el cuerpo en UTF-8).
    pub text: String,
    /// Milisegundos: envío del remitente si se recibió; registro si se envió.
    pub at: i64,
    /// Estado de entrega (`MeshNode.STATE_*`); 0 en los recibidos.
    pub state: i32,
}

/// Historial de todos los contactos, con caché en memoria.
pub struct MessageLog {
    dir: PathBuf,
    cache: HashMap<String, Vec<Entry>>,
    /// Mensaje enviado → contacto, para aplicar sus cambios de estado.
    owner: HashMap<String, String>,
}

impl MessageLog {
    /// Abre (y crea si no existe) el directorio y carga los historiales que
    /// haya para poder aplicar cambios de estado a mensajes ya enviados.
    pub fn open(dir: &Path) -> std::io::Result<MessageLog> {
        fs::create_dir_all(dir)?;
        let mut log = MessageLog {
            dir: dir.to_path_buf(),
            cache: HashMap::new(),
            owner: HashMap::new(),
        };
        let mut contacts = Vec::new();
        if let Ok(rd) = fs::read_dir(dir) {
            for e in rd.flatten() {
                if let Some(name) = e.file_name().to_str()
                    && let Some(contact) = name.strip_suffix(".json")
                {
                    contacts.push(contact.to_string());
                }
            }
        }
        for contact in contacts {
            let ids: Vec<String> = log
                .load(&contact)
                .iter()
                .filter(|e| e.outgoing)
                .map(|e| e.id.clone())
                .collect();
            for id in ids {
                log.owner.insert(id, contact.clone());
            }
        }
        Ok(log)
    }

    /// Mensajes de un contacto, del más antiguo al más reciente.
    pub fn entries(&mut self, contact: &str) -> Vec<Entry> {
        self.load(contact).clone()
    }

    /// Historial de un contacto en el formato del fichero
    /// (`IUnboundMesh.getConversationJson`).
    pub fn json(&mut self, contact: &str) -> String {
        to_json(self.load(contact))
    }

    /// Anota un mensaje recibido. `false` si ya estaba (se entrega una vez).
    pub fn incoming(&mut self, contact: &str, id: &str, body: &[u8], sent_at: i64) -> bool {
        self.add(
            contact,
            Entry {
                id: id.to_string(),
                outgoing: false,
                text: String::from_utf8_lossy(body).into_owned(),
                at: sent_at,
                state: STATE_RECEIVED,
            },
        )
    }

    /// Anota un mensaje enviado. `false` si ya estaba.
    pub fn outgoing(&mut self, contact: &str, id: &str, body: &[u8], at: i64) -> bool {
        self.owner.insert(id.to_string(), contact.to_string());
        self.add(
            contact,
            Entry {
                id: id.to_string(),
                outgoing: true,
                text: String::from_utf8_lossy(body).into_owned(),
                at,
                state: STATE_SENT,
            },
        )
    }

    /// Cambia el estado de un mensaje enviado. `false` si no es de ningún
    /// contacto conocido.
    pub fn state(&mut self, id: &str, state: i32) -> bool {
        let Some(contact) = self.owner.get(id).cloned() else {
            return false;
        };
        self.load(&contact);
        if let Some(list) = self.cache.get_mut(&contact) {
            for e in list.iter_mut().filter(|e| e.id == id) {
                e.state = state;
            }
        }
        self.save(&contact);
        true
    }

    /// Olvida el historial de un contacto revocado: memoria, fichero y a
    /// quién pertenecían sus mensajes.
    pub fn forget(&mut self, contact: &str) {
        self.cache.remove(contact);
        self.owner.retain(|_, c| c != contact);
        if let Some(f) = self.file(contact) {
            let _ = fs::remove_file(f);
        }
    }

    fn add(&mut self, contact: &str, e: Entry) -> bool {
        self.load(contact);
        let list = self.cache.entry(contact.to_string()).or_default();
        if list.iter().any(|x| x.id == e.id) {
            return false;
        }
        list.push(e);
        let excess = list.len().saturating_sub(MAX_PER_CONTACT);
        let dropped: Vec<Entry> = list.drain(..excess).collect();
        for old in dropped {
            self.owner.remove(&old.id);
        }
        self.save(contact);
        true
    }

    /// Fichero del contacto; `None` si el identificador no es hexadecimal
    /// (nunca una ruta con `/` ni `..`): entonces solo vive en memoria.
    fn file(&self, contact: &str) -> Option<PathBuf> {
        let valid = !contact.is_empty()
            && contact.len() <= MAX_CONTACT_ID
            && contact.bytes().all(|b| b.is_ascii_hexdigit());
        valid.then(|| self.dir.join(format!("{contact}.json")))
    }

    fn load(&mut self, contact: &str) -> &Vec<Entry> {
        if !self.cache.contains_key(contact) {
            let list = self
                .file(contact)
                .and_then(|f| fs::read(f).ok())
                .map(|raw| parse(&raw).unwrap_or_default())
                .unwrap_or_default();
            self.cache.insert(contact.to_string(), list);
        }
        &self.cache[contact]
    }

    fn save(&self, contact: &str) {
        let (Some(f), Some(list)) = (self.file(contact), self.cache.get(contact)) else {
            return;
        };
        // El historial es auxiliar: la cola de la malla es la fuente de
        // verdad, así que un fallo al escribir no se propaga.
        let tmp = self.dir.join(format!("{contact}.json.tmp"));
        if fs::write(&tmp, to_json(list)).is_ok() && fs::rename(&tmp, &f).is_err() {
            let _ = fs::remove_file(&tmp);
        }
    }
}

/// Lee un fichero del historial; `None` si no es el formato esperado.
fn parse(raw: &[u8]) -> Option<Vec<Entry>> {
    let Value::Array(items) = serde_json::from_slice::<Value>(raw).ok()? else {
        return None;
    };
    items
        .iter()
        .map(|o| {
            let o = o.as_object()?;
            Some(Entry {
                id: o.get("id")?.as_str()?.to_string(),
                outgoing: o.get("out")?.as_bool()?,
                text: o.get("text")?.as_str()?.to_string(),
                at: o.get("at")?.as_i64()?,
                // optInt: sin el campo, 0.
                state: match o.get("state") {
                    None => 0,
                    Some(v) => i32::try_from(v.as_i64()?).ok()?,
                },
            })
        })
        .collect()
}

/// El array JSON del fichero, con el orden de claves y el escape de
/// `org.json` de Android (`JSONStringer`).
pub fn to_json(list: &[Entry]) -> String {
    let mut out = String::with_capacity(64 * list.len() + 2);
    out.push('[');
    for (i, e) in list.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str("{\"id\":");
        quote(&mut out, &e.id);
        let _ = write!(out, ",\"out\":{},\"text\":", e.outgoing);
        quote(&mut out, &e.text);
        let _ = write!(out, ",\"at\":{},\"state\":{}}}", e.at, e.state);
    }
    out.push(']');
    out
}

fn quote(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' | '\\' | '/' => {
                out.push('\\');
                out.push(c);
            }
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) <= 0x1f => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Dir(PathBuf);

    impl Dir {
        fn new(tag: &str) -> Dir {
            let p = std::env::temp_dir().join(format!(
                "unbound-history-{tag}-{}-{:?}",
                std::process::id(),
                std::thread::current().id()
            ));
            let _ = fs::remove_dir_all(&p);
            Dir(p)
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    const A: &str = "0a1b2c";

    #[test]
    fn records_and_survives_reopening() {
        let d = Dir::new("reopen");
        let mut log = MessageLog::open(&d.0).unwrap();
        assert!(log.incoming(A, "m1", "hola".as_bytes(), 10));
        assert!(log.outgoing(A, "m2", "¿qué tal?".as_bytes(), 20));
        assert!(log.state("m2", 3));
        drop(log);
        let mut log = MessageLog::open(&d.0).unwrap();
        let e = log.entries(A);
        assert_eq!(e.len(), 2);
        assert_eq!(e[0].text, "hola");
        assert!(!e[0].outgoing);
        assert_eq!(e[1].state, 3);
        // Tras reabrir, los enviados siguen recibiendo cambios de estado.
        assert!(log.state("m2", 4));
        assert_eq!(log.entries(A)[1].state, 4);
        assert!(
            !log.state("m1", 9),
            "los recibidos no tienen estado de entrega"
        );
    }

    #[test]
    fn each_message_once_and_only_the_last_500() {
        let d = Dir::new("cap");
        let mut log = MessageLog::open(&d.0).unwrap();
        assert!(log.outgoing(A, "x", b"1", 1));
        assert!(!log.outgoing(A, "x", b"2", 2));
        assert!(!log.incoming(A, "x", b"3", 3));
        for i in 0..MAX_PER_CONTACT {
            log.incoming(A, &format!("i{i}"), b"t", i as i64);
        }
        let e = log.entries(A);
        assert_eq!(e.len(), MAX_PER_CONTACT);
        assert_eq!(e[0].id, "i0");
        // El enviado más antiguo se descartó: ya no recibe cambios de estado.
        assert!(!log.state("x", 4));
    }

    #[test]
    fn only_hex_ids_reach_the_disk() {
        let d = Dir::new("names");
        let mut log = MessageLog::open(&d.0).unwrap();
        for bad in ["", "../x", "0a/0b", "zz", "0a.json", &"a".repeat(129)] {
            log.incoming(bad, "m", b"t", 1);
            assert_eq!(log.entries(bad).len(), 1, "en memoria: {bad:?}");
        }
        log.incoming(&"A".repeat(128), "m", b"t", 1);
        let names: Vec<String> = fs::read_dir(&d.0)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        assert_eq!(names, [format!("{}.json", "A".repeat(128))]);
    }

    #[test]
    fn forgetting_a_contact_leaves_no_trace_even_with_late_states() {
        let d = Dir::new("forget");
        let mut log = MessageLog::open(&d.0).unwrap();
        log.outgoing(A, "m", b"t", 1);
        log.forget(A);
        assert!(!d.0.join(format!("{A}.json")).exists());
        assert!(!log.state("m", 4));
        assert!(!d.0.join(format!("{A}.json")).exists());
        assert!(log.entries(A).is_empty());
    }

    #[test]
    fn reads_what_android_writes() {
        let d = Dir::new("android");
        fs::create_dir_all(&d.0).unwrap();
        // Escrito por org.json de Android: «/» escapada, state ausente.
        fs::write(
            d.0.join(format!("{A}.json")),
            r#"[{"id":"a","out":true,"text":"1\/2 \"x\"\n\u0001ñ","at":5,"state":2},{"id":"b","out":false,"text":"","at":-1}]"#,
        )
        .unwrap();
        let mut log = MessageLog::open(&d.0).unwrap();
        let e = log.entries(A);
        assert_eq!(e[0].text, "1/2 \"x\"\n\u{1}ñ");
        assert_eq!(e[1].state, 0);
        assert!(log.state("a", 4), "el enviado se reconoce al abrir");
        assert_eq!(
            fs::read_to_string(d.0.join(format!("{A}.json"))).unwrap(),
            r#"[{"id":"a","out":true,"text":"1\/2 \"x\"\n\u0001ñ","at":5,"state":4},{"id":"b","out":false,"text":"","at":-1,"state":0}]"#
        );
    }

    #[test]
    fn unreadable_files_count_as_empty() {
        let d = Dir::new("bad");
        fs::create_dir_all(&d.0).unwrap();
        for (name, body) in [
            ("01", "no es json"),
            ("02", "{}"),
            ("03", r#"[{"id":1,"out":true,"text":"","at":1}]"#),
            (
                "04",
                r#"[{"id":"x","out":true,"text":"","at":1,"state":99999999999}]"#,
            ),
        ] {
            fs::write(d.0.join(format!("{name}.json")), body).unwrap();
        }
        let mut log = MessageLog::open(&d.0).unwrap();
        for name in ["01", "02", "03", "04"] {
            assert!(log.entries(name).is_empty(), "{name}");
            assert_eq!(log.json(name), "[]");
        }
    }

    #[test]
    fn malformed_utf8_is_replaced() {
        let d = Dir::new("utf8");
        let mut log = MessageLog::open(&d.0).unwrap();
        log.incoming(A, "m", &[b'a', 0xff, b'b'], 1);
        assert_eq!(log.entries(A)[0].text, "a\u{fffd}b");
    }

    #[test]
    fn json_escapes_like_android() {
        let e = Entry {
            id: "i".into(),
            outgoing: false,
            text: "\t\u{8}\u{c}\r\u{1f}\u{7f}\u{2028}😀".into(),
            at: i64::MIN,
            state: -1,
        };
        assert_eq!(
            to_json(&[e]),
            "[{\"id\":\"i\",\"out\":false,\"text\":\"\\t\\b\\f\\r\\u001f\u{7f}\u{2028}😀\",\"at\":-9223372036854775808,\"state\":-1}]"
        );
        assert_eq!(to_json(&[]), "[]");
    }
}
