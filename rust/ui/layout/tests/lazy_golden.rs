//! Paridad de las listas perezosas con Compose: cada secuencia de
//! `tests/lazy/fixtures/*.json` (formato en `oracle/corpus/lazy.py`) se
//! ejecuta sobre [`LazyListState`] y, tras cada paso, debe reproducir lo que
//! el oráculo (`oracle/src/main/kotlin/unbound/layout/oracle/LazyOracle.kt`,
//! Compose Multiplatform 1.13.0 en la JVM) guardó en `tests/lazy/goldens/`:
//! posición del estado, desplazamiento consumido, `canScrollForward/Backward`,
//! `layoutInfo`, posición y tamaño reales de cada elemento visible y
//! semántica. Si Compose lanzó una excepción, el port debe devolver el error
//! equivalente en el mismo paso. Una discrepancia es un fallo del port.
//!
//! Cada secuencia se ejecuta dos veces: con todos los elementos compuestos y
//! con el protocolo de `missing` (el anfitrión solo compone lo que se le pide
//! y desecha lo que no queda colocado tras cada paso). Ambas deben dar el
//! resultado de Compose.
//!
//! La única excepción son los fotogramas de [`KNOWN_DIVERGENCES`], que
//! dependen de cuándo entrega el anfitrión las notificaciones de escritura y
//! no del algoritmo; el test exige que sigan divergiendo, para que la lista no
//! oculte nada si dejan de hacerlo.

#[path = "common/json.rs"]
mod json;

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use json::Value;
use unbound_ui_layout::{
    Constraints, Density, Dp, Horizontal, LayoutDirection, LazyColumnParams, LazyContentPadding,
    LazyItems, LazyListError, LazyListLayout, LazyListState, NotComposed, Size,
};

/// Fotogramas `(secuencia, paso)` en los que el port no puede reproducir a
/// Compose, con el motivo.
///
/// Tras una medida que mueve la ventana de búsqueda por clave, Compose vuelve
/// a medir porque la escritura de `nearestRange` invalida la medida que lo
/// leyó; el port siempre repite esa medida (`LazyListState::measure`). En
/// estos fotogramas la notificación de la escritura llegó dentro de la propia
/// medida, al subcomponer un elemento en `keepAroundItems` (`LazyList.kt`,
/// tras `applyMeasureResult`), con las peticiones de medida ignoradas
/// (`ignoreRemeasureRequests` en `SubcomposeLayout.kt`), así que se perdió y
/// Compose no repitió la medida. Depende de la caché de elementos cercanos y
/// de qué subcomposiciones quedan activas, no de la lista; aquí la medida
/// repetida deja fuera el último elemento, de alto 0 y justo en el borde, y
/// `canScrollForward` pasa a ser `true`.
const KNOWN_DIVERGENCES: &[(&str, &str)] = &[("random_0319", "8:items")];

/// Datos de la lista: `(clave, ancho, alto)`; ancho -1 ocupa todo el ancho.
struct Items {
    list: Vec<(u64, i32, i32)>,
    keys: bool,
    /// `None`: todo compuesto. `Some`: solo los índices del conjunto.
    composed: Option<HashSet<usize>>,
}

impl LazyItems for Items {
    fn key(&mut self, index: usize) -> u64 {
        if self.keys {
            self.list[index].0
        } else {
            // DefaultLazyKey(index).
            index as u64
        }
    }

    fn measure(&mut self, index: usize, c: Constraints) -> Result<Size, NotComposed> {
        if let Some(composed) = &self.composed
            && !composed.contains(&index)
        {
            return Err(NotComposed);
        }
        // La hoja del oráculo: `constraints.constrain(w, h)`.
        let (_, w, h) = self.list[index];
        let width = if w < 0 {
            c.max_width
        } else {
            c.constrain_width(w)
        };
        Ok(Size::new(width, c.constrain_height(h)))
    }
}

fn parse_constraints(v: &Value) -> Constraints {
    let c = v.as_array();
    Constraints::new(c[0].as_i32(), c[1].as_i32(), c[2].as_i32(), c[3].as_i32())
}

fn parse_items(v: &Value) -> Vec<(u64, i32, i32)> {
    v.as_array()
        .iter()
        .map(|i| {
            let a = i.as_array();
            (a[0].as_i64() as u64, a[1].as_i32(), a[2].as_i32())
        })
        .collect()
}

