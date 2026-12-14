//! Búsqueda y orden de apps con la semántica exacta de Launcher3.
//!
//! Port a Rust de la lógica de Launcher3 (AOSP, árbol de GrapheneOS para
//! Android 17, commit `e3be6e904c587478030223d378af71462b85306b`, Apache-2.0;
//! ver `NOTICE`) que decide cómo se ordena la lista de apps y qué apps salen al
//! escribir en el buscador:
//!
//! - [`Matcher`]: `StringMatcherUtility` (coincidencia por prefijo en puntos de
//!   corte con intercalación primaria, y búsqueda por subcadena si la consulta
//!   tiene caracteres Han).
//! - [`Sorter`]: `LabelComparator` y `AppInfoComparator`.
//! - [`search`]: `DefaultAppSearchAlgorithm.getTitleMatchResult` con la regla
//!   de `isSearchableApp`.
//! - [`lower`]: `String.toLowerCase(Locale)` de Android.
//!
//! Las cadenas son UTF-16 (`&[u16]`), como `String` de Java: los índices, las
//! longitudes y los sustitutos sueltos se comportan igual que en el original.
//! El idioma es una etiqueta BCP-47 que elige quien llama (el idioma por
//! defecto del sistema en Launcher3). [`Matcher`] y [`Sorter`] crean su
//! intercalador al construirse: se crean una vez por idioma y se reutilizan.
//!
//! La intercalación y las propiedades Unicode vienen de ICU4X con datos
//! compilados (`icu_collator`, `icu_properties`, `icu_casemap`); Android usa
//! ICU4C/ICU4J. El oráculo de `tests/reference/launcher-oracle` compara este
//! port con el Java original ejecutado en Android y documenta las diferencias
//! de datos entre versiones de Unicode y CLDR.
//!
//! Ningún tipo de este módulo registra ni guarda el texto que recibe.
//!
//! ```
//! use unbound_app_launcher::l3::{Matcher, Sorter, AppKey, search, SearchItem, ProfileState};
//!
//! let utf16 = |s: &str| s.encode_utf16().collect::<Vec<u16>>();
//! let matcher = Matcher::new("es-ES").unwrap();
//! assert!(matcher.matches(&utf16("tube"), &utf16("YouTube")));
//! assert!(!matcher.matches(&utf16("out"), &utf16("YouTube")));
//!
//! let sorter = Sorter::new("es-ES").unwrap();
//! let mut apps = vec![
//!     AppKey::new("Ñu", "com.example.nu", "Main", 0, true),
//!     AppKey::new("Nube", "com.example.nube", "Main", 0, true),
//! ];
//! sorter.sort(&mut apps);
//! assert_eq!(apps[0].label, utf16("Nube"));
//!
//! let items = apps.iter().map(|a| SearchItem {
//!     title: &a.label,
//!     package: &a.package,
//!     profile: ProfileState::default(),
//! });
//! assert_eq!(search(&matcher, items, &utf16("ÑU")), vec![1]);
//! ```

mod android_ja;
mod chartype;
mod collate;
mod jcase;
mod matcher;
mod search;
mod sort;

pub use chartype::{code_point_at, get_type, is_han, is_letter_or_digit};
pub use jcase::CaseLocale;
pub use matcher::Matcher;
pub use search::{
    MAX_RESULTS_COUNT, PRIVATE_SPACE_PACKAGE, ProfileKind, ProfileState, SearchItem, is_searchable,
    search,
};
pub use sort::{AppKey, Sorter};

/// Propiedades de `java.lang.Character` (tipos de `getType` y pruebas de
/// mayúsculas) tal como las usa este port, para pruebas y herramientas.
pub mod character {
    pub use super::chartype::*;
    pub use super::jcase::char_to_lower_case;
}

/// Errores al construir un [`Matcher`] o un [`Sorter`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// La etiqueta de idioma no es BCP-47 válida.
    InvalidLocale(String),
    /// ICU4X no pudo cargar los datos de intercalación.
    Data(String),
}

impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::InvalidLocale(tag) => write!(f, "etiqueta de idioma no válida: {tag}"),
            Self::Data(e) => write!(f, "datos de ICU4X: {e}"),
        }
    }
}

impl std::error::Error for Error {}

/// `s.toLowerCase(locale)` de Android (`CaseMapper.toLowerCase`), con
/// `locale` en BCP-47. Para muchas llamadas con el mismo idioma conviene
/// [`CaseLocale`] o [`Matcher::lower`].
pub fn lower(s: &[u16], locale: &str) -> Vec<u16> {
    CaseLocale::new(locale).to_lower_case(s)
}
