//! Lista de actividades de inicio que envía el anfitrión
//! (`apps/ui-launcher/.../Apps.java`, fuente [`SOURCE`]).
//!
//! ```text
//! datos  = 1 n:u32 perfil* m:u32 app*
//! perfil = serie:u64 señales:u8         (bit 0 propio, 1 desbloqueado, 2 en pausa)
//! app    = etiqueta:cadena paquete:cadena clase:cadena serie:u64 etiqueta_perfil:cadena
//! cadena = n:u32 utf8[n]
//! ```

/// Fuente de la lista.
pub const SOURCE: &str = "unbound.launcher.apps";

/// Un perfil (usuario del grupo de perfiles: el propio, el de trabajo…).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Profile {
    /// `UserManager.getSerialNumberForUser`: estable entre reinicios.
    pub serial: u64,
    pub own: bool,
    pub unlocked: bool,
    /// Perfil de trabajo en pausa (`isQuietModeEnabled`).
    pub quiet: bool,
}

/// Una actividad de inicio.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppEntry {
    pub label: String,
    pub package: String,
    pub class: String,
    pub serial: u64,
    /// Etiqueta con el perfil (`getUserBadgedLabel`), si es distinta.
    pub badged: Option<String>,
    /// Del perfil propio del lanzador.
    pub own_user: bool,
    /// Se puede abrir: su perfil no está en pausa.
    pub enabled: bool,
    /// Entra en la búsqueda (`DefaultAppSearchAlgorithm.isSearchableApp`):
    /// las de otro perfil, solo con el perfil desbloqueado y sin pausa.
    pub searchable: bool,
}

impl AppEntry {
    /// Identidad de la actividad: componente y perfil.
    pub fn id(&self) -> AppId {
        AppId {
            package: self.package.clone(),
            class: self.class.clone(),
            serial: self.serial,
        }
    }

    pub fn same(&self, id: &AppId) -> bool {
        self.serial == id.serial && self.package == id.package && self.class == id.class
    }

    /// Clave de su icono para el anfitrión (`Apps.Icons`).
    pub fn icon_key(&self) -> String {
        format!("app:{}/{}#{}", self.package, self.class, self.serial)
    }

    /// Argumentos de las órdenes del lanzador (`Launch.java`).
    pub fn target_args(&self) -> Vec<u8> {
        let mut v = Vec::with_capacity(16 + self.package.len() + self.class.len());
        for s in [&self.package, &self.class] {
            v.extend_from_slice(&(s.len() as u32).to_le_bytes());
            v.extend_from_slice(s.as_bytes());
        }
        v.extend_from_slice(&self.serial.to_le_bytes());
        v
    }

    /// Lo que anuncia TalkBack, como Launcher3: la etiqueta con el perfil
    /// (`BaseIconCache.getUserBadgedLabel` → `contentDescription`) y, si la
    /// app está desactivada, envuelta en `disabled_app_label`
    /// (`BubbleTextView.applyLabel`).
    pub fn spoken(&self) -> String {
        let name = self.badged.as_deref().unwrap_or(&self.label);
        if self.enabled {
            name.to_string()
        } else {
            crate::strings::disabled_app(name)
        }
    }

    /// Descripción para la fila: solo cuando no coincide con la etiqueta
    /// visible (con la misma, TalkBack diría lo mismo sin ella).
    pub fn description(&self) -> Option<String> {
        let s = self.spoken();
        (s != self.label).then_some(s)
    }
}

/// Componente y perfil de una actividad.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct AppId {
    pub package: String,
    pub class: String,
    pub serial: u64,
}

/// Lo recibido: perfiles y actividades, sin ordenar.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Catalog {
    pub profiles: Vec<Profile>,
    pub apps: Vec<AppEntry>,
}

struct Reader<'a> {
    b: &'a [u8],
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        if self.b.len() < n {
            return None;
        }
        let (a, rest) = self.b.split_at(n);
        self.b = rest;
        Some(a)
    }
    fn u8(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }
    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }
    fn u64(&mut self) -> Option<u64> {
        Some(u64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }
    fn string(&mut self) -> Option<String> {
        let n = self.u32()? as usize;
        String::from_utf8(self.take(n)?.to_vec()).ok()
    }
}

