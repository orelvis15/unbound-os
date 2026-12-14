//! Orden y búsqueda de la lista con las reglas de Launcher3 ([`crate::l3`]):
//! `AppInfoComparator` para el orden y `getTitleMatchResult` con
//! `isSearchableApp` para la búsqueda, con el intercalador del idioma de la
//! ventana (el `Locale.getDefault()` de Launcher3).

use crate::apps::AppEntry;
use crate::l3::{self, AppKey, Matcher, ProfileKind, ProfileState, SearchItem, Sorter};

/// Máximo de resultados de una búsqueda (`MAX_RESULTS_COUNT`).
pub const MAX_RESULTS: usize = l3::MAX_RESULTS_COUNT;

/// Comparadores para el idioma de la ventana; se crean una vez.
pub struct Order {
    sorter: Sorter,
    matcher: Matcher,
}

/// Raíz de CLDR, para un idioma que ICU4X no reconoce.
const ROOT: &str = "und";

fn utf16(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

impl Order {
    pub fn new(locale: &str) -> Order {
        let tag = if locale.is_empty() { ROOT } else { locale };
        let sorter = Sorter::new(tag)
            .or_else(|_| Sorter::new(ROOT))
            .expect("los datos compilados traen la raíz");
        let matcher = Matcher::new(tag)
            .or_else(|_| Matcher::new(ROOT))
            .expect("los datos compilados traen la raíz");
        Order { sorter, matcher }
    }

    /// Ordena como `AppInfoComparator` (con `List.sort`, estable).
    pub fn sort(&self, apps: Vec<AppEntry>) -> Vec<AppEntry> {
        let keys: Vec<AppKey> = apps
            .iter()
            .map(|a| AppKey {
                label: utf16(&a.label),
                package: utf16(&a.package),
                class: utf16(&a.class),
                user_serial: a.serial as i64,
                is_own_user: a.own_user,
            })
            .collect();
        let order = self.sorter.sorted_indices(&keys);
        let mut slots: Vec<Option<AppEntry>> = apps.into_iter().map(Some).collect();
        order.into_iter().filter_map(|i| slots[i].take()).collect()
    }

    /// Índices de `apps` (ya ordenadas) que encajan con `query`, como
    /// `getTitleMatchResult` sobre las apps que admiten búsqueda: como mucho
    /// [`MAX_RESULTS`], en el orden de la lista.
    pub fn search(&self, apps: &[AppEntry], query: &str) -> Vec<usize> {
        let titles: Vec<(Vec<u16>, Vec<u16>)> = apps
            .iter()
            .map(|a| (utf16(&a.label), utf16(&a.package)))
            .collect();
        let items = apps.iter().zip(&titles).map(|(a, (t, p))| SearchItem {
            title: t,
            package: p,
            profile: profile(a),
        });
        l3::search(&self.matcher, items, &utf16(query))
    }
}

/// Lo que `isSearchableApp` mira del perfil: el propio no tiene
/// restricciones; los demás (trabajo, espacio privado) solo con el perfil
/// desbloqueado y sin pausa.
fn profile(a: &AppEntry) -> ProfileState {
    if a.own_user {
        ProfileState::default()
    } else {
        ProfileState {
            kind: ProfileKind::Work,
            // `searchable` ya es «desbloqueado y sin pausa» (apps::decode).
            unlocked: a.searchable,
            quiet_mode: !a.enabled,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(label: &str, pkg: &str, serial: u64, own: bool) -> AppEntry {
        AppEntry {
            label: label.into(),
            package: pkg.into(),
            class: ".Main".into(),
            serial,
            badged: None,
            own_user: own,
            enabled: true,
            searchable: true,
        }
    }

    #[test]
    fn sorts_with_the_collator_and_letters_first() {
        let o = Order::new("es-ES");
        let apps = vec![
            app("#Etiqueta", "a", 0, true),
            app("Ñu", "b", 0, true),
            app("nube", "c", 0, true),
            app("Árbol", "d", 0, true),
            app("Zeta", "e", 0, true),
        ];
        let got: Vec<String> = o.sort(apps).into_iter().map(|a| a.label).collect();
        assert_eq!(got, ["Árbol", "nube", "Ñu", "Zeta", "#Etiqueta"]);
    }

    #[test]
    fn same_label_orders_by_component_then_own_profile() {
        let o = Order::new("en-US");
        let apps = vec![
            app("Chat", "com.b", 0, true),
            app("Chat", "com.a", 10, false),
            app("Chat", "com.a", 0, true),
        ];
        let got: Vec<(String, u64)> = o
            .sort(apps)
            .into_iter()
            .map(|a| (a.package, a.serial))
            .collect();
        assert_eq!(
            got,
            [
                ("com.a".into(), 0),
                ("com.a".into(), 10),
                ("com.b".into(), 0)
            ]
        );
    }

    #[test]
    fn searches_word_starts_like_launcher3() {
        let o = Order::new("en-US");
        let apps = o.sort(vec![
            app("WhatsApp", "w", 0, true),
            app("YouTube Music", "y", 0, true),
            app("7-Eleven", "s", 0, true),
            app("Café", "c", 0, true),
        ]);
        let found = |q: &str| -> Vec<String> {
            o.search(&apps, q)
                .into_iter()
                .map(|i| apps[i].label.clone())
                .collect()
        };
        assert_eq!(found("app"), ["WhatsApp"]);
        assert_eq!(found("music"), ["YouTube Music"]);
        assert_eq!(found("eleven"), ["7-Eleven"]);
        assert_eq!(found("cafe"), ["Café"]);
        assert!(found("hats").is_empty());
    }

    #[test]
    fn an_unknown_locale_falls_back_to_the_root() {
        let o = Order::new("no válido");
        let apps = o.sort(vec![app("b", "b", 0, true), app("a", "a", 0, true)]);
        assert_eq!(apps[0].label, "a");
    }

    #[test]
    fn a_locked_or_paused_work_app_is_not_searchable() {
        let o = Order::new("en-US");
        let mut locked = app("Mail", "m", 10, false);
        locked.searchable = false;
        let mut paused = app("Maps", "p", 10, false);
        paused.searchable = false;
        paused.enabled = false;
        let apps = vec![locked, paused, app("Music", "u", 0, true)];
        assert_eq!(o.search(&apps, "m"), vec![2]);
    }
}
