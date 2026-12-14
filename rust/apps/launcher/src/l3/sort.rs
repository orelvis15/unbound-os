//! Orden alfabético de la lista de apps.
//!
//! Portado de Launcher3:
//! - `LabelComparator.compare` (`src/com/android/launcher3/util/LabelComparator.java`):
//!   primero los nombres que empiezan por letra o dígito, después
//!   `Collator.getInstance()` del idioma por defecto (fuerza terciaria y, en
//!   la mayoría de idiomas, sin normalización; ver `collate`).
//! - `AppInfoComparator.compare` (`src/com/android/launcher3/allapps/AppInfoComparator.java`):
//!   nombre, después `ComponentName.compareTo` (paquete y clase, unidades
//!   UTF-16 como `String.compareTo`) y por último el usuario: el propio
//!   primero y si no el número de serie.

use core::cmp::Ordering;

use super::Error;
use super::chartype::{code_point_at, is_letter_or_digit};
use super::collate;

/// Lo que `AppInfoComparator` lee de un `AppInfo`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AppKey {
    /// `getSortingTitle`: `appTitle` si no está vacío, si no `title`, si no "".
    pub label: Vec<u16>,
    /// `componentName.getPackageName()`.
    pub package: Vec<u16>,
    /// `componentName.getClassName()`.
    pub class: Vec<u16>,
    /// `UserCache.getSerialNumberForUser(user)`.
    pub user_serial: i64,
    /// `Process.myUserHandle().equals(user)`.
    pub is_own_user: bool,
}

impl AppKey {
    /// Construye la clave desde cadenas de Rust (sin sustitutos sueltos).
    pub fn new(
        label: &str,
        package: &str,
        class: &str,
        user_serial: i64,
        is_own_user: bool,
    ) -> Self {
        Self {
            label: label.encode_utf16().collect(),
            package: package.encode_utf16().collect(),
            class: class.encode_utf16().collect(),
            user_serial,
            is_own_user,
        }
    }
}

/// `LabelComparator` y `AppInfoComparator` para un idioma. Se construye una
/// vez (crea el intercalador) y se reutiliza.
#[derive(Debug)]
pub struct Sorter {
    collator: collate::JCollator,
    /// El intercalador por defecto de Android para este idioma no normaliza.
    normalization_off: bool,
}

impl Sorter {
    /// `Collator.getInstance()` con `locale` (BCP-47) como idioma por defecto.
    pub fn new(locale: &str) -> Result<Self, Error> {
        let parsed = collate::parse_locale(locale)?;
        Ok(Self {
            collator: collate::new_collator(&parsed, None)?,
            normalization_off: collate::default_normalization_off(&parsed),
        })
    }

    /// `true` si el intercalador por defecto de Android para este idioma
    /// normaliza (`Collator.getDecomposition() != NO_DECOMPOSITION`).
    pub fn normalizes(&self) -> bool {
        !self.normalization_off
    }

    /// `LabelComparator.compare(titleA, titleB)`.
    pub fn compare_labels(&self, title_a: &[u16], title_b: &[u16]) -> Ordering {
        // Ensure that we de-prioritize any titles that don't start with a
        // linguistic letter or digit
        let a_starts_with_letter =
            !title_a.is_empty() && is_letter_or_digit(code_point_at(title_a, 0));
        let b_starts_with_letter =
            !title_b.is_empty() && is_letter_or_digit(code_point_at(title_b, 0));
        if a_starts_with_letter && !b_starts_with_letter {
            return Ordering::Less;
        } else if !a_starts_with_letter && b_starts_with_letter {
            return Ordering::Greater;
        }

        // Order by the title in the current locale
        if self.normalization_off {
            // Sin normalización, como Collator.getInstance() en Android.
            let a = collate::fcd_guard(title_a);
            let b = collate::fcd_guard(title_b);
            collate::compare(
                &self.collator,
                a.as_deref().unwrap_or(title_a),
                b.as_deref().unwrap_or(title_b),
            )
        } else {
            collate::compare(&self.collator, title_a, title_b)
        }
    }

    /// `AppInfoComparator.compare(a, b)`. Como en Java, si `a` es del usuario
    /// propio y empata en nombre y componente devuelve `Less` sin mirar `b`.
    pub fn compare(&self, a: &AppKey, b: &AppKey) -> Ordering {
        // Order by the title in the current locale
        let result = self.compare_labels(&a.label, &b.label);
        if result != Ordering::Equal {
            return result;
        }

        // If labels are same, compare component names
        let result = a
            .package
            .cmp(&b.package)
            .then_with(|| a.class.cmp(&b.class));
        if result != Ordering::Equal {
            return result;
        }

        if a.is_own_user {
            Ordering::Less
        } else {
            a.user_serial.cmp(&b.user_serial)
        }
    }

    /// Ordena como `List.sort(new AppInfoComparator(context))` (estable). Dos
    /// entradas repetidas del usuario propio (mismo nombre y componente, que
    /// `AllAppsList` no admite) se tratan como iguales para que el orden sea
    /// total; en el resto es [`Sorter::compare`].
    pub fn sort(&self, apps: &mut [AppKey]) {
        apps.sort_by(|a, b| self.compare_total(a, b));
    }

    /// Ordena índices de `apps` sin moverlas.
    pub fn sorted_indices(&self, apps: &[AppKey]) -> Vec<usize> {
        let mut order: Vec<usize> = (0..apps.len()).collect();
        order.sort_by(|&i, &j| self.compare_total(&apps[i], &apps[j]));
        order
    }

    fn compare_total(&self, a: &AppKey, b: &AppKey) -> Ordering {
        let r = self.compare(a, b);
        if r == Ordering::Less
            && a.is_own_user
            && b.is_own_user
            && a.package == b.package
            && a.class == b.class
            && self.compare_labels(&a.label, &b.label) == Ordering::Equal
        {
            return Ordering::Equal;
        }
        r
    }
}
