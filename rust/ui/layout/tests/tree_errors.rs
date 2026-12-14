//! Errores de estructura del árbol y reutilización del motor: lo que Compose
//! no puede expresar (ciclos, nodos compartidos, claves duplicadas) y el
//! límite de profundidad propio de este motor.

use unbound_ui_layout::{
    Alignment, Arrangement, Constraints, Density, Horizontal, LayoutDirection, LayoutError,
    LayoutModifier as M, LayoutTree, Layouter, LeafMeasure, MAX_DEPTH, Measured, NodeId, NodeKind,
    Size, Vertical, layout,
};

/// Hojas de 10 × 10 px.
struct Fixed;

impl LeafMeasure for Fixed {
    fn measure(&mut self, _key: u64, c: Constraints) -> Measured {
        Measured {
            size: c.constrain_size(Size::new(10, 10)),
            first_baseline: None,
            last_baseline: None,
        }
    }
    fn min_intrinsic_width(&mut self, _key: u64, _height: i32) -> i32 {
        10
    }
    fn max_intrinsic_width(&mut self, _key: u64, _height: i32) -> i32 {
        10
    }
    fn min_intrinsic_height(&mut self, _key: u64, _width: i32) -> i32 {
        10
    }
    fn max_intrinsic_height(&mut self, _key: u64, _width: i32) -> i32 {
        10
    }
}

const BOX: NodeKind = NodeKind::Box {
    content_alignment: Alignment::TopStart,
    propagate_min_constraints: false,
};

fn run(tree: &LayoutTree, root: NodeId) -> Result<unbound_ui_layout::LayoutResult, LayoutError> {
    layout(
        tree,
        root,
        Constraints::new(0, 1000, 0, 1000),
        Density::new(1.0, 1.0),
        LayoutDirection::Ltr,
        &mut Fixed,
    )
}

#[test]
fn cycle_is_rejected() {
    let mut t = LayoutTree::new();
    let a = t.add(1, BOX, vec![]);
    let b = t.add(2, BOX, vec![]);
    t.append_child(a, b);
    t.append_child(b, a);
    assert_eq!(run(&t, a).unwrap_err(), LayoutError::Cycle { key: 1 });
}

#[test]
fn self_child_is_a_cycle() {
    let mut t = LayoutTree::new();
    let a = t.add(1, BOX, vec![]);
    t.append_child(a, a);
    assert_eq!(run(&t, a).unwrap_err(), LayoutError::Cycle { key: 1 });
}

#[test]
fn shared_node_is_rejected() {
    let mut t = LayoutTree::new();
    let root = t.add(1, BOX, vec![]);
    let a = t.add(2, BOX, vec![]);
    let b = t.add(3, BOX, vec![]);
    let leaf = t.add(4, NodeKind::Leaf, vec![]);
    t.set_children(root, &[a, b]);
    t.append_child(a, leaf);
    t.append_child(b, leaf);
    assert_eq!(
        run(&t, root).unwrap_err(),
        LayoutError::SharedNode { key: 4 }
    );
}

#[test]
fn duplicate_key_is_rejected() {
    let mut t = LayoutTree::new();
    let root = t.add(1, BOX, vec![]);
    let a = t.add(7, NodeKind::Leaf, vec![]);
    let b = t.add(7, NodeKind::Leaf, vec![]);
    t.set_children(root, &[a, b]);
    assert_eq!(run(&t, root).unwrap_err(), LayoutError::DuplicateKey(7));
}

#[test]
fn nodes_outside_the_root_subtree_are_ignored() {
    // Una clave duplicada fuera del subárbol de la raíz no molesta.
    let mut t = LayoutTree::new();
    let root = t.add(1, BOX, vec![]);
    let child = t.add(2, NodeKind::Leaf, vec![]);
    t.append_child(root, child);
    t.add(2, NodeKind::Leaf, vec![]);
    let r = run(&t, root).unwrap();
    assert_eq!(r.len(), 2);
}

#[test]
fn leaf_and_spacer_cannot_have_children() {
    for kind in [NodeKind::Leaf, NodeKind::Spacer] {
        let mut t = LayoutTree::new();
        let root = t.add(1, kind, vec![]);
        let child = t.add(2, NodeKind::Leaf, vec![]);
        t.append_child(root, child);
        assert_eq!(
            run(&t, root).unwrap_err(),
            LayoutError::LeafWithChildren { key: 1 }
        );
    }
}

#[test]
fn arrangement_must_match_the_axis() {
    let mut t = LayoutTree::new();
    let row = t.add(
        1,
        NodeKind::Row {
            arrangement: Arrangement::Top,
            vertical_alignment: Vertical::Top,
        },
        vec![],
    );
    let column = t.add(
        2,
        NodeKind::Column {
            arrangement: Arrangement::Start,
            horizontal_alignment: Horizontal::Start,
        },
        vec![],
    );
    assert_eq!(
        run(&t, row).unwrap_err(),
        LayoutError::InvalidArrangement { key: 1 }
    );
    assert_eq!(
        run(&t, column).unwrap_err(),
        LayoutError::InvalidArrangement { key: 2 }
    );
}

