//! Favoritas: actividades fijadas arriba de la lista, en el orden en que se
//! añadieron (como los iconos de la fila inferior de Launcher3). Se guardan en
//! `files_dir/launcher.bin` con [`AtomicFile`], fuera del hilo de interfaz.
//!
//! ```text
//! archivo = 1 n:u32 (paquete:cadena clase:cadena serie:u64)*
//! ```
//!
//! Una favorita cuya app ya no está se conserva (puede volver: una tarjeta SD,
//! un perfil en pausa), pero no se muestra.

use std::path::Path;
use std::sync::Mutex;

use unbound_ui::storage::AtomicFile;

use crate::apps::AppId;

pub const FILE_NAME: &str = "launcher.bin";

/// Cerrojo de lecturas y escrituras del archivo (también entre ventanas).
static FILE_LOCK: Mutex<()> = Mutex::new(());

pub fn encode(favs: &[AppId]) -> Vec<u8> {
    let mut v = vec![1];
    v.extend_from_slice(&(favs.len() as u32).to_le_bytes());
    for f in favs {
        for s in [&f.package, &f.class] {
            v.extend_from_slice(&(s.len() as u32).to_le_bytes());
            v.extend_from_slice(s.as_bytes());
        }
        v.extend_from_slice(&f.serial.to_le_bytes());
    }
    v
}

pub fn decode(b: &[u8]) -> Option<Vec<AppId>> {
    let (&version, mut rest) = b.split_first()?;
    if version != 1 {
        return None;
    }
    let mut take = |n: usize| -> Option<&[u8]> {
        if rest.len() < n {
            return None;
        }
        let (a, r) = rest.split_at(n);
        rest = r;
        Some(a)
    };
    let n = u32::from_le_bytes(take(4)?.try_into().ok()?) as usize;
    let mut out = Vec::with_capacity(n.min(256));
    for _ in 0..n {
        let mut s = [String::new(), String::new()];
        for x in &mut s {
            let len = u32::from_le_bytes(take(4)?.try_into().ok()?) as usize;
            *x = String::from_utf8(take(len)?.to_vec()).ok()?;
        }
        let serial = u64::from_le_bytes(take(8)?.try_into().ok()?);
        let [package, class] = s;
        let id = AppId {
            package,
            class,
            serial,
        };
        if !out.contains(&id) {
            out.push(id);
        }
    }
    rest.is_empty().then_some(out)
}

/// Lee las favoritas; un archivo ausente o ilegible es una lista vacía.
pub fn read(path: &Path) -> Vec<AppId> {
    let _guard = FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    AtomicFile::new(path)
        .read()
        .ok()
        .flatten()
        .and_then(|b| decode(&b))
        .unwrap_or_default()
}

pub fn write(path: &Path, favs: &[AppId]) -> bool {
    let _guard = FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    AtomicFile::new(path).write(&encode(favs)).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(p: &str, s: u64) -> AppId {
        AppId {
            package: p.into(),
            class: ".Main".into(),
            serial: s,
        }
    }

    #[test]
    fn round_trip_and_rejects_bad_files() {
        let favs = vec![id("a", 0), id("b", 10)];
        assert_eq!(decode(&encode(&favs)), Some(favs.clone()));
        let b = encode(&favs);
        assert_eq!(decode(&b[..b.len() - 1]), None);
        let mut extra = b.clone();
        extra.push(0);
        assert_eq!(decode(&extra), None);
        assert_eq!(decode(&[2, 0, 0, 0, 0]), None);
        assert_eq!(decode(&[]), None);
    }

    #[test]
    fn read_and_write_through_the_atomic_file() {
        let dir = std::env::temp_dir().join(format!("unbound-launcher-{}", std::process::id()));
        let path = dir.join(FILE_NAME);
        assert!(read(&path).is_empty());
        assert!(write(&path, &[id("a", 0)]));
        assert_eq!(read(&path), vec![id("a", 0)]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
