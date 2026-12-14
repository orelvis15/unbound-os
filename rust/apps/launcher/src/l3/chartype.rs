//! Propiedades de carácter de `java.lang.Character` tal como las da Android.
//!
//! En Android (libcore, `ojluni/.../java/lang/Character.java` y su parte
//! nativa) estas funciones delegan en ICU4C:
//!
//! - `Character.getType(int)`: `u_charType`, sumando 1 a los valores mayores
//!   que `FORMAT` (16), porque Java no usa el 17 y empieza `PRIVATE_USE` en 18.
//! - `Character.isLetterOrDigit(int)`: `u_isalnum`, categorías L* y Nd.
//! - `Character.isLowerCase/isUpperCase/isTitleCase(char)`: `u_islower`,
//!   `u_isupper` y `u_istitle`, solo las categorías Ll, Lu y Lt (sin las
//!   propiedades Other_Lowercase/Other_Uppercase de la JVM de Oracle).
//! - `Character.UnicodeScript.of(int)`: `UNKNOWN` si `getType` es
//!   `UNASSIGNED`; si no, la propiedad Script (no Script_Extensions).
//!
//! El oráculo (`tests/reference/launcher-oracle`, modo `probe`) compara estas
//! funciones con el dispositivo para todos los puntos de código. Aquí los datos
//! son los de ICU4X (`icu_properties`), así que los caracteres añadidos a
//! Unicode después de la versión del ICU del dispositivo difieren por datos,
//! no por lógica.
//!
//! Los puntos de código son `u32` porque Java los trata como `int`: un
//! sustituto suelto (U+D800..U+DFFF) es un punto de código válido para estas
//! funciones y su tipo es `SURROGATE`.

use icu_properties::CodePointMapData;
use icu_properties::props::{GeneralCategory, Script};

/// `Character.UNASSIGNED`.
pub const UNASSIGNED: i32 = 0;
/// `Character.UPPERCASE_LETTER`.
pub const UPPERCASE_LETTER: i32 = 1;
/// `Character.LOWERCASE_LETTER`.
pub const LOWERCASE_LETTER: i32 = 2;
/// `Character.TITLECASE_LETTER`.
pub const TITLECASE_LETTER: i32 = 3;
/// `Character.MODIFIER_LETTER`.
pub const MODIFIER_LETTER: i32 = 4;
/// `Character.OTHER_LETTER`.
pub const OTHER_LETTER: i32 = 5;
/// `Character.NON_SPACING_MARK`.
pub const NON_SPACING_MARK: i32 = 6;
/// `Character.ENCLOSING_MARK`.
pub const ENCLOSING_MARK: i32 = 7;
/// `Character.COMBINING_SPACING_MARK`.
pub const COMBINING_SPACING_MARK: i32 = 8;
/// `Character.DECIMAL_DIGIT_NUMBER`.
pub const DECIMAL_DIGIT_NUMBER: i32 = 9;
/// `Character.LETTER_NUMBER`.
pub const LETTER_NUMBER: i32 = 10;
/// `Character.OTHER_NUMBER`.
pub const OTHER_NUMBER: i32 = 11;
/// `Character.SPACE_SEPARATOR`.
pub const SPACE_SEPARATOR: i32 = 12;
/// `Character.LINE_SEPARATOR`.
pub const LINE_SEPARATOR: i32 = 13;
/// `Character.PARAGRAPH_SEPARATOR`.
pub const PARAGRAPH_SEPARATOR: i32 = 14;
/// `Character.CONTROL`.
pub const CONTROL: i32 = 15;
/// `Character.FORMAT`.
pub const FORMAT: i32 = 16;
/// `Character.PRIVATE_USE` (Java no asigna el 17).
pub const PRIVATE_USE: i32 = 18;
/// `Character.SURROGATE`.
pub const SURROGATE: i32 = 19;
/// `Character.DASH_PUNCTUATION`.
pub const DASH_PUNCTUATION: i32 = 20;
/// `Character.START_PUNCTUATION`.
pub const START_PUNCTUATION: i32 = 21;
/// `Character.END_PUNCTUATION`.
pub const END_PUNCTUATION: i32 = 22;
/// `Character.CONNECTOR_PUNCTUATION`.
pub const CONNECTOR_PUNCTUATION: i32 = 23;
/// `Character.OTHER_PUNCTUATION`.
pub const OTHER_PUNCTUATION: i32 = 24;
/// `Character.MATH_SYMBOL`.
pub const MATH_SYMBOL: i32 = 25;
/// `Character.CURRENCY_SYMBOL`.
pub const CURRENCY_SYMBOL: i32 = 26;
/// `Character.MODIFIER_SYMBOL`.
pub const MODIFIER_SYMBOL: i32 = 27;
/// `Character.OTHER_SYMBOL`.
pub const OTHER_SYMBOL: i32 = 28;
/// `Character.INITIAL_QUOTE_PUNCTUATION`.
pub const INITIAL_QUOTE_PUNCTUATION: i32 = 29;
/// `Character.FINAL_QUOTE_PUNCTUATION`.
pub const FINAL_QUOTE_PUNCTUATION: i32 = 30;

