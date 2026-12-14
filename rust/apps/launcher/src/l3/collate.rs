//! Intercaladores de ICU4X con la semántica de `java.text.Collator` en Android.
//!
//! En Android, `java.text.Collator.getInstance(locale)` envuelve el
//! intercalador de ICU para ese idioma (`android.icu.text.Collator`). Aquí se
//! usa `icu_collator` (ICU4X) con sus datos compilados. Dos diferencias de
//! diseño entre ICU4C/ICU4J e ICU4X importan para Launcher3 y se compensan
//! aquí:
//!
//! 1. Sustitutos sueltos. ICU4X compara escalares Unicode y trata cada
//!    sustituto suelto como U+FFFD: todos serían iguales entre sí y a U+FFFD.
//!    ICU4C/ICU4J les dan el peso implícito de punto de código no asignado de
//!    su propio valor (orden léxico, entre U+D7FF y U+E000). Si alguna de las
//!    dos cadenas tiene un sustituto suelto `s`, este se sustituye por dos
//!    puntos de código no asignados: U+D7FF (el último antes de los
//!    sustitutos, con el peso implícito inmediatamente anterior) y U+D0000 + `s`
//!    (U+DD800..U+DDFFF, plano 13) para distinguir unos sustitutos de otros. El
//!    resultado ordena igual que ICU4C frente a cualquier carácter salvo un
//!    U+D7FF real (no asignado en ninguna versión de Unicode).
//!
//! 2. Normalización. ICU4X siempre normaliza a NFD; en ICU4J es opcional y en
//!    Android está desactivada por defecto salvo en los idiomas cuya
//!    personalización de CLDR la activa (ver [`NORMALIZATION_ON`]).
//!    `StringMatcher` la activa siempre (`CANONICAL_DECOMPOSITION`), así que
//!    no necesita nada. `LabelComparator` usa el valor por defecto: sin
//!    normalización, ICU4C toma cada carácter en el orden en que viene con la
//!    descomposición canónica de ese carácter (sus datos tienen el cierre
//!    canónico), sin reordenar marcas combinatorias entre caracteres. Solo
//!    cambia el resultado en cadenas que no están en forma FCD. Para
//!    reproducirlo, [`fcd_guard`] inserta U+034F COMBINING GRAPHEME JOINER
//!    (clase combinatoria 0, ignorable por completo en la intercalación) en
//!    cada frontera donde la NFD de ICU4X reordenaría marcas.
//!
//! 3. Datos de Android. AOSP solo modifica un archivo de intercalación de
//!    ICU: el japonés pone kana y Han delante del latín. Ver
//!    [`super::android_ja`].

use core::cmp::Ordering;

use icu_collator::options::{CollatorOptions, Strength};
use icu_collator::{Collator, CollatorBorrowed, CollatorPreferences};
use icu_locale_core::Locale;
use icu_normalizer::properties::{CanonicalCombiningClassMap, CanonicalDecomposition, Decomposed};

use super::Error;
use super::android_ja;
use super::chartype::{code_point_at, is_high_surrogate, is_low_surrogate};

/// Idiomas cuyo intercalador por defecto en Android activa la normalización
/// (`[normalization on]` en su personalización de CLDR). Lista obtenida en el
/// emulador (ICU 75, CLDR 45) con `Collator.getAvailableULocales()` y
/// `getDecomposition()`; ningún otro idioma la activa.
pub(crate) const NORMALIZATION_ON: &[&str] = &[
    "as", "bn", "bo", "el", "fa", "gu", "he", "hi", "ig", "km", "kn", "kok", "mr", "my", "or",
    "pa", "ps", "si", "ta", "te", "th", "vi", "wo", "yi", "yo",
];

/// Analiza una etiqueta BCP-47 (se admite `_` como separador).
pub(crate) fn parse_locale(locale: &str) -> Result<Locale, Error> {
    let tag = locale.replace('_', "-");
    Locale::try_from_str(&tag).map_err(|_| Error::InvalidLocale(locale.to_owned()))
}

/// `true` si el intercalador por defecto de Android para `locale` no
/// normaliza (`Collator.getDecomposition() == NO_DECOMPOSITION`).
pub(crate) fn default_normalization_off(locale: &Locale) -> bool {
    let language = locale.id.language.as_str();
    // Códigos antiguos que Java aún usa para hebreo y yidis.
    let language = match language {
        "iw" => "he",
        "ji" => "yi",
        other => other,
    };
    !NORMALIZATION_ON.contains(&language)
}