fn parse_horizontal(v: &Value) -> Horizontal {
    if let Some(b) = v.get("bias") {
        return Horizontal::Bias(b.as_f32());
    }
    match v.as_str().unwrap() {
        "Start" => Horizontal::Start,
        "CenterHorizontally" => Horizontal::CenterHorizontally,
        "End" => Horizontal::End,
        "Left" => Horizontal::Left,
        "Right" => Horizontal::Right,
        other => panic!("alineación desconocida {other}"),
    }
}

fn bits(v: &Value) -> u32 {
    v.as_f32().to_bits()
}

/// Ejecución de una secuencia con un modo de composición.
struct Run<'a> {
    name: &'a str,
    state: LazyListState,
    params: LazyColumnParams,
    items: Items,
    lazy: bool,
    rounds: usize,
    failures: Vec<String>,
    /// Fotogramas de [`KNOWN_DIVERGENCES`] que divergieron.
    known: usize,
}

enum Outcome {
    Ok(Option<f32>),
    Err(LazyListError),
}

impl Run<'_> {
    /// Repite `op` mientras falten elementos, componiéndolos.
    fn settle<F>(&mut self, mut op: F) -> Result<Option<f32>, LazyListError>
    where
        F: FnMut(
            &mut LazyListState,
            &LazyColumnParams,
            &mut Items,
        ) -> Result<(Option<f32>, Option<std::ops::Range<usize>>), LazyListError>,
    {
        // Con elementos pendientes el estado no cambia entre reintentos (la
        // primera llamada sí puede cambiarlo: `scroll_to_item` deja hecha la
        // petición).
        let mut previous = None;
        for _ in 0..64 {
            let (consumed, missing) = op(&mut self.state, &self.params, &mut self.items)?;
            match missing {
                None => return Ok(consumed),
                Some(range) => {
                    self.rounds += 1;
                    let now = (
                        self.state.save(),
                        self.state.first_visible_item_key(),
                        self.state.can_scroll_forward(),
                        self.state.can_scroll_backward(),
                    );
                    if previous.is_some_and(|p| p != now) {
                        self.failures.push(format!(
                            "{}: el estado cambió con elementos pendientes",
                            self.name
                        ));
                    }
                    previous = Some(now);
                    let composed = self
                        .items
                        .composed
                        .as_mut()
                        .expect("faltan elementos sin modo perezoso");
                    assert!(!range.is_empty());
                    let mut new = false;
                    for i in range {
                        new |= composed.insert(i);
                    }
                    assert!(new, "{}: pide elementos ya compuestos", self.name);
                }
            }
        }
        panic!(
            "{}: el protocolo de elementos pendientes no converge",
            self.name
        );
    }

    fn measure(&mut self) -> Result<Option<f32>, LazyListError> {
        let count = self.items.list.len();
        self.settle(|s, p, i| s.measure(count, p, i).map(|l| (None, l.missing.clone())))
    }

    fn step(&mut self, step: &Value) -> Outcome {
        let count = self.items.list.len();
        let r = match step.get("op").unwrap().as_str().unwrap() {
            "scrollBy" => {
                let delta = step.get("delta").unwrap().as_f32();
                self.settle(|s, p, i| {
                    s.scroll_by(delta, count, p, i)
                        .map(|r| (Some(r.consumed), r.missing))
                })
            }
            "scrollToItem" => {
                let index = step.get("index").unwrap().as_i64() as usize;
                let offset = step.get("offset").unwrap().as_i32();
                self.settle(|s, p, i| {
                    s.scroll_to_item(index, offset, count, p, i)
                        .map(|l| (None, l.missing.clone()))
                })
            }
            "requestScrollToItem" => {
                let index = step.get("index").unwrap().as_i64() as usize;
                let offset = step.get("offset").unwrap().as_i32();
                self.state.request_scroll_to_item(index, offset);
                self.measure()
            }
            "items" => {
                let list = parse_items(step.get("items").unwrap());
                if list == self.items.list {
                    // Mismos datos: Compose no recompone ni vuelve a medir.
                    return Outcome::Ok(None);
                }
                self.items.list = list;
                self.measure()
            }
            "constraints" => {
                let constraints = parse_constraints(step.get("constraints").unwrap());
                if constraints == self.params.constraints {
                    // Mismas restricciones: Compose no vuelve a medir la lista.
                    return Outcome::Ok(None);
                }
                self.params.constraints = constraints;
                self.measure()
            }
            "a11yScrollToIndex" => {
                let index = step.get("index").unwrap().as_i64() as usize;
                self.settle(|s, p, i| {
                    s.semantic_scroll_to_index(index, count, p, i)
                        .map(|l| (None, l.missing.clone()))
                })
            }
            other => panic!("paso desconocido {other}"),
        };
        match r {
            Ok(c) => Outcome::Ok(c),
            Err(e) => Outcome::Err(e),
        }
    }

    /// Desecha lo que no quedó colocado, como haría el anfitrión.
    fn dispose_unplaced(&mut self) {
        if let Some(composed) = &mut self.items.composed {
            let placed: HashSet<usize> = self
                .state
                .layout_info()
                .items
                .iter()
                .map(|i| i.index)
                .collect();
            composed.retain(|i| placed.contains(i));
        }
    }

    fn check_frame(&mut self, at: &str, frame: &Value, consumed: Option<f32>) {
        let name = self.name;
        let mode = if self.lazy { "perezoso" } else { "compuesto" };
        let mut out = Vec::new();
        let layout: &LazyListLayout = self.state.layout_info();
        if let Some(want) = frame.get("consumed") {
            match consumed {
                Some(got) if got.to_bits() == bits(want) => {}
                got => out.push(format!("consumido {got:?}, Compose {}", want.as_f32())),
            }
        }
        let first = frame.get("first").unwrap().as_array();
        let want_first = (first[0].as_i64() as usize, first[1].as_i32());
        let got_first = (
            self.state.first_visible_item_index(),
            self.state.first_visible_item_scroll_offset(),
        );
        if got_first != want_first {
            out.push(format!("primero {got_first:?}, Compose {want_first:?}"));
        }
        if self.state.save() != got_first {
            out.push("save() no coincide con la posición".to_string());
        }
        let fwd = frame.get("fwd").unwrap().as_bool();
        let back = frame.get("back").unwrap().as_bool();
        if (
            self.state.can_scroll_forward(),
            self.state.can_scroll_backward(),
        ) != (fwd, back)
        {
            out.push(format!(
                "canScroll ({}, {}), Compose ({fwd}, {back})",
                self.state.can_scroll_forward(),
                self.state.can_scroll_backward()
            ));
        }
        let size = frame.get("size").unwrap().as_array();
        let want_size = Size::new(size[0].as_i32(), size[1].as_i32());
        if layout.size != want_size {
            out.push(format!("tamaño {:?}, Compose {want_size:?}", layout.size));
        }
        let total = frame.get("total").unwrap().as_i64() as usize;
        if layout.total_items_count != total {
            out.push(format!(
                "total {}, Compose {total}",
                layout.total_items_count
            ));
        }
        let vp = frame.get("viewport").unwrap().as_array();
        let pad = frame.get("padding").unwrap().as_array();
        let got = (
            layout.viewport_start_offset,
            layout.viewport_end_offset,
            layout.before_content_padding,
            layout.after_content_padding,
            layout.main_axis_item_spacing,
        );
        let want = (
            vp[0].as_i32(),
            vp[1].as_i32(),
            pad[0].as_i32(),
            pad[1].as_i32(),
            frame.get("spacing").unwrap().as_i32(),
        );
        if got != want {
            out.push(format!(
                "viewport/rellenos/espacio {got:?}, Compose {want:?}"
            ));
        }
        let visible = frame.get("visible").unwrap().as_array();
        let placed = frame.get("placed").unwrap().as_array();
        let info = layout.visible_items_info();
        if info.len() != visible.len() {
            out.push(format!(
                "visibles {:?}, Compose {:?}",
                info.iter().map(|i| i.index).collect::<Vec<_>>(),
                visible
                    .iter()
                    .map(|v| v.as_array()[0].as_i64())
                    .collect::<Vec<_>>()
            ));
        } else {
            for ((item, v), p) in info.iter().zip(visible).zip(placed) {
                let v = v.as_array();
                let p = p.as_array();
                let index = v[0].as_i64() as usize;
                let key = if self.items.keys {
                    v[1].as_i64() as u64
                } else {
                    index as u64
                };
                let want = (index, key, v[2].as_i32(), v[3].as_i32());
                let got = (item.index, item.key, item.offset, item.size.height);
                if got != want {
                    out.push(format!("elemento {got:?}, Compose {want:?}"));
                }
                let want = (p[0].as_i32(), p[1].as_i32(), p[2].as_i32(), p[3].as_i32());
                let got = (item.x, item.y, item.size.width, item.size.height);
                if got != want {
                    out.push(format!(
                        "elemento {} colocado {got:?}, Compose {want:?}",
                        item.index
                    ));
                }
            }
        }
        let sem = frame.get("semantics").unwrap().as_array();
        let s = self.state.semantics();
        let got = (
            s.row_count,
            s.column_count,
            s.scroll_value.to_bits(),
            s.scroll_max_value.to_bits(),
            s.reverse_scrolling,
            s.viewport_length.to_bits(),
        );
        let want = (
            sem[0].as_i64() as usize,
            sem[1].as_i64() as usize,
            bits(&sem[2]),
            bits(&sem[3]),
            sem[4].as_bool(),
            bits(&sem[5]),
        );
        if got != want || !s.is_traversal_group {
            out.push(format!("semántica {s:?}, Compose {sem:?}"));
        }
        if KNOWN_DIVERGENCES.contains(&(name, at)) {
            if out.is_empty() {
                self.failures.push(format!(
                    "{name} [{mode}] {at}: la divergencia conocida ya no ocurre; quitarla de la lista"
                ));
            } else {
                self.known += 1;
            }
            return;
        }
        for o in out {
            self.failures.push(format!("{name} [{mode}] {at}: {o}"));
        }
    }
}

