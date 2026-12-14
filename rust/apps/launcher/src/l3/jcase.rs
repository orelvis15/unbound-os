//! `String.toLowerCase(Locale)` tal como lo hace Android.
//!
//! Portado de `java.lang.CaseMapper.toLowerCase(Locale, String)` (libcore de
//! Android, `luni/src/main/java/java/lang/CaseMapper.java`; comprobado en el
//! bytecode de `core-libart.jar` del emulador con Android 15):
//!
//! 1. Si el idioma (`Locale.getLanguage()`) es `tr`, `az` o `lt`, toda la
//!    cadena pasa a ICU (`CaseMapperNative.toLowerCase`, minúsculas completas
//!    y sensibles al contexto de ICU4C).
//! 2. Si no, se recorre la cadena unidad a unidad. Si aparece U+0130 (İ) o
//!    cualquier sustituto alto (emparejado o no), toda la cadena pasa a ICU.
//! 3. Si no, U+03A3 (Σ) se convierte en ς cuando `isFinalSigma` lo dice (una
//!    heurística propia de Android, más simple que la condición Final_Sigma de
//!    Unicode) y el resto con `Character.toLowerCase(char)`, el mapeo simple.
//!
//! La parte de ICU se hace con `icu_casemap` (ICU4X), que porta los mapeos y
//! contextos de ICU4C (`ucase.cpp`). ICU4X trabaja con escalares Unicode, así
//! que los sustitutos sueltos se copian sin cambios y la cadena se corta en
//! ellos: es equivalente a ICU4C, donde un sustituto suelto no es letra con
//! mayúsculas ni ignorable y tiene clase combinatoria 0, de modo que también
//! corta los contextos Final_Sigma, After_I, Before_Dot y More_Above.

use icu_casemap::CaseMapper;
use icu_locale_core::LanguageIdentifier;

use super::chartype::{is_high_surrogate, is_lower_case, is_title_case, is_upper_case};

const LATIN_CAPITAL_I_WITH_DOT: u16 = 0x0130;
const GREEK_CAPITAL_SIGMA: u16 = 0x03A3;
const GREEK_SMALL_FINAL_SIGMA: u16 = 0x03C2;

/// El idioma de un `Locale` de Java a efectos de `toLowerCase`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaseLocale {
    /// `Locale.getLanguage()`: subetiqueta de idioma en minúsculas o vacía.
    language: String,
    /// El mismo idioma para ICU4X (`und` si está vacío o no es válido).
    langid: LanguageIdentifier,
}

impl CaseLocale {
    /// A partir de una etiqueta BCP-47 (`tr-TR`, `es-ES`, `und`…); se acepta
    /// `_` como separador. Solo cuenta el idioma, como en Android.
    pub fn new(locale: &str) -> Self {
        let first = locale.split(['-', '_']).next().unwrap_or("");
        let language = if (2..=8).contains(&first.len())
            && first.bytes().all(|b| b.is_ascii_alphabetic())
            && !first.eq_ignore_ascii_case("und")
        {
            first.to_ascii_lowercase()
        } else {
            String::new()
        };
        let langid = if language.is_empty() {
            LanguageIdentifier::UNKNOWN
        } else {
            LanguageIdentifier::try_from_str(&language).unwrap_or(LanguageIdentifier::UNKNOWN)
        };
        Self { language, langid }
    }

    /// `Locale.getLanguage()`.
    pub fn language(&self) -> &str {
        &self.language
    }

    /// `CaseMapper.toLowerCase(locale, s)`.
    pub fn to_lower_case(&self, s: &[u16]) -> Vec<u16> {
        // Punt hard cases to ICU4C.
        if matches!(self.language.as_str(), "tr" | "az" | "lt") {
            return self.icu_to_lower(s);
        }
        let mut out = Vec::with_capacity(s.len());
        for (i, &ch) in s.iter().enumerate() {
            let new_ch = if ch == LATIN_CAPITAL_I_WITH_DOT || is_high_surrogate(ch) {
                // Punt these hard cases.
                return self.icu_to_lower(s);
            } else if ch == GREEK_CAPITAL_SIGMA && is_final_sigma(s, i) {
                GREEK_SMALL_FINAL_SIGMA
            } else {
                char_to_lower_case(ch)
            };
            out.push(new_ch);
        }
        out
    }

    /// `CaseMapperNative.toLowerCase(s, locale)`: minúsculas completas de ICU
    /// para el idioma, con los sustitutos sueltos intactos.
    fn icu_to_lower(&self, s: &[u16]) -> Vec<u16> {
        let cm = CaseMapper::new();
        let mut out = Vec::with_capacity(s.len() + 2);
        let mut segment = String::new();
        let flush = |segment: &mut String, out: &mut Vec<u16>| {
            if !segment.is_empty() {
                out.extend(cm.lowercase_to_string(segment, &self.langid).encode_utf16());
                segment.clear();
            }
        };
        for unit in char::decode_utf16(s.iter().copied()) {
            match unit {
                Ok(c) => segment.push(c),
                Err(e) => {
                    flush(&mut segment, &mut out);
                    out.push(e.unpaired_surrogate());
                }
            }
        }
        flush(&mut segment, &mut out);
        out
    }
}

/// `Character.toLowerCase(char)`: ASCII directo y, desde U+0080, el mapeo
/// simple de ICU (`u_tolower`), truncado a `char` como hace el `(char)` de
/// Java. Un sustituto suelto no cambia.
pub fn char_to_lower_case(ch: u16) -> u16 {
    if (u16::from(b'A')..=u16::from(b'Z')).contains(&ch) {
        return ch + 32;
    }
    if ch < 128 {
        return ch;
    }
    match char::from_u32(u32::from(ch)) {
        // Truncado intencionado: es el `(char) toLowerCase((int) ch)` de Java.
        Some(c) => CaseMapper::new().simple_lowercase(c) as u32 as u16,
        None => ch,
    }
}

/// `CaseMapper.isFinalSigma(String, int)` de Android, literal.
fn is_final_sigma(s: &[u16], index: usize) -> bool {
    // TODO: this is all wrong.
    // It's wrong to assume that the string before and after are not themselves (in a
    // case-insensitive context) the capital sigma.
    if index == 0 {
        return false;
    }
    let previous = s[index - 1];
    if !(is_lower_case(previous) || is_upper_case(previous) || is_title_case(previous)) {
        return false;
    }
    if index + 1 >= s.len() {
        return true;
    }
    let next = s[index + 1];
    !(is_lower_case(next) || is_upper_case(next) || is_title_case(next))
}
