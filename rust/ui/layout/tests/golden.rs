//! Paridad con Compose: cada caso de `tests/fixtures/*.json` debe reproducir
//! al píxel los límites `outer`/`inner`/`viewport` que el oráculo
//! (`oracle/`, Compose Multiplatform 1.13.0 en la JVM) guardó en
//! `tests/goldens/`. Si Compose lanzó una excepción, el motor debe devolver el
//! error equivalente. Una discrepancia es un fallo del port, no del golden.

mod common;

use std::fs;
use std::path::{Path, PathBuf};

use common::fixture::{Fixture, fixtures_from_file};
use common::json::{self, Value};
use unbound_ui_layout::{LayoutError, Rect};

/// Categoría de una excepción de Compose a partir de su mensaje.
fn compose_error_matches(message: &str, err: &LayoutError) -> bool {
    match err {
        LayoutError::InfiniteScrollConstraints { vertical, .. } => {
            if *vertical {
                message.contains("Vertically scrollable")
            } else {
                message.contains("Horizontally scrollable")
            }
        }
        LayoutError::UnrepresentableConstraints { .. } => message.contains("Can't represent"),
        LayoutError::InvalidConstraints { .. } => message.contains("must be >= "),
        LayoutError::SizeOutOfRange { .. } => message.contains("out of range"),
        LayoutError::InvalidModifier { .. } => {
            message.contains("invalid weight")
                || message.contains("Padding must be non-negative")
                || message.contains("aspectRatio")
        }
        _ => false,
    }
}

fn rect(v: &[Value], at: usize) -> Rect {
    Rect::new(
        v[at].as_i32(),
        v[at + 1].as_i32(),
        v[at + 2].as_i32(),
        v[at + 3].as_i32(),
    )
}

/// Compara un caso; devuelve las discrepancias.
fn check(fixture: &Fixture, golden: &Value) -> Vec<String> {
    let mut out = Vec::new();
    let name = &fixture.name;
    let result = fixture.run();
    if let Some(e) = golden.get("error") {
        let message = e.as_str().unwrap();
        match result {
            Ok(_) => out.push(format!("{name}: Compose lanza «{message}» y el motor no")),
            Err(err) if !compose_error_matches(message, &err) => out.push(format!(
                "{name}: Compose lanza «{message}», el motor da {err:?}"
            )),
            Err(_) => {}
        }
        return out;
    }
    let result = match result {
        Ok(r) => r,
        Err(e) => {
            out.push(format!("{name}: el motor falla con {e:?} y Compose no"));
            return out;
        }
    };
    let rects = golden.get("rects").unwrap().as_array();
    if rects.len() != result.len() {
        out.push(format!(
            "{name}: {} nodos en Compose, {} en el motor",
            rects.len(),
            result.len()
        ));
    }
    for r in rects {
        let r = r.as_array();
        let key = r[0].as_i64() as u64;
        let outer = rect(r, 1);
        let inner = rect(r, 5);
        match result.get(key) {
            None => out.push(format!("{name}: falta el nodo {key}")),
            Some(got) => {
                if got.outer != outer {
                    out.push(format!(
                        "{name}: nodo {key} outer {:?}, Compose {:?}",
                        got.outer, outer
                    ));
                }
                if got.inner != inner {
                    out.push(format!(
                        "{name}: nodo {key} inner {:?}, Compose {:?}",
                        got.inner, inner
                    ));
                }
            }
        }
    }
    let viewports = golden.get("viewports").map_or(&[][..], Value::as_array);
    let mut expected_viewports = 0;
    for v in viewports {
        let v = v.as_array();
        let key = v[0].as_i64() as u64;
        expected_viewports += 1;
        let want = rect(v, 1);
        let got = result.get(key).and_then(|n| n.viewport);
        if got != Some(want) {
            out.push(format!(
                "{name}: nodo {key} viewport {got:?}, Compose {want:?}"
            ));
        }
    }
    let got_viewports = result.iter().filter(|(_, n)| n.viewport.is_some()).count();
    if got_viewports != expected_viewports {
        out.push(format!(
            "{name}: {got_viewports} viewports en el motor, {expected_viewports} en Compose"
        ));
    }
    out
}

#[test]
fn goldens_match_compose() {
    // `LAYOUT_PARITY_DIR` permite comprobar otro corpus (p. ej. una semilla
    // aleatoria distinta) con la misma estructura `fixtures/` + `goldens/`.
    let root = std::env::var_os("LAYOUT_PARITY_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("tests"));
    let mut files: Vec<_> = fs::read_dir(root.join("fixtures"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .collect();
    files.sort();
    assert!(!files.is_empty(), "no hay casos");
    let mut failures = Vec::new();
    let mut total = 0;
    let mut errors = 0;
    for path in &files {
        let fixtures = fixtures_from_file(&fs::read_to_string(path).unwrap());
        let golden_path = root.join("goldens").join(path.file_name().unwrap());
        let golden = json::parse(
            &fs::read_to_string(&golden_path)
                .unwrap_or_else(|_| panic!("falta {}", golden_path.display())),
        );
        let results = golden.get("results").unwrap().as_array();
        assert_eq!(
            results.len(),
            fixtures.len(),
            "{}: casos y goldens no coinciden",
            path.display()
        );
        for (fixture, result) in fixtures.iter().zip(results) {
            assert_eq!(
                result.get("name").and_then(Value::as_str),
                Some(fixture.name.as_str())
            );
            total += 1;
            if result.get("error").is_some() {
                errors += 1;
            }
            failures.extend(check(fixture, result));
        }
    }
    eprintln!(
        "{} archivos, {total} casos ({errors} con excepción de Compose), {} discrepancias",
        files.len(),
        failures.len()
    );
    if !failures.is_empty() {
        for f in failures.iter().take(60) {
            eprintln!("  {f}");
        }
        panic!("{} discrepancias con Compose", failures.len());
    }
}
