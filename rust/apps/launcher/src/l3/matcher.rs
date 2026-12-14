//! Coincidencia de la consulta con el nombre de la app.
//!
//! Portado de `StringMatcherUtility.java` de Launcher3
//! (`src/com/android/launcher3/search/StringMatcherUtility.java`):
//! `matches`, `getListOfBreakpoints`, `StringMatcher` (`matches`, `isBreak`),
//! `StringMatcherSpace.isBreak` y `requestSimpleFuzzySearch`. Todo trabaja
//! con unidades UTF-16 como `String` de Java: longitudes, índices y
//! `substring` cuentan unidades, y `codePointAt` en un sustituto bajo
//! devuelve el sustituto suelto (tipo `SURROGATE`).

use core::cmp::Ordering;

use icu_collator::options::Strength;

use super::Error;
use super::chartype::{
    CURRENCY_SYMBOL, DASH_PUNCTUATION, DECIMAL_DIGIT_NUMBER, LETTER_NUMBER, LINE_SEPARATOR,
    LOWERCASE_LETTER, MATH_SYMBOL, OTHER_LETTER, OTHER_NUMBER, OTHER_PUNCTUATION, OTHER_SYMBOL,
    PARAGRAPH_SEPARATOR, SPACE_SEPARATOR, TITLECASE_LETTER, UNASSIGNED, UPPERCASE_LETTER,
    char_count, code_point_at, get_type, is_han,
};
use super::collate;
use super::jcase::CaseLocale;

/// `StringMatcher.MAX_UNICODE`.
const MAX_UNICODE: u16 = 0xFFFF;
/// `StringMatcherUtility.SPACE`.
const SPACE: u16 = 0x0020;

/// Reglas de corte de palabra.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BreakRule {
    /// `StringMatcher.isBreak`: espacios, cambios de mayúsculas, dígitos y
    /// símbolos.
    Default,
    /// `StringMatcherSpace.isBreak`: solo el inicio y tras un espacio.
    Space,
}

/// `StringMatcherUtility.StringMatcher` (o `StringMatcherSpace`) para un
/// idioma: intercalador de ICU con fuerza primaria y normalización canónica,
/// más el idioma por defecto que usan `toLowerCase()` en la búsqueda china y
/// en `getTitleMatchResult`. Se construye una vez y se reutiliza.
#[derive(Debug)]
pub struct Matcher {
    collator: collate::JCollator,
    case: CaseLocale,
    rule: BreakRule,
}

impl Matcher {
    /// `StringMatcher.getInstance()` con `locale` (BCP-47) como idioma por
    /// defecto.
    pub fn new(locale: &str) -> Result<Self, Error> {
        Self::with_rule(locale, BreakRule::Default)
    }

    /// `StringMatcherSpace.getInstance()`: solo corta en espacios.
    pub fn new_space_only(locale: &str) -> Result<Self, Error> {
        Self::with_rule(locale, BreakRule::Space)
    }

    fn with_rule(locale: &str, rule: BreakRule) -> Result<Self, Error> {
        let parsed = collate::parse_locale(locale)?;
        // mCollator.setStrength(Collator.PRIMARY);
        // mCollator.setDecomposition(Collator.CANONICAL_DECOMPOSITION);
        // (ICU4X siempre normaliza).
        let collator = collate::new_collator(&parsed, Some(Strength::Primary))?;
        Ok(Self {
            collator,
            case: CaseLocale::new(locale),
            rule,
        })
    }

    /// `String.toLowerCase()` con el idioma de este buscador.
    pub fn lower(&self, s: &[u16]) -> Vec<u16> {
        self.case.to_lower_case(s)
    }

    /// `StringMatcherUtility.matches(query, target, matcher)`: `true` si
    /// `query` es prefijo de una subcadena de `target` que empieza en un
    /// punto de corte. La búsqueda de apps pasa la consulta ya en minúsculas
    /// ([`Matcher::lower`]); el nombre de la app va tal cual.
    pub fn matches(&self, query: &[u16], target: &[u16]) -> bool {
        let query_length = query.len();
        let target_length = target.len();

        if target_length < query_length || query_length == 0 {
            return false;
        }

        if request_simple_fuzzy_search(query) {
            return contains(&self.lower(target), query);
        }

        let mut last_type;
        let mut this_type = UNASSIGNED;
        let mut next_type = get_type(code_point_at(target, 0));

        let end = target_length - query_length;
        for i in 0..=end {
            last_type = this_type;
            this_type = next_type;
            next_type = if i < target_length - 1 {
                get_type(code_point_at(target, i + 1))
            } else {
                UNASSIGNED
            };
            if self.is_break(this_type, last_type, next_type)
                && self.prefix_matches(query, &target[i..i + query_length])
            {
                return true;
            }
        }
        false
    }

