//! Búsqueda de apps por nombre.
//!
//! Portado de `DefaultAppSearchAlgorithm.java` de Launcher3
//! (`src/com/android/launcher3/allapps/search/DefaultAppSearchAlgorithm.java`):
//! `getTitleMatchResult` (consulta en minúsculas con el idioma por defecto,
//! como mucho `MAX_RESULTS_COUNT` resultados en el orden de entrada) y la
//! condición de `isSearchableApp`, más `PRIVATE_SPACE_PACKAGE` de
//! `AlphabeticalAppsList.java`.
//!
//! El orden de entrada lo decide quien llama. En Launcher3, `doSearch` pasa
//! `AllAppsList.data` filtrada, que está en el orden de carga, no en el de
//! `AppInfoComparator`.

use super::matcher::Matcher;

/// `DefaultAppSearchAlgorithm.MAX_RESULTS_COUNT`.
pub const MAX_RESULTS_COUNT: usize = 5;

/// `AlphabeticalAppsList.PRIVATE_SPACE_PACKAGE`: la entrada que abre el
/// espacio privado; nunca sale en la búsqueda.
pub const PRIVATE_SPACE_PACKAGE: &str = "com.android.privatespace";

/// Tipo de perfil del usuario de la app (`UserIconInfo`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ProfileKind {
    /// Usuario principal.
    #[default]
    Main,
    /// Perfil de trabajo (`isWork()`).
    Work,
    /// Espacio privado (`isPrivate()`).
    Private,
    /// Cualquier otro perfil (por ejemplo, apps clonadas).
    Other,
}

/// Estado del perfil que consulta `isSearchableApp` (`CachedUserInfo`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ProfileState {
    /// `getIconInfo().isWork()` / `isPrivate()`.
    pub kind: ProfileKind,
    /// `isUnlocked()`.
    pub unlocked: bool,
    /// `isQuietModeEnabled()`.
    pub quiet_mode: bool,
}

/// Una app candidata para [`search`].
#[derive(Clone, Copy, Debug)]
pub struct SearchItem<'a> {
    /// `info.title` (el texto que se compara con la consulta).
    pub title: &'a [u16],
    /// `info.getTargetPackage()`.
    pub package: &'a [u16],
    /// Estado del perfil de `info.user`.
    pub profile: ProfileState,
}

/// `DefaultAppSearchAlgorithm.isSearchableApp`: fuera la entrada del
/// espacio privado; las apps de trabajo o privadas solo si su perfil está
/// desbloqueado y sin modo silencio.
pub fn is_searchable(package: &[u16], profile: ProfileState) -> bool {
    let is_private_space_entry = package
        .iter()
        .copied()
        .eq(PRIVATE_SPACE_PACKAGE.encode_utf16());
    let restricted = matches!(profile.kind, ProfileKind::Private | ProfileKind::Work);
    !is_private_space_entry && (!restricted || (profile.unlocked && !profile.quiet_mode))
}

/// `getTitleMatchResult(apps.filter(isSearchableApp), query)`: devuelve los
/// índices (en el orden de `apps`) de como mucho [`MAX_RESULTS_COUNT`] apps
/// cuyo título encaja con la consulta. `matcher` aporta el idioma: la
/// consulta se pasa a minúsculas con él.
pub fn search<'a, I>(matcher: &Matcher, apps: I, query: &[u16]) -> Vec<usize>
where
    I: IntoIterator<Item = SearchItem<'a>>,
{
    // Do an intersection of the words in the query and each title, and filter out all the
    // apps that don't match all of the words in the query.
    let query_text_lower = matcher.lower(query);
    let mut result = Vec::new();
    for (i, info) in apps.into_iter().enumerate() {
        if result.len() >= MAX_RESULTS_COUNT {
            break;
        }
        if is_searchable(info.package, info.profile)
            && matcher.matches(&query_text_lower, info.title)
        {
            result.push(i);
        }
    }
    result
}