/// Intercalador de un idioma: el de los datos compilados o, para el japonés,
/// uno propio con la reordenación de Android.
#[derive(Debug)]
pub(crate) enum JCollator {
    Baked(CollatorBorrowed<'static>),
    /// En caja: el intercalador propio es mucho mayor que el prestado.
    AndroidJa(Box<Collator>),
}

/// Intercalador para `locale`; `strength` `None` deja la del idioma.
pub(crate) fn new_collator(
    locale: &Locale,
    strength: Option<Strength>,
) -> Result<JCollator, Error> {
    let mut options = CollatorOptions::default();
    options.strength = strength;
    let prefs = CollatorPreferences::from(locale);
    if android_ja::applies(locale.id.language.as_str()) {
        return android_ja::new_collator(prefs, options).map(|c| JCollator::AndroidJa(Box::new(c)));
    }
    Collator::try_new(prefs, options)
        .map(JCollator::Baked)
        .map_err(|e| Error::Data(e.to_string()))
}

/// `Collator.compare(a, b)` sobre UTF-16 de Java.
pub(crate) fn compare(collator: &JCollator, a: &[u16], b: &[u16]) -> Ordering {
    match collator {
        JCollator::Baked(c) => compare_with(c, a, b),
        JCollator::AndroidJa(c) => compare_with(&c.as_borrowed(), a, b),
    }
}

fn compare_with(collator: &CollatorBorrowed<'_>, a: &[u16], b: &[u16]) -> Ordering {
    if has_lone_surrogate(a) || has_lone_surrogate(b) {
        collator.compare(&to_scalars(a), &to_scalars(b))
    } else {
        collator.compare_utf16(a, b)
    }
}

/// Último punto de código antes de los sustitutos (no asignado).
const BEFORE_SURROGATES: char = '\u{D7FF}';
/// Base del bloque del plano 13 que distingue unos sustitutos de otros.
const LONE_SURROGATE_BASE: u32 = 0xD0000;
/// U+034F COMBINING GRAPHEME JOINER.
const CGJ: u16 = 0x034F;

fn has_lone_surrogate(s: &[u16]) -> bool {
    let mut i = 0;
    while i < s.len() {
        let c = s[i];
        if is_high_surrogate(c) {
            match s.get(i + 1) {
                Some(&lo) if is_low_surrogate(lo) => i += 2,
                _ => return true,
            }
        } else if is_low_surrogate(c) {
            return true;
        } else {
            i += 1;
        }
    }
    false
}

fn to_scalars(s: &[u16]) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for r in char::decode_utf16(s.iter().copied()) {
        match r {
            Ok(c) => out.push(c),
            Err(e) => {
                out.push(BEFORE_SURROGATES);
                let cp = LONE_SURROGATE_BASE + u32::from(e.unpaired_surrogate());
                out.push(char::from_u32(cp).unwrap_or(char::REPLACEMENT_CHARACTER));
            }
        }
    }
    out
}

/// Clases combinatorias de la primera y la última unidad de la
/// descomposición canónica completa de `cp` (lccc y tccc de FCD). Un
/// sustituto suelto tiene clase 0.
fn lead_trail_ccc(cp: u32) -> (u8, u8) {
    let Some(c) = char::from_u32(cp) else {
        return (0, 0);
    };
    let decomposition = CanonicalDecomposition::new();
    let ccc = CanonicalCombiningClassMap::new();
    let ends = |mut c: char, take_last: bool| loop {
        match decomposition.decompose(c) {
            Decomposed::Default => return c,
            Decomposed::Singleton(s) => c = s,
            Decomposed::Expansion(a, b) => c = if take_last { b } else { a },
        }
    };
    (ccc.get_u8(ends(c, false)), ccc.get_u8(ends(c, true)))
}

/// Si `s` no está en forma FCD, devuelve una copia con U+034F insertado
/// delante de cada carácter cuya clase inicial sea distinta de 0 y menor que
/// la clase final del anterior; así la NFD de ICU4X no mueve marcas de un
/// carácter a otro y el resultado es el de ICU4C sin normalización.
pub(crate) fn fcd_guard(s: &[u16]) -> Option<Vec<u16>> {
    // Por debajo de U+0300 ningún carácter empieza por una marca combinatoria.
    if s.iter().all(|&u| u < 0x0300) {
        return None;
    }
    let mut out: Option<Vec<u16>> = None;
    let mut prev_trail = 0u8;
    let mut i = 0;
    while i < s.len() {
        let cp = code_point_at(s, i);
        let n = if cp >= 0x10000 { 2 } else { 1 };
        let (lead, trail) = lead_trail_ccc(cp);
        if lead != 0 && lead < prev_trail {
            out.get_or_insert_with(|| s[..i].to_vec()).push(CGJ);
        }
        if let Some(o) = out.as_mut() {
            o.extend_from_slice(&s[i..i + n]);
        }
        prev_trail = trail;
        i += n;
    }
    out
}