    /// `StringMatcherUtility.getListOfBreakpoints(input, matcher)`: índices
    /// (en unidades UTF-16) de la unidad anterior a cada punto de corte. Con
    /// espacios o con dos unidades o menos devuelve la posición de cada
    /// espacio menos uno (puede ser -1).
    pub fn breakpoints(&self, input: &[u16]) -> Vec<i32> {
        let input_length = input.len();
        if input_length <= 2 || input.contains(&SPACE) {
            // when there is a space in the string, return a list where the elements are the
            // position of the spaces - 1. This is to make the logic consistent where breakpoints
            // are placed
            return (0..input_length)
                .filter(|&i| input[i] == SPACE)
                .map(|i| java_int(i) - 1)
                .collect();
        }
        let mut list_of_break_points = Vec::new();
        let mut prev_type;
        let mut this_type = get_type(code_point_at(input, 0));
        let mut next_type = get_type(code_point_at(input, 1));
        for i in 1..input_length {
            prev_type = this_type;
            this_type = next_type;
            next_type = if i < input_length - 1 {
                get_type(code_point_at(input, i + 1))
            } else {
                UNASSIGNED
            };
            if self.is_break(this_type, prev_type, next_type) {
                // breakpoint is at previous
                list_of_break_points.push(java_int(i) - 1);
            }
        }
        list_of_break_points
    }

    /// `StringMatcher.matches(String, String)`: `query` es prefijo de
    /// `target` a fuerza primaria.
    fn prefix_matches(&self, query: &[u16], target: &[u16]) -> bool {
        match collate::compare(&self.collator, query, target) {
            Ordering::Equal => true,
            // The target string can contain a modifier which would make it larger than
            // the query string (even though the length is same). If the query becomes
            // larger after appending a unicode character, it was originally a prefix of
            // the target string and hence should match.
            Ordering::Less => {
                let mut extended = Vec::with_capacity(query.len() + 1);
                extended.extend_from_slice(query);
                extended.push(MAX_UNICODE);
                collate::compare(&self.collator, &extended, target) != Ordering::Less
            }
            Ordering::Greater => false,
        }
    }

    fn is_break(&self, this_type: i32, prev_type: i32, next_type: i32) -> bool {
        match self.rule {
            BreakRule::Default => is_break_default(this_type, prev_type, next_type),
            // The first character or any character after a space is considered as a break point.
            BreakRule::Space => prev_type == UNASSIGNED || prev_type == SPACE_SEPARATOR,
        }
    }
}

/// `StringMatcher.isBreak`.
fn is_break_default(this_type: i32, prev_type: i32, next_type: i32) -> bool {
    match prev_type {
        UNASSIGNED | SPACE_SEPARATOR | LINE_SEPARATOR | PARAGRAPH_SEPARATOR => return true,
        _ => {}
    }
    match this_type {
        UPPERCASE_LETTER => {
            // takes care of the case where there are consistent uppercase letters as well
            // as a special symbol following the capitalize letters for example: LEGO®
            if next_type != UPPERCASE_LETTER
                && next_type != OTHER_SYMBOL
                && next_type != DECIMAL_DIGIT_NUMBER
                && next_type != UNASSIGNED
            {
                return true;
            }
            // Follow through (TITLECASE_LETTER):
            // Break point if previous was not a upper case
            prev_type != UPPERCASE_LETTER
        }
        // Break point if previous was not a upper case
        TITLECASE_LETTER => prev_type != UPPERCASE_LETTER,
        // Break point if previous was not a letter.
        LOWERCASE_LETTER => prev_type > OTHER_LETTER || prev_type <= UNASSIGNED,
        // Break point if previous was not a number
        DECIMAL_DIGIT_NUMBER | LETTER_NUMBER | OTHER_NUMBER => {
            !(prev_type == DECIMAL_DIGIT_NUMBER
                || prev_type == LETTER_NUMBER
                || prev_type == OTHER_NUMBER)
        }
        // Always a break point for a symbol
        MATH_SYMBOL | CURRENCY_SYMBOL | OTHER_PUNCTUATION | DASH_PUNCTUATION => true,
        _ => false,
    }
}

/// `requestSimpleFuzzySearch`: la consulta tiene algún carácter Han.
fn request_simple_fuzzy_search(s: &[u16]) -> bool {
    let mut i = 0;
    while i < s.len() {
        let codepoint = code_point_at(s, i);
        i += char_count(codepoint);
        if is_han(codepoint) {
            //Character.UnicodeScript.HAN: use String.contains to match
            return true;
        }
    }
    false
}

/// `String.contains`: búsqueda de unidades UTF-16.
fn contains(haystack: &[u16], needle: &[u16]) -> bool {
    needle.is_empty() || haystack.windows(needle.len()).any(|w| w == needle)
}

/// Índice como `int` de Java (las cadenas de Java no pasan de `i32::MAX`).
fn java_int(i: usize) -> i32 {
    i32::try_from(i).unwrap_or(i32::MAX)
}
