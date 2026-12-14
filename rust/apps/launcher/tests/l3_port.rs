//! Pruebas del port de Launcher3 (`src/l3`) más allá de la batería original:
//! semántica de `String` de Java (UTF-16, sustitutos sueltos), tipos de
//! `Character.getType`, `toLowerCase` de Android, el truco `query + '￿'`,
//! `LabelComparator`, `AppInfoComparator` y la búsqueda. Las expectativas
//! marcadas «(dispositivo)» son salidas del Java original en Android 15
//! (oráculo de `tests/reference/launcher-oracle`).

use core::cmp::Ordering;

use unbound_app_launcher::l3::character::{
    DECIMAL_DIGIT_NUMBER, FORMAT, INITIAL_QUOTE_PUNCTUATION, LOWERCASE_LETTER, OTHER_SYMBOL,
    PRIVATE_USE, SURROGATE, UNASSIGNED, UPPERCASE_LETTER,
};
use unbound_app_launcher::l3::{
    AppKey, MAX_RESULTS_COUNT, Matcher, ProfileKind, ProfileState, SearchItem, Sorter,
    code_point_at, get_type, is_han, is_letter_or_digit, is_searchable, lower, search,
};

fn utf16(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

// ------------------------------------------------------------ Character

#[test]
fn get_type_uses_java_numbering() {
    assert_eq!(get_type(u32::from('A')), UPPERCASE_LETTER);
    assert_eq!(get_type(u32::from('a')), LOWERCASE_LETTER);
    assert_eq!(get_type(u32::from('7')), DECIMAL_DIGIT_NUMBER);
    assert_eq!(get_type(0x00AE), OTHER_SYMBOL); // ®
    assert_eq!(get_type(0x200D), FORMAT); // ZWJ
    assert_eq!(get_type(0xE000), PRIVATE_USE);
    assert_eq!(PRIVATE_USE, 18, "Java no usa el 17");
    assert_eq!(get_type(0xD83D), SURROGATE);
    assert_eq!(get_type(0xDE00), SURROGATE);
    assert_eq!(get_type(0x00AB), INITIAL_QUOTE_PUNCTUATION); // «
    assert_eq!(get_type(0x0378), UNASSIGNED);
    assert_eq!(get_type(0x110000), UNASSIGNED);
}

#[test]
fn code_point_at_follows_java() {
    let s = utf16("a😀");
    assert_eq!(code_point_at(&s, 1), 0x1F600);
    // En el sustituto bajo de un par, Java devuelve el sustituto suelto.
    assert_eq!(code_point_at(&s, 2), 0xDE00);
    // Sustituto alto al final: suelto.
    assert_eq!(code_point_at(&[0x61, 0xD83D], 1), 0xD83D);
}

#[test]
fn letter_or_digit_and_han() {
    assert!(is_letter_or_digit(u32::from('ß')));
    assert!(is_letter_or_digit(0x0663)); // ٣
    assert!(!is_letter_or_digit(0x2160)); // Ⅰ es Nl, no letra
    assert!(!is_letter_or_digit(0xD83D));
    assert!(is_han(0x7535)); // 电
    assert!(is_han(0x3005)); // 々
    assert!(!is_han(0x3042)); // あ
    assert!(!is_han(0x0378));
}

// -------------------------------------------------------- toLowerCase

fn lower_str(s: &str, locale: &str) -> String {
    String::from_utf16(&lower(&utf16(s), locale)).expect("UTF-16 válido")
}

#[test]
fn lower_final_sigma_android_heuristic() {
    // (dispositivo) CaseMapper.isFinalSigma solo mira la unidad anterior y la
    // siguiente: el apóstrofo no se salta como en la regla de Unicode.
    assert_eq!(lower_str("ΑΣ'Β", "en-US"), "ας'β");
    assert_eq!(lower_str("ΑΣ", "en-US"), "ας");
    assert_eq!(lower_str("Σ", "en-US"), "σ");
    assert_eq!(lower_str("ΑΣ Β", "en-US"), "ας β");
    assert_eq!(lower_str("ΑΣǅ", "en-US"), "ασǆ");
    // (dispositivo) ª no es Ll en Android, así que Σ no es final.
    assert_eq!(lower_str("ªΣ", "en-US"), "ªσ");
    assert_eq!(lower_str("ǅΣ", "en-US"), "ǆς");
}

#[test]
fn lower_punts_to_icu() {
    // (dispositivo) Un sustituto alto manda toda la cadena a ICU.
    assert_eq!(lower_str("ΑΣ😀", "en-US"), "ας😀");
    // En ICU el apóstrofo es ignorable y Β sigue: Σ no es final.
    assert_eq!(lower_str("ΑΣ'Β😀", "en-US"), "ασ'β😀");
    // (dispositivo) İ fuera de tr/az: i + U+0307.
    assert_eq!(lower_str("İstanbul", "en-US"), "i\u{307}stanbul");
    assert_eq!(lower_str("Iİıi", "es-ES"), "ii\u{307}ıi");
}

#[test]
fn lower_turkish_and_lithuanian() {
    assert_eq!(lower_str("ISPARTA İZMİR", "tr-TR"), "ısparta izmir");
    assert_eq!(lower_str("I\u{307}", "tr-TR"), "i");
    assert_eq!(lower_str("ISPARTA", "az"), "ısparta");
    assert_eq!(lower_str("Ì", "lt-LT"), "i\u{307}\u{300}");
    assert_eq!(lower_str("J\u{301}", "lt-LT"), "j\u{307}\u{301}");
    assert_eq!(lower_str("Ì", "en-US"), "ì");
}

#[test]
fn lower_keeps_lone_surrogates() {
    assert_eq!(lower(&[0x41, 0xDE00], "en-US"), vec![0x61, 0xDE00]);
    assert_eq!(lower(&[0x03A3, 0xD83D], "en-US"), vec![0x03C3, 0xD83D]);
    assert_eq!(lower(&[0xD83D, 0x0049], "tr-TR"), vec![0xD83D, 0x0131]);
}

// ------------------------------------------------------------ Matcher

#[test]
fn max_unicode_sorts_last_at_primary() {
    // StringMatcher añade U+FFFF a la consulta para aceptar un destino que solo
    // tiene más pesos al final: U+FFFF debe tener el peso primario máximo.
    let sorter = Sorter::new("und").unwrap();
    for other in [
        "z",
        "\u{FFFD}",
        "\u{FFFE}",
        "\u{E000}",
        "\u{10FFFD}",
        "\u{40000}",
        "電",
        "𠀀",
        "😀",
        "\u{D7FF}",
    ] {
        assert_eq!(
            sorter.compare_labels(&utf16("\u{FFFF}"), &utf16(other)),
            Ordering::Greater,
            "U+FFFF frente a {:?}",
            other
        );
    }
    let m = Matcher::new("en-US").unwrap();
    // æ es «ae» en el nivel primario: «a» es prefijo de la subcadena «æ».
    assert!(m.matches(&utf16("a"), &utf16("æble")));
    assert!(m.matches(&utf16("é"), &utf16("Elephant")));
}

#[test]
fn lone_surrogates_compare_lexically() {
    let m = Matcher::new("en-US").unwrap();
    // ICU4X por sí solo trataría ambos como U+FFFD y serían iguales.
    assert!(!m.matches(&[0xD83D], &[0xD83E]));
    assert!(m.matches(&[0xD83D], &[0xD83D, 0x41]));
    assert!(!m.matches(&[0xFFFD], &[0xD83D]));
    let s = Sorter::new("en-US").unwrap();
    assert_eq!(s.compare_labels(&[0xD83D], &[0xD83E]), Ordering::Less);
    assert_eq!(s.compare_labels(&[0xDE00], &[0xD83D]), Ordering::Greater);
    assert_eq!(s.compare_labels(&[0xD83D], &[0xFFFD]), Ordering::Less);
    assert_eq!(s.compare_labels(&[0xD83D], &[0xE000]), Ordering::Less);
    assert_eq!(
        s.compare_labels(&[0xD83D], &utf16("\u{40000}")),
        Ordering::Less
    );
    assert_eq!(
        s.compare_labels(&[0xD83D], &utf16("\u{D7FE}")),
        Ordering::Greater
    );
}

#[test]
fn substring_cuts_surrogate_pairs() {
    let m = Matcher::new("en-US").unwrap();
    assert!(m.matches(&utf16("😀"), &utf16("😀 Smile")));
    assert!(m.matches(&utf16("smile"), &utf16("😀 Smile")));
    assert!(!m.matches(&utf16("x"), &utf16("😀")));
    // (dispositivo) Tras el emoji, `codePointAt` en el sustituto bajo da
    // SURROGATE (19 > OTHER_LETTER), así que «b» abre palabra.
    assert_eq!(m.breakpoints(&utf16("a😀b")), vec![2]);
}

#[test]
fn han_query_uses_contains() {
    let m = Matcher::new("zh-CN").unwrap();
    assert!(m.matches(&utf16("信"), &utf16("微信WeChat")));
    // La subcadena se busca en el destino pasado a minúsculas.
    assert!(m.matches(&utf16("信we"), &utf16("微信WeChat")));
    assert!(!m.matches(&utf16("信WE"), &utf16("微信WeChat")));
}

#[test]
fn locale_tailoring_changes_primary_equality() {
    let utf = |s: &str| utf16(s);
    let es = Matcher::new("es-ES").unwrap();
    let en = Matcher::new("en-US").unwrap();
    assert!(en.matches(&utf("n"), &utf("Ñu")));
    assert!(!es.matches(&utf("n"), &utf("Ñu")));
    let tr = Matcher::new("tr-TR").unwrap();
    assert!(en.matches(&utf("i"), &utf("Işık")));
    assert!(!tr.matches(&utf("i"), &utf("Işık")));
    assert!(tr.matches(&utf("ı"), &utf("Işık")));
}

#[test]
fn invalid_locale_is_an_error() {
    assert!(Matcher::new("not a locale!").is_err());
    assert!(Sorter::new("").is_err());
    assert!(Sorter::new("es_ES").is_ok());
}

// -------------------------------------------------------------- Sorter

#[test]
fn label_comparator_letters_first() {
    let s = Sorter::new("en-US").unwrap();
    assert_eq!(
        s.compare_labels(&utf16("zebra"), &utf16("#tag")),
        Ordering::Less
    );
    assert_eq!(
        s.compare_labels(&utf16("😀 Smile"), &utf16("Apple")),
        Ordering::Greater
    );
    assert_eq!(
        s.compare_labels(&utf16("7-Eleven"), &utf16("Apple")),
        Ordering::Less
    );
    assert_eq!(s.compare_labels(&utf16(""), &utf16("a")), Ordering::Greater);
    assert_eq!(s.compare_labels(&utf16(""), &utf16("")), Ordering::Equal);
    // Terciaria: mayúsculas distintas, mismo nombre precompuesto o no.
    assert_ne!(
        s.compare_labels(&utf16("Maps"), &utf16("maps")),
        Ordering::Equal
    );
    assert_eq!(
        s.compare_labels(&utf16("é"), &utf16("e\u{301}")),
        Ordering::Equal
    );
}

#[test]
fn label_comparator_without_normalization() {
    // (dispositivo) Sin normalización, ICU no reordena las marcas: a+¨+̣ y
    // a+̣+¨ no son iguales en en-US; en vi (normalización activada) sí.
    let en = Sorter::new("en-US").unwrap();
    assert!(!en.normalizes());
    let a = utf16("a\u{308}\u{323}");
    let b = utf16("a\u{323}\u{308}");
    assert_eq!(en.compare_labels(&a, &b), Ordering::Less);
    assert_eq!(
        en.compare_labels(&utf16("ä\u{323}"), &utf16("ạ\u{308}")),
        Ordering::Less
    );
    let vi = Sorter::new("vi").unwrap();
    assert!(vi.normalizes());
    assert_eq!(vi.compare_labels(&a, &b), Ordering::Equal);
}

#[test]
fn app_comparator_chain() {
    let s = Sorter::new("es-ES").unwrap();
    let nu = AppKey::new("Ñu", "com.example.nu", "Main", 0, true);
    let nube = AppKey::new("Nube", "com.example.nube", "Main", 0, true);
    assert_eq!(s.compare(&nube, &nu), Ordering::Less);

    // Mismo nombre: decide el componente (String.compareTo, unidad a unidad).
    let a = AppKey::new("Maps", "com.b", "Z", 0, true);
    let b = AppKey::new("Maps", "com.b", "a", 0, true);
    assert_eq!(s.compare(&a, &b), Ordering::Less, "'Z' < 'a' en UTF-16");
    let c = AppKey::new("Maps", "com.B", "a", 0, true);
    assert_eq!(s.compare(&c, &a), Ordering::Less);

    // Mismo componente: primero el usuario propio, después por número de serie.
    let own = AppKey::new("Maps", "com.b", "a", 0, true);
    let work = AppKey::new("Maps", "com.b", "a", 10, false);
    let work150 = AppKey::new("Maps", "com.b", "a", 150, false);
    assert_eq!(s.compare(&own, &work), Ordering::Less);
    assert_eq!(s.compare(&work, &own), Ordering::Greater);
    assert_eq!(s.compare(&work, &work150), Ordering::Less);
    // Como en Java: el propio devuelve -1 aunque el otro sea idéntico.
    assert_eq!(s.compare(&own, &own.clone()), Ordering::Less);

    let mut apps = vec![
        work150.clone(),
        own.clone(),
        work.clone(),
        nu.clone(),
        nube.clone(),
    ];
    s.sort(&mut apps);
    assert_eq!(apps, vec![own, work, work150, nube, nu]);
}

// -------------------------------------------------------------- search

fn item<'a>(app: &'a AppKey, profile: ProfileState) -> SearchItem<'a> {
    SearchItem {
        title: &app.label,
        package: &app.package,
        profile,
    }
}

