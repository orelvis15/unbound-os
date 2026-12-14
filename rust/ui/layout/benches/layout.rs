//! Tiempo de una pasada completa de layout para árboles de 100, 1.000 y
//! 10.000 nodos (sin dependencias: `std::time::Instant`).
//!
//! `cargo bench -p unbound-ui-layout`
//!
//! El árbol imita una pantalla real: una columna con desplazamiento vertical
//! de filas (tarjetas) con padding, pesos, texto con línea base alineado por
//! baseline, iconos de tamaño fijo y cajas superpuestas.

use std::hint::black_box;
use std::time::{Duration, Instant};

use unbound_ui_layout::{
    Alignment, Arrangement, Constraints, Density, Dp, Horizontal, LayoutDirection, LayoutModifier,
    LayoutTree, Layouter, LeafMeasure, Measured, NodeId, NodeKind, Size, Vertical,
};

/// Hojas sintéticas: texto de ancho proporcional a la clave.
struct Leaves;

impl Leaves {
    fn preferred(key: u64) -> (i32, i32) {
        (40 + (key % 7) as i32 * 13, 18 + (key % 3) as i32 * 4)
    }
}

impl LeafMeasure for Leaves {
    fn measure(&mut self, key: u64, c: Constraints) -> Measured {
        let (w, h) = Self::preferred(key);
        Measured {
            size: c.constrain_size(Size::new(w, h)),
            first_baseline: Some(h - 4),
            last_baseline: Some(h - 4),
        }
    }
    fn min_intrinsic_width(&mut self, key: u64, _: i32) -> i32 {
        Self::preferred(key).0 / 2
    }
    fn max_intrinsic_width(&mut self, key: u64, _: i32) -> i32 {
        Self::preferred(key).0
    }
    fn min_intrinsic_height(&mut self, key: u64, _: i32) -> i32 {
        Self::preferred(key).1
    }
    fn max_intrinsic_height(&mut self, key: u64, _: i32) -> i32 {
        Self::preferred(key).1
    }
}

struct Builder {
    tree: LayoutTree,
    next: u64,
}

impl Builder {
    fn add(&mut self, parent: NodeId, kind: NodeKind, mods: Vec<LayoutModifier>) -> NodeId {
        self.next += 1;
        let id = self.tree.add(self.next, kind, mods);
        self.tree.append_child(parent, id);
        id
    }

    /// Una tarjeta: 10 nodos.
    fn card(&mut self, list: NodeId, i: u64) {
        let row = self.add(
            list,
            NodeKind::Row {
                arrangement: Arrangement::SpacedBy(Dp(8.0)),
                vertical_alignment: Vertical::CenterVertically,
            },
            vec![
                LayoutModifier::fill_max_width(1.0),
                LayoutModifier::padding_hv(Dp(16.0), Dp(8.0)),
            ],
        );
        let icon = self.add(
            row,
            NodeKind::BOX,
            vec![
                LayoutModifier::size(Dp(40.0)),
                LayoutModifier::aspect_ratio(1.0, false),
            ],
        );
        self.add(icon, NodeKind::Leaf, vec![LayoutModifier::MatchParentSize]);
        let text = self.add(
            row,
            NodeKind::Column {
                arrangement: Arrangement::Top,
                horizontal_alignment: Horizontal::Start,
            },
            vec![LayoutModifier::weight(1.0, true)],
        );
        let title = self.add(
            text,
            NodeKind::Row {
                arrangement: Arrangement::Start,
                vertical_alignment: Vertical::Top,
            },
            vec![],
        );
        self.add(title, NodeKind::Leaf, vec![LayoutModifier::AlignByBaseline]);
        self.add(
            title,
            NodeKind::Leaf,
            vec![
                LayoutModifier::AlignByBaseline,
                LayoutModifier::padding_each(Dp(4.0), Dp(0.0), Dp(0.0), Dp(0.0)),
            ],
        );
        self.add(
            text,
            NodeKind::Leaf,
            vec![LayoutModifier::padding_each(
                Dp(0.0),
                Dp(2.0),
                Dp(0.0),
                Dp(0.0),
            )],
        );
        let badge = self.add(
            row,
            NodeKind::Box {
                content_alignment: Alignment::Center,
                propagate_min_constraints: false,
            },
            vec![LayoutModifier::default_min_size(Dp(24.0), Dp(24.0))],
        );
        let _ = i;
        self.add(
            badge,
            NodeKind::Leaf,
            vec![LayoutModifier::padding(Dp(4.0))],
        );
    }
}

