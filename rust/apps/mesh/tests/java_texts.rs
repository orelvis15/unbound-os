//! Los textos de las pantallas Java de la malla (`MeshActivity` y
//! `ConversationActivity`, sustituidas por estas) siguen en el código, uno a
//! uno: `tests/golden/java-strings.xml` es una copia fija de su `strings.xml`.

/// Textos de la app Java que no están en el código de esta, con el motivo.
const NOT_SHOWN: &[(&str, &str)] = &[
    ("bluetooth_off", "la app Java tampoco lo mostraba"),
    ("notif_channel", "notificación de MeshService (Java)"),
    ("notif_title", "notificación de MeshService (Java)"),
    ("notif_text", "notificación de MeshService (Java)"),
    ("on", "notificación de MeshService (Java)"),
    ("off", "notificación de MeshService (Java)"),
];
const MIN_STRINGS: usize = 55;

use std::fs;
use std::path::Path;

/// `<string name="…">…</string>` del XML de recursos, en orden.
fn strings(xml: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(i) = rest.find("<string name=\"") {
        rest = &rest[i + "<string name=\"".len()..];
        let name = &rest[..rest.find('"').expect("nombre sin cerrar")];
        let open = rest.find('>').expect("etiqueta sin cerrar");
        let close = rest.find("</string>").expect("texto sin cerrar");
        out.push((name.to_string(), rest[open + 1..close].to_string()));
        rest = &rest[close..];
    }
    out
}

/// Trozos literales de un texto de Android, sin los huecos `%1$s` y `%2$d`.
fn literal_parts(value: &str) -> Vec<String> {
    let mut parts = vec![String::new()];
    let mut chars = value.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '%' {
            let mut hole = String::new();
            while let Some(d) = chars
                .peek()
                .copied()
                .filter(|d| d.is_ascii_digit() || *d == '$')
            {
                hole.push(d);
                chars.next();
            }
            if hole.ends_with('$') && matches!(chars.peek(), Some('s' | 'd')) {
                chars.next();
                parts.push(String::new());
                continue;
            }
            parts.last_mut().unwrap().push('%');
            parts.last_mut().unwrap().push_str(&hole);
            continue;
        }
        parts.last_mut().unwrap().push(c);
    }
    parts
}

/// El código de la app sin sus módulos de pruebas: un texto que solo aparece
/// en una prueba no cuenta.
fn app_source() -> String {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files: Vec<_> = fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    files.sort();
    let mut all = String::new();
    for f in files {
        if f.extension().and_then(|e| e.to_str()) != Some("rs")
            || f.file_name().unwrap() == "tests.rs"
        {
            continue;
        }
        let s = fs::read_to_string(&f).unwrap();
        all.push_str(s.split("#[cfg(test)]").next().unwrap());
    }
    all
}

#[test]
fn java_texts_are_in_the_app() {
    let golden = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/java-strings.xml");
    let all = strings(&fs::read_to_string(golden).unwrap());
    assert!(
        all.len() >= MIN_STRINGS,
        "{} textos en la referencia",
        all.len()
    );
    let src = app_source();
    let mut missing = Vec::new();
    for (name, value) in &all {
        if NOT_SHOWN.iter().any(|(n, _)| n == name) {
            continue;
        }
        let parts = literal_parts(value);
        let found = if parts.len() == 1 && value.chars().count() < 3 {
            // Un texto corto completo solo cuenta como literal entero.
            src.contains(&format!("\"{value}\""))
        } else {
            parts
                .iter()
                .filter(|p| p.trim().chars().count() >= 3)
                .all(|p| src.contains(p.as_str()))
        };
        if !found {
            missing.push(format!("{name}: {value}"));
        }
    }
    assert!(
        missing.is_empty(),
        "textos de la app Java que ya no están:\n{}",
        missing.join("\n")
    );
    for (n, _) in NOT_SHOWN {
        assert!(
            all.iter().any(|(name, _)| name == n),
            "{n} no está en la referencia"
        );
    }
}

#[test]
fn holes_are_split_out() {
    assert_eq!(
        literal_parts("Cola: %1$d propios, %2$d de otros, %3$s"),
        ["Cola: ", " propios, ", " de otros, ", ""]
    );
    assert_eq!(literal_parts("100%"), ["100%"]);
    assert_eq!(literal_parts("%1$s · %2$s"), ["", " · ", ""]);
}
