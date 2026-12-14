//! Integración de las listas perezosas en el motor: el estado de la lista
//! decide qué se coloca; el motor mide los elementos compuestos con su
//! semántica de siempre y coloca los que la lista coloca.

use unbound_ui_layout::{
    Constraints, Density, Intrinsic, LayoutDirection, LayoutError, LayoutModifier, LayoutTree,
    Layouter, LazyItemMeasure, LazyLists, LazyOutcome, LazyPlacement, LeafMeasure, Measured,
    NodeKind, Size, intrinsic,
};

/// Hojas de 100×40.
struct Leaves;
impl LeafMeasure for Leaves {
    fn measure(&mut self, _key: u64, c: Constraints) -> Measured {
        Measured {
            size: c.constrain_size(Size::new(100, 40)),
            first_baseline: Some(30),
            last_baseline: Some(30),
        }
    }
    fn min_intrinsic_width(&mut self, _key: u64, _h: i32) -> i32 {
        100
    }
    fn max_intrinsic_width(&mut self, _key: u64, _h: i32) -> i32 {
        100
    }
    fn min_intrinsic_height(&mut self, _key: u64, _w: i32) -> i32 {
        40
    }
    fn max_intrinsic_height(&mut self, _key: u64, _w: i32) -> i32 {
        40
    }
}

/// Lista de prueba: apila los elementos desde `scroll` hasta llenar el alto.
struct Stack {
    count: usize,
    scroll: i32,
    calls: Vec<(u64, Constraints)>,
}

impl LazyLists for Stack {
    fn measure(
        &mut self,
        key: u64,
        c: Constraints,
        _d: Density,
        _dir: LayoutDirection,
        items: &mut dyn LazyItemMeasure,
    ) -> Result<LazyOutcome, LayoutError> {
        self.calls.push((key, c));
        let item_c = Constraints::new(0, c.max_width, 0, Constraints::INFINITY);
        let mut placed = Vec::new();
        let mut y = -self.scroll;
        let mut index = 0;
        while index < self.count && y < c.max_height {
            match items.measure(index, item_c) {
                Some(s) => {
                    if y + s.height > 0 {
                        placed.push((index, 0, y));
                    }
                    y += s.height;
                }
                None => return Ok(LazyOutcome::Missing(index..index + 3)),
            }
            index += 1;
        }
        Ok(LazyOutcome::Placed(LazyPlacement {
            size: Size::new(c.max_width, c.max_height),
            placed,
        }))
    }
}

/// Raíz 300×100 con una lista de `composed` elementos a partir de `first`.
fn tree(first: usize, composed: usize) -> (LayoutTree, unbound_ui_layout::NodeId) {
    let (t, root, _) = tree_with_list(first, composed);
    (t, root)
}

fn tree_with_list(
    first: usize,
    composed: usize,
) -> (
    LayoutTree,
    unbound_ui_layout::NodeId,
    unbound_ui_layout::NodeId,
) {
    let mut t = LayoutTree::new();
    let root = t.add(1, NodeKind::BOX, vec![]);
    let list = t.add(
        2,
        NodeKind::LazyColumn { first },
        vec![LayoutModifier::Size {
            min_width: unbound_ui_layout::Dp(300.0),
            max_width: unbound_ui_layout::Dp(300.0),
            min_height: unbound_ui_layout::Dp(100.0),
            max_height: unbound_ui_layout::Dp(100.0),
            enforce_incoming: true,
        }],
    );
    t.append_child(root, list);
    for k in 0..composed {
        let leaf = t.add(100 + (first + k) as u64, NodeKind::Leaf, vec![]);
        t.append_child(list, leaf);
    }
    (t, root, list)
}

fn run(
    t: &LayoutTree,
    root: unbound_ui_layout::NodeId,
    lists: &mut Stack,
) -> Result<unbound_ui_layout::LayoutResult, LayoutError> {
    Layouter::new().layout_lazy(
        t,
        root,
        Constraints::new(0, 1000, 0, 1000),
        Density::new(1.0, 1.0),
        LayoutDirection::Ltr,
        &mut Leaves,
        Some(lists),
    )
}

#[test]
fn places_the_items_the_list_decides() {
    let (t, root) = tree(0, 5);
    let mut s = Stack {
        count: 50,
        scroll: 30,
        calls: vec![],
    };
    let r = run(&t, root, &mut s).expect("colocación");
    // Desplazado 30: el elemento 0 asoma 10 px; caben 0, 1 y 2 (y 2 asoma).
    assert_eq!(r.inner(100).unwrap().y, -30);
    assert_eq!(r.inner(101).unwrap().y, 10);
    assert_eq!(r.inner(102).unwrap().y, 50);
    assert_eq!(r.inner(102).unwrap().height, 40);
    // Los elementos se miden con el ancho de la lista y alto libre.
    assert_eq!(r.inner(101).unwrap().width, 100);
    assert_eq!(s.calls.len(), 1);
    assert_eq!(s.calls[0].0, 2);
    assert_eq!(s.calls[0].1, Constraints::fixed(300, 100));
    assert_eq!(r.root_size(), Size::new(300, 100));
}

#[test]
fn missing_items_end_the_pass() {
    let (t, root) = tree(0, 2);
    let mut s = Stack {
        count: 50,
        scroll: 0,
        calls: vec![],
    };
    assert_eq!(
        run(&t, root, &mut s).unwrap_err(),
        LayoutError::LazyMissing {
            key: 2,
            start: 2,
            end: 5
        }
    );
}

#[test]
fn composed_items_start_at_first() {
    let (t, root) = tree(10, 3);
    let mut s = Stack {
        count: 50,
        scroll: 0,
        calls: vec![],
    };
    // La lista pide el elemento 0, que no está compuesto (empieza en 10).
    assert!(matches!(
        run(&t, root, &mut s),
        Err(LayoutError::LazyMissing { start: 0, .. })
    ));
}

#[test]
fn a_list_without_state_or_intrinsics_is_an_error() {
    let (t, root, list) = tree_with_list(0, 3);
    let plain = Layouter::new().layout(
        &t,
        root,
        Constraints::new(0, 1000, 0, 1000),
        Density::new(1.0, 1.0),
        LayoutDirection::Ltr,
        &mut Leaves,
    );
    assert!(matches!(
        plain,
        Err(LayoutError::LazyUnsupported { key: 2, .. })
    ));
    // Con tamaño fijo, la intrínseca la responde el modificador; sin él, la
    // lista no la admite.
    let _ = list;
    let mut bare = LayoutTree::new();
    let list = bare.add(2, NodeKind::LazyColumn { first: 0 }, vec![]);
    let i = intrinsic(
        &bare,
        list,
        Intrinsic::MaxHeight,
        300,
        Density::new(1.0, 1.0),
        LayoutDirection::Ltr,
        &mut Leaves,
    );
    assert!(matches!(
        i,
        Err(LayoutError::LazyUnsupported { key: 2, .. })
    ));
}