/// `\h` de las expresiones regulares de Java: espacio horizontal.
fn is_h(c: char) -> bool {
    matches!(
        c,
        ' ' | '\t' | '\u{A0}' | '\u{1680}' | '\u{180E}' | '\u{2000}'
            ..='\u{200A}' | '\u{202F}' | '\u{205F}' | '\u{3000}'
    )
}

/// Terminador de línea de `java.util.regex` (sin `UNIX_LINES`): `$` también
/// encaja justo antes de uno al final del texto.
const LINE_TERMINATORS: [&str; 6] = ["\r\n", "\n", "\r", "\u{85}", "\u{2028}", "\u{2029}"];

/// `Utilities.trim` de Launcher3: `replaceAll("(^\\h+|\\h+$)", "")` y
/// después `String.trim()` (quita lo que sea ≤ U+0020 en los dos extremos).
/// Es el título que muestra y ordena Launcher3 (`IconCache.applyCacheEntry`).
pub fn launcher3_trim(s: &str) -> String {
    let t = s.trim_start_matches(is_h);
    // `\h+$`: al final, o delante de un terminador de línea final.
    let tail = LINE_TERMINATORS
        .iter()
        .find(|lt| t.ends_with(**lt))
        .copied()
        .unwrap_or("");
    let body = t[..t.len() - tail.len()].trim_end_matches(is_h);
    java_trim(&format!("{body}{tail}")).to_string()
}

/// `String.trim()` de Java.
fn java_trim(s: &str) -> &str {
    s.trim_matches(|c: char| c <= ' ')
}