#[test]
fn unknown_root_is_rejected() {
    let mut big = LayoutTree::new();
    big.add(1, BOX, vec![]);
    let foreign = big.add(2, BOX, vec![]);
    let mut small = LayoutTree::new();
    small.add(1, BOX, vec![]);
    assert_eq!(
        run(&small, foreign).unwrap_err(),
        LayoutError::UnknownNode(foreign)
    );
}

#[test]
fn invalid_root_constraints_are_rejected() {
    let mut t = LayoutTree::new();
    let root = t.add(1, BOX, vec![]);
    let r = layout(
        &t,
        root,
        Constraints::new(20, 10, 0, 0),
        Density::new(1.0, 1.0),
        LayoutDirection::Ltr,
        &mut Fixed,
    );
    assert_eq!(r.unwrap_err(), LayoutError::InvalidRootConstraints);
}

/// Cadena de `n` cajas anidadas con `mods` modificadores de diseño cada una.
fn chain(n: usize, mods: usize) -> (LayoutTree, NodeId) {
    let mut t = LayoutTree::with_capacity(n);
    let modifiers = vec![M::padding(unbound_ui_layout::Dp(0.0)); mods];
    let root = t.add(0, BOX, modifiers.clone());
    let mut parent = root;
    for key in 1..n as u64 {
        let child = t.add(key, BOX, modifiers.clone());
        t.append_child(parent, child);
        parent = child;
    }
    (t, root)
}

#[test]
fn depth_limit_counts_nodes_and_layout_modifiers() {
    // Al límite el pase en debug ronda los 2 MiB de pila (ver `MAX_DEPTH`),
    // lo mismo que trae el hilo de cada prueba: se corre en uno propio.
    std::thread::Builder::new()
        .stack_size(8 << 20)
        .spawn(depth_limit_body)
        .unwrap()
        .join()
        .unwrap();
}

fn depth_limit_body() {
    // Cada nodo aporta su coordinador interior más uno por modificador.
    let (t, root) = chain(MAX_DEPTH, 0);
    assert_eq!(run(&t, root).unwrap().len(), MAX_DEPTH);
    let (t, root) = chain(MAX_DEPTH + 1, 0);
    assert_eq!(
        run(&t, root).unwrap_err(),
        LayoutError::DepthLimit {
            key: MAX_DEPTH as u64
        }
    );
    let (t, root) = chain(MAX_DEPTH / 2, 1);
    assert!(run(&t, root).is_ok());
    let (t, root) = chain(MAX_DEPTH / 2 + 1, 1);
    assert!(matches!(run(&t, root), Err(LayoutError::DepthLimit { .. })));
}

#[test]
fn layouter_reuse_is_deterministic() {
    let mut t = LayoutTree::new();
    let root = t.add(
        1,
        NodeKind::Row {
            arrangement: Arrangement::SpaceEvenly,
            vertical_alignment: Vertical::CenterVertically,
        },
        vec![
            M::fill_max_width(1.0),
            M::padding(unbound_ui_layout::Dp(3.0)),
        ],
    );
    for key in 2..12 {
        let leaf = t.add(
            key,
            NodeKind::Leaf,
            vec![M::Weight {
                weight: key as f32,
                fill: key % 2 == 0,
            }],
        );
        t.append_child(root, leaf);
    }
    let c = Constraints::new(0, 1080, 0, 2400);
    let d = Density::new(2.625, 1.0);
    let first = run(&t, root).unwrap();
    let mut layouter = Layouter::new();
    for _ in 0..3 {
        let again = layouter
            .layout(
                &t,
                root,
                Constraints::new(0, 1000, 0, 1000),
                Density::new(1.0, 1.0),
                LayoutDirection::Ltr,
                &mut Fixed,
            )
            .unwrap();
        let mut a: Vec<_> = first.iter().collect();
        let mut b: Vec<_> = again.iter().collect();
        a.sort_by_key(|e| e.0);
        b.sort_by_key(|e| e.0);
        assert_eq!(a, b);
        // Un pase distinto en medio no deja estado.
        layouter
            .layout(&t, root, c, d, LayoutDirection::Rtl, &mut Fixed)
            .unwrap();
    }
}

#[test]
fn errors_leave_the_layouter_usable() {
    let mut layouter = Layouter::new();
    let mut bad = LayoutTree::new();
    let a = bad.add(1, BOX, vec![]);
    bad.append_child(a, a);
    assert!(
        layouter
            .layout(
                &bad,
                a,
                Constraints::new(0, 10, 0, 10),
                Density::new(1.0, 1.0),
                LayoutDirection::Ltr,
                &mut Fixed
            )
            .is_err()
    );
    let mut good = LayoutTree::new();
    let root = good.add(1, BOX, vec![M::size(unbound_ui_layout::Dp(5.0))]);
    let r = layouter
        .layout(
            &good,
            root,
            Constraints::new(0, 10, 0, 10),
            Density::new(1.0, 1.0),
            LayoutDirection::Ltr,
            &mut Fixed,
        )
        .unwrap();
    assert_eq!(r.inner(1).map(|r| (r.width, r.height)), Some((5, 5)));
}