fn general_category(cp: u32) -> GeneralCategory {
    CodePointMapData::<GeneralCategory>::new().get32(cp)
}

/// `Character.getType(int)`. Fuera de 0..=0x10FFFF devuelve `UNASSIGNED`,
/// como `u_charType`.
pub fn get_type(cp: u32) -> i32 {
    match general_category(cp) {
        GeneralCategory::Unassigned => UNASSIGNED,
        GeneralCategory::UppercaseLetter => UPPERCASE_LETTER,
        GeneralCategory::LowercaseLetter => LOWERCASE_LETTER,
        GeneralCategory::TitlecaseLetter => TITLECASE_LETTER,
        GeneralCategory::ModifierLetter => MODIFIER_LETTER,
        GeneralCategory::OtherLetter => OTHER_LETTER,
        GeneralCategory::NonspacingMark => NON_SPACING_MARK,
        GeneralCategory::EnclosingMark => ENCLOSING_MARK,
        GeneralCategory::SpacingMark => COMBINING_SPACING_MARK,
        GeneralCategory::DecimalNumber => DECIMAL_DIGIT_NUMBER,
        GeneralCategory::LetterNumber => LETTER_NUMBER,
        GeneralCategory::OtherNumber => OTHER_NUMBER,
        GeneralCategory::SpaceSeparator => SPACE_SEPARATOR,
        GeneralCategory::LineSeparator => LINE_SEPARATOR,
        GeneralCategory::ParagraphSeparator => PARAGRAPH_SEPARATOR,
        GeneralCategory::Control => CONTROL,
        GeneralCategory::Format => FORMAT,
        GeneralCategory::PrivateUse => PRIVATE_USE,
        GeneralCategory::Surrogate => SURROGATE,
        GeneralCategory::DashPunctuation => DASH_PUNCTUATION,
        GeneralCategory::OpenPunctuation => START_PUNCTUATION,
        GeneralCategory::ClosePunctuation => END_PUNCTUATION,
        GeneralCategory::ConnectorPunctuation => CONNECTOR_PUNCTUATION,
        GeneralCategory::OtherPunctuation => OTHER_PUNCTUATION,
        GeneralCategory::MathSymbol => MATH_SYMBOL,
        GeneralCategory::CurrencySymbol => CURRENCY_SYMBOL,
        GeneralCategory::ModifierSymbol => MODIFIER_SYMBOL,
        GeneralCategory::OtherSymbol => OTHER_SYMBOL,
        GeneralCategory::InitialPunctuation => INITIAL_QUOTE_PUNCTUATION,
        GeneralCategory::FinalPunctuation => FINAL_QUOTE_PUNCTUATION,
    }
}

/// `Character.isLetterOrDigit(int)`: categorías Lu, Ll, Lt, Lm, Lo y Nd.
pub fn is_letter_or_digit(cp: u32) -> bool {
    matches!(
        get_type(cp),
        UPPERCASE_LETTER
            | LOWERCASE_LETTER
            | TITLECASE_LETTER
            | MODIFIER_LETTER
            | OTHER_LETTER
            | DECIMAL_DIGIT_NUMBER
    )
}

/// `Character.isLowerCase(char)` en Android: categoría Ll.
pub fn is_lower_case(c: u16) -> bool {
    get_type(u32::from(c)) == LOWERCASE_LETTER
}

/// `Character.isUpperCase(char)` en Android: categoría Lu.
pub fn is_upper_case(c: u16) -> bool {
    get_type(u32::from(c)) == UPPERCASE_LETTER
}

/// `Character.isTitleCase(char)` en Android: categoría Lt.
pub fn is_title_case(c: u16) -> bool {
    get_type(u32::from(c)) == TITLECASE_LETTER
}

/// `Character.UnicodeScript.of(cp) == HAN` en Android.
pub fn is_han(cp: u32) -> bool {
    get_type(cp) != UNASSIGNED && CodePointMapData::<Script>::new().get32(cp) == Script::Han
}

/// `Character.codePointAt(CharSequence, int)`: el par sustituto completo si
/// `s[i]` es alto y `s[i + 1]` bajo; si no, la unidad `s[i]` tal cual (también
/// un sustituto suelto). `i` debe ser un índice válido.
pub fn code_point_at(s: &[u16], i: usize) -> u32 {
    let hi = s[i];
    if is_high_surrogate(hi)
        && let Some(&lo) = s.get(i + 1)
        && is_low_surrogate(lo)
    {
        return 0x10000 + ((u32::from(hi) - 0xD800) << 10) + (u32::from(lo) - 0xDC00);
    }
    u32::from(hi)
}

/// `Character.charCount(int)`.
pub fn char_count(cp: u32) -> usize {
    if cp >= 0x10000 { 2 } else { 1 }
}

/// `Character.isHighSurrogate(char)`.
pub fn is_high_surrogate(c: u16) -> bool {
    (0xD800..=0xDBFF).contains(&c)
}

/// `Character.isLowSurrogate(char)`.
pub fn is_low_surrogate(c: u16) -> bool {
    (0xDC00..=0xDFFF).contains(&c)
}