/// Decodifica una instantánea; `None` si el formato no cuadra (se descarta
/// entera). Una actividad repetida (mismo componente y perfil) cuenta una vez,
/// como `AllAppsList.add`.
pub fn decode(b: &[u8]) -> Option<Catalog> {
    let mut r = Reader { b };
    if r.u8()? != 1 {
        return None;
    }
    let n = r.u32()? as usize;
    let mut profiles = Vec::with_capacity(n.min(16));
    for _ in 0..n {
        let serial = r.u64()?;
        let bits = r.u8()?;
        if bits & !7 != 0 {
            return None;
        }
        profiles.push(Profile {
            serial,
            own: bits & 1 != 0,
            unlocked: bits & 2 != 0,
            quiet: bits & 4 != 0,
        });
    }
    let m = r.u32()? as usize;
    let mut apps: Vec<AppEntry> = Vec::with_capacity(m.min(4096));
    let mut seen = std::collections::HashSet::with_capacity(m.min(4096));
    for _ in 0..m {
        let label = launcher3_trim(&r.string()?);
        let package = r.string()?;
        let class = r.string()?;
        let serial = r.u64()?;
        let badged = r.string()?;
        let profile = profiles.iter().find(|p| p.serial == serial)?;
        let entry = AppEntry {
            label,
            package,
            class,
            serial,
            badged: (!badged.is_empty()).then_some(badged),
            own_user: profile.own,
            enabled: !profile.quiet,
            searchable: profile.own || (profile.unlocked && !profile.quiet),
        };
        if seen.insert(entry.id()) {
            apps.push(entry);
        }
    }
    if !r.b.is_empty() {
        return None;
    }
    Some(Catalog { profiles, apps })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Codificación de prueba con el formato de `Apps.java`.
    pub(crate) fn encode(
        profiles: &[(u64, u8)],
        apps: &[(&str, &str, &str, u64, &str)],
    ) -> Vec<u8> {
        let mut v = vec![1];
        v.extend_from_slice(&(profiles.len() as u32).to_le_bytes());
        for (s, bits) in profiles {
            v.extend_from_slice(&s.to_le_bytes());
            v.push(*bits);
        }
        v.extend_from_slice(&(apps.len() as u32).to_le_bytes());
        for (label, pkg, cls, serial, badged) in apps {
            for s in [label, pkg, cls] {
                v.extend_from_slice(&(s.len() as u32).to_le_bytes());
                v.extend_from_slice(s.as_bytes());
            }
            v.extend_from_slice(&serial.to_le_bytes());
            v.extend_from_slice(&(badged.len() as u32).to_le_bytes());
            v.extend_from_slice(badged.as_bytes());
        }
        v
    }

    #[test]
    fn decodes_profiles_and_apps() {
        let b = encode(
            &[(0, 0b011), (10, 0b110)],
            &[
                ("Reloj", "com.android.deskclock", ".DeskClock", 0, ""),
                (
                    "Chrome",
                    "com.android.chrome",
                    "Main",
                    10,
                    "Chrome de trabajo",
                ),
            ],
        );
        let c = decode(&b).unwrap();
        assert_eq!(c.profiles.len(), 2);
        let clock = &c.apps[0];
        assert!(clock.own_user && clock.enabled && clock.searchable);
        assert_eq!(clock.badged, None);
        let chrome = &c.apps[1];
        assert!(!chrome.own_user && !chrome.enabled && !chrome.searchable);
        // Perfil en pausa: desactivada, y así lo anuncia Launcher3.
        assert_eq!(chrome.spoken(), "Se inhabilitó Chrome de trabajo");
        assert_eq!(
            chrome.description().as_deref(),
            Some("Se inhabilitó Chrome de trabajo")
        );
        assert_eq!(clock.spoken(), "Reloj");
        assert_eq!(clock.description(), None);
        assert_eq!(chrome.icon_key(), "app:com.android.chrome/Main#10");
    }

    #[test]
    fn an_active_work_app_is_announced_with_its_profile() {
        let b = encode(
            &[(0, 0b011), (10, 0b010)],
            &[(
                "Chrome",
                "com.android.chrome",
                "Main",
                10,
                "Chrome de trabajo",
            )],
        );
        let chrome = &decode(&b).unwrap().apps[0];
        assert!(chrome.enabled);
        assert_eq!(chrome.spoken(), "Chrome de trabajo");
        assert_eq!(chrome.description().as_deref(), Some("Chrome de trabajo"));
    }

    #[test]
    fn a_work_app_is_searchable_only_unlocked_and_not_paused() {
        for (bits, searchable) in [
            (0b000, false),
            (0b010, true),
            (0b110, false),
            (0b100, false),
        ] {
            let b = encode(&[(0, 1), (10, bits)], &[("A", "p", "c", 10, "")]);
            assert_eq!(
                decode(&b).unwrap().apps[0].searchable,
                searchable,
                "{bits:b}"
            );
        }
    }

    #[test]
    fn duplicates_count_once_and_bad_input_is_rejected() {
        let b = encode(&[(0, 1)], &[("A", "p", "c", 0, ""), ("A", "p", "c", 0, "")]);
        assert_eq!(decode(&b).unwrap().apps.len(), 1);
        // Perfil desconocido, señales de más, versión, sobrante y corte.
        assert!(decode(&encode(&[(0, 1)], &[("A", "p", "c", 5, "")])).is_none());
        assert!(decode(&encode(&[(0, 8)], &[])).is_none());
        let mut v = encode(&[(0, 1)], &[]);
        v[0] = 2;
        assert!(decode(&v).is_none());
        let mut v = encode(&[(0, 1)], &[("A", "p", "c", 0, "")]);
        v.push(0);
        assert!(decode(&v).is_none());
        v.truncate(v.len() - 3);
        assert!(decode(&v).is_none());
    }

    #[test]
    fn labels_are_trimmed_like_launcher3() {
        for (raw, want) in [
            (" Espacio", "Espacio"),
            ("\u{A0}\u{3000}Ancho\u{2003}", "Ancho"),
            ("Tab\tDentro", "Tab\tDentro"),
            ("Doble  Dentro", "Doble  Dentro"),
            ("Final \n", "Final"),
            ("\u{2028}Línea\u{2028}", "\u{2028}Línea\u{2028}"),
            ("Fin \u{2028}", "Fin\u{2028}"),
            ("\u{1}Control\u{1F}", "Control"),
            ("   ", ""),
            ("\u{200B}Cero", "\u{200B}Cero"),
        ] {
            assert_eq!(launcher3_trim(raw), want, "{raw:?}");
        }
    }

    #[test]
    fn target_args_match_launch_java() {
        let b = encode(&[(7, 1)], &[("A", "pk", "c", 7, "")]);
        let a = &decode(&b).unwrap().apps[0];
        assert_eq!(
            a.target_args(),
            b"\x02\x00\x00\x00pk\x01\x00\x00\x00c\x07\x00\x00\x00\x00\x00\x00\x00"
        );
    }
}