fn error_matches(message: &str, err: &LazyListError) -> bool {
    match err {
        LazyListError::InfiniteHeight => message.contains("Vertically scrollable"),
        LazyListError::NegativeContentPadding => message.contains("Padding must be non-negative"),
        LazyListError::Constraints(_) => {
            message.contains("Can't represent") || message.contains("must be >= ")
        }
        LazyListError::IndexOutOfBounds { .. } => message.contains("Can't scroll to index"),
    }
}

/// Ejecuta una secuencia; devuelve discrepancias, rondas de elementos
/// pendientes y divergencias conocidas.
fn run(fixture: &Value, golden: &Value, lazy: bool) -> (Vec<String>, usize, usize) {
    let name = fixture.get("name").unwrap().as_str().unwrap();
    let density = Density::new(fixture.get("density").unwrap().as_f32(), 1.0);
    let direction = match fixture.get("layoutDirection").unwrap().as_str().unwrap() {
        "Rtl" => LayoutDirection::Rtl,
        _ => LayoutDirection::Ltr,
    };
    let pad = fixture.get("padding").unwrap().as_array();
    let dp = |v: &Value| Dp(v.as_f32());
    let spacing = match fixture.get("spacing").unwrap() {
        Value::Null => 0,
        v => dp(v).round_to_px(density),
    };
    let params = LazyColumnParams {
        constraints: parse_constraints(fixture.get("constraints").unwrap()),
        content_padding: LazyContentPadding::from_dp(
            dp(&pad[0]),
            dp(&pad[1]),
            dp(&pad[2]),
            dp(&pad[3]),
            density,
        ),
        spacing,
        horizontal_alignment: parse_horizontal(fixture.get("align").unwrap()),
        layout_direction: direction,
        beyond_bounds_item_count: fixture.get("beyondBounds").unwrap().as_i64() as usize,
    };
    let initial = fixture.get("initial").unwrap().as_array();
    let mut r = Run {
        name,
        state: LazyListState::new(initial[0].as_i64() as usize, initial[1].as_i32()),
        params,
        items: Items {
            list: parse_items(fixture.get("items").unwrap()),
            keys: fixture.get("keys").unwrap().as_bool(),
            composed: lazy.then(HashSet::new),
        },
        lazy,
        rounds: 0,
        failures: Vec::new(),
        known: 0,
    };
    let frames = golden.get("frames").unwrap().as_array();
    let error = golden.get("error").map(|e| e.as_str().unwrap().to_string());
    let error_step = golden
        .get("errorStep")
        .map(|e| e.as_str().unwrap().to_string());
    let steps = fixture.get("steps").unwrap().as_array();

    let mut at = "init".to_string();
    let mut outcome = match r.measure() {
        Ok(c) => Outcome::Ok(c),
        Err(e) => Outcome::Err(e),
    };
    let mut frame_index = 0;
    let mut remaining = steps.iter().enumerate();
    loop {
        match outcome {
            Outcome::Err(e) => {
                let expected = matches!(
                    (&error, &error_step),
                    (Some(m), Some(s)) if *s == at && error_matches(m, &e)
                );
                if !expected {
                    r.failures.push(format!(
                        "{name}: el port falla en {at} con {e:?}, Compose: {error:?} en {error_step:?}"
                    ));
                }
                break;
            }
            Outcome::Ok(consumed) => {
                if error_step.as_deref() == Some(at.as_str()) {
                    r.failures.push(format!(
                        "{name}: Compose lanza {error:?} en {at} y el port no"
                    ));
                    break;
                }
                match frames.get(frame_index) {
                    Some(frame) => r.check_frame(&at, frame, consumed),
                    None => r
                        .failures
                        .push(format!("{name}: falta el fotograma de {at}")),
                }
                frame_index += 1;
                r.dispose_unplaced();
            }
        }
        let Some((i, step)) = remaining.next() else {
            break;
        };
        at = format!("{i}:{}", step.get("op").unwrap().as_str().unwrap());
        outcome = r.step(step);
    }
    if error.is_none() && frame_index != frames.len() {
        r.failures.push(format!(
            "{name}: {} fotogramas en Compose, {frame_index} en el port",
            frames.len()
        ));
    }
    (r.failures, r.rounds, r.known)
}

