//! Lista perezosa en una ventana, sin JNI: el bucle de composición bajo
//! demanda, el desplazamiento, el recorte de lo que sale de la vista, la
//! posición por clave al insertar arriba y la posición guardada.

use std::rc::Rc;
use std::sync::Arc;

use unbound_ui::{App, Ctx, Env, Executor, Modifier, NodeId, Ui};
use unbound_ui_android::layout::{Intrinsic, LeafHost, LeafSize};
use unbound_ui_android::{AnyWindow, Screen, Window};

struct Inline;
impl Executor for Inline {
    fn execute(&self, job: Box<dyn FnOnce() + Send>) {
        job();
    }
}

/// Hojas de 100 px de alto: diez caben en 1000 px.
struct Rows;
impl LeafHost for Rows {
    fn measure(&mut self, _id: u64, c: [i32; 4]) -> LeafSize {
        LeafSize {
            width: 200.clamp(c[0], c[1]),
            height: 100.clamp(c[2], c[3]),
            first_baseline: None,
            last_baseline: None,
        }
    }
    fn intrinsic(&mut self, _id: u64, w: Intrinsic, _v: i32) -> i32 {
        match w {
            Intrinsic::MinWidth | Intrinsic::MaxWidth => 200,
            _ => 100,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Msg {
    Prepend,
    /// Cambia el texto de la fila de esa clave.
    Rename(u64),
}

struct List {
    keys: Rc<[u64]>,
    renamed: Option<u64>,
}

impl App for List {
    type Msg = Msg;
    fn init(saved: Option<&[u8]>, _ctx: &mut Ctx<Msg>) -> Self {
        let n = saved.map_or(1000, |b| b[0] as u64 * 1000);
        List {
            keys: (0..n).collect::<Vec<u64>>().into(),
            renamed: None,
        }
    }
    fn update(&mut self, msg: Msg, _ctx: &mut Ctx<Msg>) {
        match msg {
            Msg::Prepend => {
                let mut k = vec![100_000 + self.keys.len() as u64];
                k.extend_from_slice(&self.keys);
                self.keys = k.into();
            }
            Msg::Rename(k) => self.renamed = Some(k),
        }
    }
    fn view(&self, ui: &mut Ui<Msg>) {
        let keys = self.keys.clone();
        let renamed = self.renamed;
        ui.lazy_column("list", self.keys.clone(), |ui, i| {
            let name = if renamed == Some(keys[i]) {
                "otra"
            } else {
                "fila"
            };
            ui.text("t", format!("{name} {}", keys[i]));
        })
        .modifier(Modifier::new().fill_max_size())
        .test_tag("list");
    }
    fn save(&self) -> Option<Vec<u8>> {
        Some(vec![1])
    }
}

fn window(saved: Option<&[u8]>) -> Window<List> {
    Window::<List>::new(
        saved,
        Screen {
            density: 1.0,
            font_scale: 1.0,
            rtl: false,
        },
        Env::default(),
        Arc::new(Inline),
        Arc::new(|| {}),
    )
}

/// Bucle del anfitrión: aplica los lotes pendientes y repite mientras la
/// ventana pida componer. Devuelve la colocación y las vueltas.
fn layout(w: &mut Window<List>) -> (Vec<i32>, u32) {
    let mut rounds = 0;
    loop {
        let _ = w.take();
        let out = w.layout(0, [1000, 1000, 1000, 1000], &mut Rows);
        if out != [-1] {
            let _ = w.take();
            return (out, rounds);
        }
        rounds += 1;
        assert!(
            rounds <= unbound_ui_android::window::MAX_LAZY_ROUNDS,
            "no converge"
        );
    }
}

fn list_node(w: &Window<List>) -> u64 {
    w.runtime().tree().find_by_tag("list").unwrap().to_u64()
}

/// Textos de las filas colocadas, en orden, con su y.
fn rows(w: &Window<List>, out: &[i32]) -> Vec<(String, i32)> {
    let tree = w.runtime().tree();
    out[2..]
        .chunks(8)
        .filter_map(|e| {
            let id = NodeId {
                index: e[0] as u32,
                generation: e[1] as u32,
            };
            let p = tree.props(id)?;
            (!p.text.is_empty()).then(|| (p.text.clone(), e[3]))
        })
        .collect()
}

fn composed(w: &Window<List>) -> usize {
    let tree = w.runtime().tree();
    tree.children(NodeId::from_u64(list_node(w))).len()
}

#[test]
fn composes_on_demand_and_places_the_visible_rows() {
    let mut w = window(None);
    let (out, rounds) = layout(&mut w);
    assert!(rounds >= 1, "la primera colocación debe componer");
    let r = rows(&w, &out);
    assert_eq!(r.len(), 10);
    assert_eq!(r[0], ("fila 0".to_string(), 0));
    assert_eq!(r[9], ("fila 9".to_string(), 900));
    assert_eq!(composed(&w), 10, "solo se compone lo visible");
    let info = w.list_info(list_node(&w)).unwrap();
    assert!(info.can_scroll_forward);
    assert!(!info.can_scroll_backward);
    assert_eq!(info.item_count, 1000);
}

#[test]
fn scrolling_composes_new_rows_and_drops_the_hidden_ones() {
    let mut w = window(None);
    layout(&mut w);
    let node = list_node(&w);
    w.scroll(node, 250.0);
    let (out, _) = layout(&mut w);
    let r = rows(&w, &out);
    assert_eq!(r[0], ("fila 2".to_string(), -50));
    assert_eq!(r.last().unwrap().0, "fila 12");
    let info = w.list_info(node).unwrap();
    assert_eq!(info.consumed, 250.0);
    assert_eq!(info.first_visible_item_index, 2);
    assert_eq!(info.first_visible_item_scroll_offset, 50);
    assert!(info.can_scroll_backward);
    // Lo consumido se entrega una vez.
    assert_eq!(w.list_info(node).unwrap().consumed, 0.0);
    assert_eq!(composed(&w), r.len());
}

#[test]
fn scrolling_past_the_start_consumes_nothing() {
    let mut w = window(None);
    layout(&mut w);
    let node = list_node(&w);
    w.scroll(node, -40.0);
    layout(&mut w);
    let info = w.list_info(node).unwrap();
    assert_eq!(info.consumed, 0.0);
    assert_eq!(info.first_visible_item_index, 0);
}

#[test]
fn inserting_above_keeps_the_visible_row_in_place() {
    let mut w = window(None);
    layout(&mut w);
    let node = list_node(&w);
    w.scroll(node, 500.0);
    let (out, _) = layout(&mut w);
    assert_eq!(rows(&w, &out)[0], ("fila 5".to_string(), 0));
    w.runtime_mut().send(Msg::Prepend);
    let (out, _) = layout(&mut w);
    // La lista sigue en la fila 5 (ahora índice 6), como LazyColumn con claves.
    assert_eq!(rows(&w, &out)[0], ("fila 5".to_string(), 0));
    assert_eq!(w.list_info(node).unwrap().first_visible_item_index, 6);
}

#[test]
fn the_position_survives_saving_and_restoring() {
    let mut w = window(None);
    layout(&mut w);
    let node = list_node(&w);
    w.scroll(node, 1234.0);
    layout(&mut w);
    let saved = w.save().expect("estado");
    let mut back = window(Some(&saved));
    let (out, _) = layout(&mut back);
    let r = rows(&back, &out);
    assert_eq!(r[0], ("fila 12".to_string(), -34));
    let info = back.list_info(list_node(&back)).unwrap();
    assert_eq!(
        (
            info.first_visible_item_index,
            info.first_visible_item_scroll_offset
        ),
        (12, 34)
    );
}

#[test]
fn a_far_jump_composes_only_the_new_place() {
    let mut w = window(None);
    layout(&mut w);
    let node = list_node(&w);
    w.scroll_to_item(node, 700, 0);
    let (out, _) = layout(&mut w);
    let r = rows(&w, &out);
    assert_eq!(r[0], ("fila 700".to_string(), 0));
    assert_eq!(composed(&w), 10);
}

/// Como Compose, la lista solo se mide si cambian sus datos o un elemento
/// medido, o al desplazar; componer o descartar filas para la ventana no la
/// vuelve a medir, y una pasada sin cambios reutiliza la última medida
/// (`measure` no es idempotente).
#[test]
fn measures_the_list_only_when_compose_would() {
    let mut w = window(None);
    layout(&mut w);
    let node = list_node(&w);
    let measures = |w: &mut Window<List>| w.list_info(node).unwrap().measures;
    let first = measures(&mut w);
    assert!(first >= 1);

    // Pasada sin cambios: no mide.
    let (a, _) = layout(&mut w);
    assert_eq!(measures(&mut w), first);

    // Un desplazamiento mide una vez, aunque haga falta componer filas.
    w.scroll(node, 250.0);
    let (b, _) = layout(&mut w);
    assert_ne!(a, b);
    let after_scroll = measures(&mut w);
    assert_eq!(after_scroll, first + 1);
    let (c, _) = layout(&mut w);
    assert_eq!(b, c);
    assert_eq!(measures(&mut w), after_scroll);

    // Cambiar una fila medida sí la mide.
    w.runtime_mut().send(Msg::Rename(4));
    let (d, _) = layout(&mut w);
    assert_eq!(measures(&mut w), after_scroll + 1);
    assert!(rows(&w, &d).iter().any(|(t, _)| t == "otra 4"));

    // Devolver la fila 4 a su texto la mide otra vez; cambiar filas que no
    // están compuestas (de 900 a 901) no.
    w.runtime_mut().send(Msg::Rename(900));
    layout(&mut w);
    assert_eq!(measures(&mut w), after_scroll + 2);
    w.runtime_mut().send(Msg::Rename(901));
    layout(&mut w);
    assert_eq!(measures(&mut w), after_scroll + 2);
}

/// Como un lanzamiento en el anfitrión: un desplazamiento y una colocación
/// por fotograma, con los descartes leídos más tarde (entre fotogramas o
/// dentro del bucle de la siguiente colocación).
#[test]
fn a_fling_keeps_rows_on_screen() {
    let mut w = window(None);
    layout(&mut w);
    let node = list_node(&w);
    let mut deltas = vec![];
    let mut v = 9000.0_f32;
    while v > 50.0 {
        deltas.push(v / 60.0);
        v *= 0.93;
    }
    for (i, d) in deltas.iter().enumerate() {
        w.scroll(node, *d);
        let mut out = w.layout(0, [1000, 1000, 1000, 1000], &mut Rows);
        let mut rounds = 0;
        while out == [-1] {
            let _ = w.take();
            out = w.layout(0, [1000, 1000, 1000, 1000], &mut Rows);
            rounds += 1;
            assert!(rounds <= unbound_ui_android::window::MAX_LAZY_ROUNDS);
        }
        let r = rows(&w, &out);
        assert!(
            r.len() >= 10,
            "fotograma {i}: {} filas tras {d} px",
            r.len()
        );
        // Cada fila colocada tiene su tamaño, no solo su posición.
        let tree = w.runtime().tree();
        for e in out[2..].chunks(8) {
            let id = NodeId {
                index: e[0] as u32,
                generation: e[1] as u32,
            };
            if tree.props(id).is_some_and(|p| !p.text.is_empty()) {
                assert_eq!([e[4], e[5]], [200, 100], "fotograma {i}");
            }
        }
        if i % 3 == 0 {
            let _ = w.take();
        }
    }
}
