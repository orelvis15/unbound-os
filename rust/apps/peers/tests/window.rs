//! La app de pares en una ventana, sin JNI: la primera colocación compone y
//! coloca solo las filas que caben, y desplazar trae las siguientes.

use std::sync::Arc;

use unbound_app_peers::Peers;
use unbound_ui::{Env, Executor, NodeId};
use unbound_ui_android::layout::{Intrinsic, LeafHost, LeafSize};
use unbound_ui_android::{AnyWindow, Screen, Window};

struct Inline;
impl Executor for Inline {
    fn execute(&self, job: Box<dyn FnOnce() + Send>) {
        job();
    }
}

/// Textos de 20 px de alto y 8 px por carácter de ancho.
struct Leaves;
impl LeafHost for Leaves {
    fn measure(&mut self, _id: u64, c: [i32; 4]) -> LeafSize {
        LeafSize {
            width: 80.clamp(c[0], c[1]),
            height: 20.clamp(c[2], c[3]),
            first_baseline: Some(15),
            last_baseline: Some(15),
        }
    }
    fn intrinsic(&mut self, _id: u64, w: Intrinsic, _v: i32) -> i32 {
        match w {
            Intrinsic::MinWidth | Intrinsic::MaxWidth => 80,
            _ => 20,
        }
    }
}

fn window() -> Window<Peers> {
    Window::<Peers>::new(
        None,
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

fn layout(w: &mut Window<Peers>) -> Vec<i32> {
    for _ in 0..=unbound_ui_android::window::MAX_LAZY_ROUNDS {
        let _ = w.take();
        let out = w.layout(0, [0, 400, 0, 1000], &mut Leaves);
        if out != [-1] {
            let _ = w.take();
            return out;
        }
    }
    panic!("no converge");
}

fn placed_tags(w: &Window<Peers>, out: &[i32]) -> Vec<String> {
    let tree = w.runtime().tree();
    out[2..]
        .chunks(8)
        .filter_map(|e| {
            let id = NodeId {
                index: e[0] as u32,
                generation: e[1] as u32,
            };
            tree.props(id)?.test_tag.clone()
        })
        .filter(|t| t.starts_with("peer-"))
        .collect()
}

#[test]
fn first_layout_places_the_rows_that_fit() {
    let mut w = window();
    let out = layout(&mut w);
    let tags = placed_tags(&w, &out);
    // 1000 px menos la cabecera (48 + 16 de relleno) entre filas de 72.
    assert_eq!(tags.first().map(String::as_str), Some("peer-0"), "{tags:?}");
    assert_eq!(tags.len(), 14, "{tags:?}");
}

#[test]
fn scrolling_brings_the_next_rows() {
    let mut w = window();
    layout(&mut w);
    let list = w.runtime().tree().find_by_tag("peers").unwrap().to_u64();
    w.scroll(list, 72.0 * 20.0);
    let out = layout(&mut w);
    let tags = placed_tags(&w, &out);
    assert_eq!(
        tags.first().map(String::as_str),
        Some("peer-20"),
        "{tags:?}"
    );
    assert_eq!(w.list_info(list).unwrap().consumed, 72.0 * 20.0);
}

/// Filas colocadas: (etiqueta, x, y, ancho, alto).
fn row_boxes(w: &Window<Peers>, out: &[i32]) -> Vec<(String, [i32; 4])> {
    let tree = w.runtime().tree();
    out[2..]
        .chunks(8)
        .filter_map(|e| {
            let id = NodeId {
                index: e[0] as u32,
                generation: e[1] as u32,
            };
            let tag = tree.props(id)?.test_tag.clone()?;
            tag.starts_with("peer-")
                .then_some((tag, [e[2], e[3], e[4], e[5]]))
        })
        .collect()
}

#[test]
fn rows_keep_their_size_while_scrolling() {
    let mut w = window();
    let out = layout(&mut w);
    let first = row_boxes(&w, &out);
    let list = w.runtime().tree().find_by_tag("peers").unwrap().to_u64();
    for step in [30.0, 30.0, 500.0, 2000.0] {
        w.scroll(list, step);
        let out = layout(&mut w);
        let rows = row_boxes(&w, &out);
        for (tag, b) in &rows {
            assert_eq!(b[2], first[0].1[2], "{tag} tras {step}: {b:?}");
            assert_eq!(b[3], first[0].1[3], "{tag} tras {step}: {b:?}");
        }
    }
}