#[test]
fn lazy_goldens_match_compose() {
    // `LAZY_PARITY_DIR` permite comprobar otro corpus con la misma estructura
    // `fixtures/` + `goldens/`.
    let root = std::env::var_os("LAZY_PARITY_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/lazy"));
    let mut files: Vec<_> = fs::read_dir(root.join("fixtures"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .collect();
    files.sort();
    assert!(!files.is_empty(), "no hay secuencias");
    let mut failures = Vec::new();
    let (mut sequences, mut frames, mut errors, mut rounds, mut known) = (0, 0, 0, 0, 0);
    for path in &files {
        let fixtures = json::parse(&fs::read_to_string(path).unwrap());
        let fixtures = fixtures.get("fixtures").unwrap().as_array();
        let golden_path = root.join("goldens").join(path.file_name().unwrap());
        let golden = json::parse(
            &fs::read_to_string(&golden_path)
                .unwrap_or_else(|_| panic!("falta {}", golden_path.display())),
        );
        let results = golden.get("results").unwrap().as_array();
        assert_eq!(
            results.len(),
            fixtures.len(),
            "{}: secuencias y goldens no coinciden",
            path.display()
        );
        for (fixture, result) in fixtures.iter().zip(results) {
            assert_eq!(result.get("name"), fixture.get("name"));
            sequences += 1;
            frames += result.get("frames").unwrap().as_array().len();
            if result.get("error").is_some() {
                errors += 1;
            }
            for lazy in [false, true] {
                let (f, r, k) = run(fixture, result, lazy);
                failures.extend(f);
                rounds += r;
                known += k;
            }
        }
    }
    eprintln!(
        "{} archivos, {sequences} secuencias, {frames} fotogramas ({errors} con excepción de \
         Compose), {rounds} rondas de elementos pendientes, {known} divergencias conocidas \
         (contando los dos modos), {} discrepancias",
        files.len(),
        failures.len()
    );
    // Las dos ejecuciones (compuesto y perezoso) de cada divergencia conocida.
    assert_eq!(
        known,
        2 * KNOWN_DIVERGENCES.len(),
        "divergencias conocidas que no aparecen en el corpus"
    );
    if !failures.is_empty() {
        for f in failures.iter().take(60) {
            eprintln!("  {f}");
        }
        panic!("{} discrepancias con Compose", failures.len());
    }
}
