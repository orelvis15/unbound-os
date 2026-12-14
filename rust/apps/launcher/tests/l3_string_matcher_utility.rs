//! Port de `StringMatcherUtilityTest.java` de Launcher3
//! (`tests/multivalentTests/src/com/android/launcher3/search/StringMatcherUtilityTest.java`,
//! GrapheneOS platform_packages_apps_Launcher3
//! e3be6e904c587478030223d378af71462b85306b, Apache-2.0): mismos casos, mismas
//! expectativas y mismos nombres de prueba. `MATCHER` y `MATCHER_SPACE` usan
//! `en-US`, el idioma por defecto del dispositivo de pruebas.

use unbound_app_launcher::l3::Matcher;

fn utf16(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn matcher() -> Matcher {
    Matcher::new("en-US").expect("MATCHER")
}

fn matcher_space() -> Matcher {
    Matcher::new_space_only("en-US").expect("MATCHER_SPACE")
}

/// `StringMatcherUtility.matches(query, target, matcher)`.
fn matches(query: &str, target: &str, matcher: &Matcher) -> bool {
    matcher.matches(&utf16(query), &utf16(target))
}

/// `StringMatcherUtility.getListOfBreakpoints(input, matcher)`.
fn get_list_of_breakpoints(input: &str, matcher: &Matcher) -> Vec<i32> {
    matcher.breakpoints(&utf16(input))
}

#[test]
fn test_matches() {
    let m = matcher();
    assert!(matches("white", "white cow", &m));
    assert!(matches("white ", "white cow", &m));
    assert!(matches("white c", "white cow", &m));
    assert!(matches("cow", "white cow", &m));
    assert!(matches("cow", "whiteCow", &m));
    assert!(matches("cow", "whiteCOW", &m));
    assert!(matches("cow", "whitecowCOW", &m));
    assert!(matches("cow", "white2cow", &m));

    assert!(!matches("cow", "whitecow", &m));
    assert!(!matches("cow", "whitEcow", &m));

    assert!(matches("cow", "whitecowCow", &m));
    assert!(matches("cow", "whitecow cow", &m));
    assert!(!matches("cow", "whitecowcow", &m));
    assert!(!matches("cow", "whit ecowcow", &m));

    assert!(matches("dog", "cats&dogs", &m));
    assert!(matches("dog", "cats&Dogs", &m));
    assert!(matches("&", "cats&Dogs", &m));

    assert!(matches("43", "2+43", &m));
    assert!(!matches("3", "2+43", &m));

    assert!(matches("q", "Q", &m));
    assert!(matches("q", "  Q", &m));

    // match lower case words
    assert!(matches("e", "elephant", &m));
    assert!(matches("eL", "Elephant", &m));

    assert!(matches("电", "电子邮件", &m));
    assert!(matches("电子", "电子邮件", &m));
    assert!(matches("子", "电子邮件", &m));
    assert!(matches("邮件", "电子邮件", &m));

    assert!(!matches("ba", "Bot", &m));
    assert!(!matches("ba", "bot", &m));
    assert!(!matches("phant", "elephant", &m));
    assert!(!matches("elephants", "elephant", &m));
}

#[test]
fn test_matches_vn() {
    let m = matcher();
    assert!(matches("다", "다운로드", &m));
    assert!(matches("드", "드라이브", &m));
    assert!(matches("ㄷ", "다운로드 드라이브", &m));
    assert!(matches("ㄷ", "운로 드라이브", &m));
    assert!(matches("åbç", "abc", &m));
    assert!(matches("ål", "Alpha", &m));

    assert!(!matches("ㄷㄷ", "다운로드 드라이브", &m));
    assert!(!matches("ㄷ", "로드라이브", &m));
    assert!(!matches("åç", "abc", &m));
}

#[test]
fn test_matches_with_space_break_only() {
    let m = matcher_space();
    assert!(matches("white", "white cow", &m));
    assert!(matches("white ", "white cow", &m));
    assert!(matches("white c", "white cow", &m));
    assert!(matches("cow", "white cow", &m));
    assert!(matches("cow", "whitecow cow", &m));

    assert!(!matches("cow", "whiteCow", &m));
    assert!(!matches("cow", "whiteCOW", &m));
    assert!(!matches("cow", "whitecowCOW", &m));
    assert!(!matches("cow", "white2cow", &m));
    assert!(!matches("cow", "whitecow", &m));
    assert!(!matches("cow", "whitEcow", &m));
    assert!(!matches("cow", "whitecowCow", &m));
    assert!(!matches("cow", "whitecowcow", &m));
    assert!(!matches("cow", "whit ecowcow", &m));

    assert!(!matches("dog", "cats&dogs", &m));
    assert!(!matches("dog", "cats&Dogs", &m));
    assert!(!matches("&", "cats&Dogs", &m));

    assert!(!matches("43", "2+43", &m));
    assert!(!matches("3", "2+43", &m));

    assert!(matches("q", "Q", &m));
    assert!(matches("q", "  Q", &m));

    // match lower case words
    assert!(matches("e", "elephant", &m));
    assert!(matches("eL", "Elephant", &m));

    assert!(matches("电", "电子邮件", &m));
    assert!(matches("电子", "电子邮件", &m));
    assert!(matches("子", "电子邮件", &m));
    assert!(matches("邮件", "电子邮件", &m));

    assert!(!matches("ba", "Bot", &m));
    assert!(!matches("ba", "bot", &m));
    assert!(!matches("phant", "elephant", &m));
    assert!(!matches("elephants", "elephant", &m));
}

#[test]
fn test_string_with_proper_breaks() {
    let m = matcher();
    let wrap = |v: &[i32]| v.to_vec();

    // empty string
    assert_eq!(wrap(&[]), get_list_of_breakpoints("", &m));

    // should be "D Dz" that's why breakpoint is at 0
    assert_eq!(wrap(&[0]), get_list_of_breakpoints("DDz", &m));

    // test all caps and all lower-case
    assert_eq!(wrap(&[]), get_list_of_breakpoints("SNKRS", &m));
    assert_eq!(wrap(&[]), get_list_of_breakpoints("flutterappflorafy", &m));
    assert_eq!(wrap(&[]), get_list_of_breakpoints("LEGO®", &m));

    // test camel case
    // breakpoint at 9 to be "flutterapp Florafy"
    assert_eq!(wrap(&[9]), get_list_of_breakpoints("flutterappFlorafy", &m));
    // breakpoint at 4 to be "Metro Zone"
    assert_eq!(wrap(&[4]), get_list_of_breakpoints("MetroZone", &m));
    // breakpoint at 4,5 to be "metro X Zone"
    assert_eq!(wrap(&[4, 5]), get_list_of_breakpoints("metroXZone", &m));
    // breakpoint at 0 to be "G Pay"
    assert_eq!(wrap(&[0]), get_list_of_breakpoints("GPay", &m));
    // breakpoint at 4 to be "Whats App"
    assert_eq!(wrap(&[4]), get_list_of_breakpoints("WhatsApp", &m));
    // breakpoint at 2 to be "aaa A"
    assert_eq!(wrap(&[2]), get_list_of_breakpoints("aaaA", &m));
    // breakpoint at 4,12,16 to be "Other Launcher Test App"
    assert_eq!(
        wrap(&[4, 12, 16]),
        get_list_of_breakpoints("OtherLauncherTestApp", &m)
    );

    // test with TITLECASE_LETTER
    // should be "Dǲ" that's why there are no break points
    assert_eq!(wrap(&[]), get_list_of_breakpoints("Dǲ", &m));
    // breakpoint at 0 to be "D Dǅ"
    assert_eq!(wrap(&[0]), get_list_of_breakpoints("DDǅ", &m));
    // breakpoint at 0 because there is a space to be "ǅ DD"
    assert_eq!(wrap(&[0]), get_list_of_breakpoints("ǅ DD", &m));
    // breakpoint at 1 to be "Dw ǲ"
    assert_eq!(wrap(&[1]), get_list_of_breakpoints("Dwǲ", &m));
    // breakpoint at 0,2 to be "Dw ǲ"
    assert_eq!(wrap(&[0, 2]), get_list_of_breakpoints("wDwǲ", &m));
    // breakpoint at 1,3 to be "ᾋw Dw ǲ"
    assert_eq!(wrap(&[1, 3]), get_list_of_breakpoints("ᾋwDwǲ", &m));
    // breakpoint at 0,2,4 to be "ᾋ ᾋw Dw ǲ"
    assert_eq!(wrap(&[0, 2, 4]), get_list_of_breakpoints("ᾋᾋwDwǲ", &m));
    // breakpoint at 0,2,4 to be "ᾋ ᾋw Dw ǲ®"
    assert_eq!(wrap(&[0, 2, 4]), get_list_of_breakpoints("ᾋᾋwDwǲ®", &m));

    // test with numbers and symbols
    // breakpoint at 3,11 to be "Test Activity 13"
    assert_eq!(
        wrap(&[3, 11]),
        get_list_of_breakpoints("TestActivity13", &m)
    );
    // breakpoint at 3, 4, 12, 13 as the breakpoints are at the dashes
    assert_eq!(
        wrap(&[3, 4, 12, 13]),
        get_list_of_breakpoints("Test-Activity-12", &m)
    );
    // breakpoint at 1 to be "AA 2"
    assert_eq!(wrap(&[1]), get_list_of_breakpoints("AA2", &m));
    // breakpoint at 1 to be "AAA 2"
    assert_eq!(wrap(&[2]), get_list_of_breakpoints("AAA2", &m));
    // breakpoint at 1 to be "ab 2"
    assert_eq!(wrap(&[1]), get_list_of_breakpoints("ab2", &m));
    // breakpoint at 1,2 to be "el 3 suhwee"
    assert_eq!(wrap(&[1, 2]), get_list_of_breakpoints("el3suhwee", &m));
    // breakpoint at 0,1 as the breakpoints are at '-'
    assert_eq!(wrap(&[0, 1]), get_list_of_breakpoints("t-mobile", &m));
    assert_eq!(wrap(&[0, 1]), get_list_of_breakpoints("t-Mobile", &m));
    // breakpoint at 0,1,2 as the breakpoints are at '-'
    assert_eq!(wrap(&[0, 1, 2]), get_list_of_breakpoints("t--Mobile", &m));
    // breakpoint at 1,2,3 as the breakpoints are at '-'
    assert_eq!(wrap(&[1, 2, 3]), get_list_of_breakpoints("tr--Mobile", &m));
    // breakpoint at 3,4 as the breakpoints are at '.'
    assert_eq!(wrap(&[3, 4]), get_list_of_breakpoints("Agar.io", &m));
    assert_eq!(wrap(&[3, 4]), get_list_of_breakpoints("Hole.Io", &m));

    // breakpoint at 0 to be "µ Torrent®"
    assert_eq!(wrap(&[0]), get_list_of_breakpoints("µTorrent®", &m));
    // breakpoint at 4 to be "LEGO® Builder"
    assert_eq!(wrap(&[4]), get_list_of_breakpoints("LEGO®Builder", &m));
    // breakpoint at 4 to be "LEGO® builder"
    assert_eq!(wrap(&[4]), get_list_of_breakpoints("LEGO®builder", &m));
    // breakpoint at 4 to be "lego® builder"
    assert_eq!(wrap(&[4]), get_list_of_breakpoints("lego®builder", &m));

    // test string with spaces - where the breakpoints are right before where the spaces are at
    assert_eq!(wrap(&[3, 8]), get_list_of_breakpoints("HEAD BALL 2", &m));
    assert_eq!(
        wrap(&[2, 8]),
        get_list_of_breakpoints("OFL Agent Application", &m)
    );
    assert_eq!(wrap(&[0, 2]), get_list_of_breakpoints("D D z", &m));
    assert_eq!(wrap(&[6]), get_list_of_breakpoints("Battery Stats", &m));
    assert_eq!(
        wrap(&[5, 9, 15]),
        get_list_of_breakpoints("System UWB Field Test", &m)
    );
}
