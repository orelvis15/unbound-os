//! Textos. Los que también tiene Launcher3 son los suyos en español de
//! América (`res/values-es-rUS/strings.xml`, rama de Android 17 de
//! GrapheneOS); los propios del lanzador siguen el mismo tono.

/// `all_apps_search_bar_hint`.
pub const SEARCH_HINT: &str = "Buscar apps";
/// `all_apps_label`.
pub const ALL_APPS: &str = "Todas las apps";
/// `activity_not_found`.
pub const NOT_INSTALLED: &str = "No se instaló la aplicación.";
/// Propio: sección de favoritas.
pub const FAVORITES: &str = "Favoritas";
/// Propio: acción de pulsación larga.
pub const ADD_FAVORITE: &str = "Añadir a favoritas";
pub const REMOVE_FAVORITE: &str = "Quitar de favoritas";
/// Propio: acceso a la elección de lanzador del sistema.
pub const CHOOSE_LAUNCHER: &str = "Elegir otro lanzador";

/// `disabled_app_label`: lo que anuncia `BubbleTextView.applyLabel` de una
/// app desactivada (perfil en pausa).
pub fn disabled_app(name: &str) -> String {
    format!("Se inhabilitó {name}")
}

/// `all_apps_no_search_results`.
pub fn no_results(query: &str) -> String {
    format!("No hay apps que coincidan con \"{query}\"")
}