/// Árbol de `n` nodos (aproximado al múltiplo de 10 más 2).
fn build(n: usize) -> (LayoutTree, NodeId) {
    let mut b = Builder {
        tree: LayoutTree::with_capacity(n),
        next: 0,
    };
    let root = b
        .tree
        .add(0, NodeKind::BOX, vec![LayoutModifier::fill_max_size(1.0)]);
    let list = b.add(
        root,
        NodeKind::Column {
            arrangement: Arrangement::Top,
            horizontal_alignment: Horizontal::Start,
        },
        vec![
            LayoutModifier::fill_max_size(1.0),
            LayoutModifier::VerticalScroll,
        ],
    );
    let cards = (n.saturating_sub(2)).div_ceil(10).max(1);
    for i in 0..cards as u64 {
        b.card(list, i);
    }
    (b.tree, root)
}

fn bench(n: usize) {
    let (tree, root) = build(n);
    let constraints = Constraints::new(0, 1080, 0, 2400);
    let density = Density::new(2.625, 1.0);
    let mut layouter = Layouter::new();
    let mut leaves = Leaves;
    // Calentamiento y número de iteraciones para ~1 s de medida.
    let start = Instant::now();
    let mut warm = 0u32;
    while start.elapsed() < Duration::from_millis(200) {
        black_box(
            layouter
                .layout(
                    &tree,
                    root,
                    constraints,
                    density,
                    LayoutDirection::Ltr,
                    &mut leaves,
                )
                .unwrap(),
        );
        warm += 1;
    }
    let per = start.elapsed() / warm;
    let iterations =
        (Duration::from_secs(1).as_nanos() / per.as_nanos().max(1)).clamp(5, 100_000) as u32;
    let mut samples = Vec::with_capacity(iterations as usize);
    for _ in 0..iterations {
        let t = Instant::now();
        black_box(
            layouter
                .layout(
                    &tree,
                    root,
                    constraints,
                    density,
                    LayoutDirection::Ltr,
                    &mut leaves,
                )
                .unwrap(),
        );
        samples.push(t.elapsed());
    }
    samples.sort();
    let median = samples[samples.len() / 2];
    let p90 = samples[samples.len() * 9 / 10];
    let min = samples[0];
    println!(
        "layout {:>6} nodos: mediana {:>10.1?}  p90 {:>10.1?}  mín {:>10.1?}  ({:.0} ns/nodo, {} iteraciones)",
        tree.len(),
        median,
        p90,
        min,
        median.as_nanos() as f64 / tree.len() as f64,
        iterations
    );
}

fn main() {
    // `cargo test --benches` pasa `--bench`; sin él basta con comprobar que corre.
    let quick = !std::env::args().any(|a| a == "--bench");
    for n in [100, 1_000, 10_000] {
        if quick {
            let (tree, root) = build(n);
            layout_once(&tree, root);
        } else {
            bench(n);
        }
    }
}

fn layout_once(tree: &LayoutTree, root: NodeId) {
    unbound_ui_layout::layout(
        tree,
        root,
        Constraints::new(0, 1080, 0, 2400),
        Density::new(2.625, 1.0),
        LayoutDirection::Ltr,
        &mut Leaves,
    )
    .unwrap();
}