#[test]
fn search_limits_and_filters() {
    let m = Matcher::new("en-US").unwrap();
    let main = ProfileState::default();
    let apps: Vec<AppKey> = (0..8)
        .map(|i| AppKey::new(&format!("Game {i}"), &format!("com.g{i}"), "M", 0, true))
        .collect();
    let found = search(&m, apps.iter().map(|a| item(a, main)), &utf16("GAME"));
    assert_eq!(found.len(), MAX_RESULTS_COUNT);
    assert_eq!(found, vec![0, 1, 2, 3, 4]);

    let ps = AppKey::new("Private", "com.android.privatespace", "E", 0, true);
    let work = AppKey::new("Private notes", "com.notes", "N", 10, false);
    let unlocked = ProfileState {
        kind: ProfileKind::Work,
        unlocked: true,
        quiet_mode: false,
    };
    let quiet = ProfileState {
        quiet_mode: true,
        ..unlocked
    };
    let locked = ProfileState {
        unlocked: false,
        ..unlocked
    };
    assert!(!is_searchable(&ps.package, main));
    assert!(is_searchable(&work.package, unlocked));
    assert!(!is_searchable(&work.package, quiet));
    assert!(!is_searchable(&work.package, locked));
    let other = ProfileState {
        kind: ProfileKind::Other,
        unlocked: false,
        quiet_mode: true,
    };
    assert!(
        is_searchable(&work.package, other),
        "solo trabajo y privado se filtran"
    );

    let list = [item(&ps, main), item(&work, quiet), item(&work, unlocked)];
    assert_eq!(search(&m, list, &utf16("priv")), vec![2]);
}

#[test]
fn search_lowercases_with_locale() {
    // En tr, «I» pasa a «ı», que no es «i» en la intercalación turca.
    let tr = Matcher::new("tr-TR").unwrap();
    let en = Matcher::new("en-US").unwrap();
    let apps = [AppKey::new("instagram", "com.i", "M", 0, true)];
    let items = || apps.iter().map(|a| item(a, ProfileState::default()));
    assert_eq!(search(&en, items(), &utf16("INSTA")), vec![0]);
    assert_eq!(search(&tr, items(), &utf16("INSTA")), Vec::<usize>::new());
    assert_eq!(search(&tr, items(), &utf16("İNSTA")), vec![0]);
}
