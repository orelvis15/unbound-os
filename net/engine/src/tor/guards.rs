//! Estado de guardias de Arti cuando cambian los puentes configurados.
//!
//! Arti guarda en `state/guards.json` una muestra de guardias por universo:
//! `default` (red pública) y `bridges` (puentes configurados). La muestra de
//! puentes no se adapta a un conjunto nuevo: los guardias guardados que ya no
//! están en la configuración quedan como «unlisted», ocupan la muestra y
//! durante días Arti no prueba los puentes nuevos. Con la caché del
//! directorio el arranque llega al 100 % pero ningún circuito sale (medido con
//! Arti 0.49: cambiar los puentes por otros con las mismas huellas deja Tor
//! sin servicio). Es justo el caso de una red censurada: los puentes se
//! bloquean y la persona importa otros.
//!
//! Por eso se guarda junto al estado una huella del conjunto de líneas que
//! Arti recibe y, si cambia, se borra solo la muestra `bridges`. La muestra
//! `default` se conserva siempre: rotar los guardias de quien no usa puentes
//! sin necesidad le expone a más nodos de entrada.

use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

/// Fichero con la huella del último conjunto de puentes, en `state_dir`.
pub(crate) const MARKER: &str = "unbound-bridge-set";
/// Huella del conjunto vacío.
const NONE: &str = "none";

/// FNV-1a de 64 bits: detecta cambios, no es un secreto.
pub(crate) fn fnv64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// Huella de un conjunto de líneas, independiente del orden.
fn set_key<'a>(lines: impl IntoIterator<Item = &'a str>) -> String {
    let mut v: Vec<&str> = lines.into_iter().collect();
    if v.is_empty() {
        return NONE.to_string();
    }
    v.sort_unstable();
    v.dedup();
    format!("{:016x}", fnv64(v.join("\n").as_bytes()))
}

/// Antes de crear el cliente: si el conjunto de puentes cambió desde el
/// arranque anterior, descarta la muestra de puentes de Arti. Sin huella
/// previa (primera vez o versión anterior) se descarta si hay puentes, porque
/// no se sabe con qué conjunto se formó; sin puentes no se toca nada.
///
/// Devuelve si se descartó la muestra.
pub(crate) fn sync_bridge_state<'a>(
    state_dir: &Path,
    lines: impl IntoIterator<Item = &'a str>,
) -> Result<bool, &'static str> {
    let key = set_key(lines);
    let marker = state_dir.join(MARKER);
    let previous = std::fs::read_to_string(&marker)
        .ok()
        .map(|s| s.trim().to_string());
    if previous.as_deref() == Some(key.as_str()) {
        return Ok(false);
    }
    let forget = !(previous.is_none() && key == NONE);
    if forget {
        forget_bridge_guards(state_dir)?;
    }
    write_private(state_dir, MARKER, key.as_bytes())?;
    Ok(forget)
}

/// Quita la muestra `bridges` de `state/guards.json` y deja el resto. Si el
/// fichero no se puede interpretar se borra entero: Arti lo vuelve a crear, y
/// mejor perder la persistencia de guardias que quedarse sin servicio.
fn forget_bridge_guards(state_dir: &Path) -> Result<(), &'static str> {
    let dir = state_dir.join("state");
    let path = dir.join("guards.json");
    let raw = match std::fs::read(&path) {
        Ok(raw) => raw,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(_) => return Err("tor-storage"),
    };
    match serde_json::from_slice::<serde_json::Value>(&raw) {
        Ok(serde_json::Value::Object(mut map)) => {
            if map.remove("bridges").is_some() {
                let out = serde_json::to_vec(&serde_json::Value::Object(map))
                    .map_err(|_| "tor-storage")?;
                write_private(&dir, "guards.json", &out)?;
            }
            Ok(())
        }
        _ => std::fs::remove_file(&path).map_err(|_| "tor-storage"),
    }
}

/// Escritura atómica (temporal, fsync, rename) con permisos 0600.
pub(crate) fn write_private(dir: &Path, name: &str, data: &[u8]) -> Result<(), &'static str> {
    std::fs::create_dir_all(dir).map_err(|_| "tor-storage")?;
    let tmp = dir.join(format!("{name}.tmp"));
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&tmp)
        .map_err(|_| "tor-storage")?;
    f.write_all(data).map_err(|_| "tor-storage")?;
    f.sync_all().map_err(|_| "tor-storage")?;
    std::fs::rename(&tmp, dir.join(name)).map_err(|_| "tor-storage")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    fn tmp(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("unbound-guards-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("state")).unwrap();
        d
    }

    fn write_guards(d: &Path) {
        let g = json!({"default": {"guards": [1]}, "restricted": {}, "bridges": {"guards": [2]}, "x": 3});
        std::fs::write(d.join("state/guards.json"), g.to_string()).unwrap();
    }

    fn guards(d: &Path) -> Value {
        serde_json::from_slice(&std::fs::read(d.join("state/guards.json")).unwrap()).unwrap()
    }

    #[test]
    fn changing_bridges_drops_only_the_bridge_sample() {
        let d = tmp("change");
        write_guards(&d);
        assert!(sync_bridge_state(&d, ["obfs4 192.0.2.1:443 A", "obfs4 192.0.2.2:443 B"]).unwrap());
        let g = guards(&d);
        assert!(g.get("bridges").is_none());
        assert_eq!(
            g["default"],
            json!({"guards": [1]}),
            "los guardias normales se conservan"
        );
        assert_eq!(g["x"], 3, "campos desconocidos intactos");

        // Mismo conjunto en otro orden y con un repetido: no se toca.
        write_guards(&d);
        assert!(!sync_bridge_state(
            &d,
            [
                "obfs4 192.0.2.2:443 B",
                "obfs4 192.0.2.1:443 A",
                "obfs4 192.0.2.2:443 B"
            ]
        )
        .unwrap());
        assert!(guards(&d).get("bridges").is_some());

        // Otro conjunto (misma huella, otra dirección): se descarta.
        assert!(sync_bridge_state(&d, ["obfs4 192.0.2.9:443 A", "obfs4 192.0.2.2:443 B"]).unwrap());
        assert!(guards(&d).get("bridges").is_none());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn without_bridges_and_without_history_nothing_is_touched() {
        let d = tmp("none");
        write_guards(&d);
        assert!(!sync_bridge_state(&d, std::iter::empty()).unwrap());
        assert!(guards(&d).get("bridges").is_some());
        // Quitar los puentes después de usarlos también descarta la muestra.
        assert!(sync_bridge_state(&d, ["192.0.2.3:443 C"]).unwrap());
        write_guards(&d);
        assert!(sync_bridge_state(&d, std::iter::empty()).unwrap());
        assert!(guards(&d).get("bridges").is_none());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn first_run_with_bridges_and_corrupt_state() {
        let d = tmp("corrupt");
        std::fs::write(d.join("state/guards.json"), b"{no es json").unwrap();
        assert!(sync_bridge_state(&d, ["192.0.2.3:443 C"]).unwrap());
        assert!(!d.join("state/guards.json").exists());
        // Sin fichero de guardias no hay nada que borrar.
        assert!(sync_bridge_state(&d, ["192.0.2.4:443 D"]).unwrap());
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(d.join(MARKER))
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);
        let _ = std::fs::remove_dir_all(&d);
    }
}
