//! Constructores breves para las pruebas portadas de androidx.
//!
//! Equivalencias con los ayudantes de `LayoutTest.kt` (foundation-layout
//! 1.13.0, `androidDeviceTest`):
//!
//! - `Container(width, height) {}`, `ConstrainedBox(DpConstraints.fixed(w, h)) {}`
//!   y `FixedSizeLayout(w, h, líneas)` son hojas que miden
//!   `constraints.constrain(w, h)` con intrínsecas `w`/`h`.
//! - `Container() {}` sin tamaño es una hoja de 0 × 0 (ocupa el mínimo).
//! - `testIntrinsics { ... }` es [`intrinsics`], que consulta las intrínsecas
//!   del nodo raíz con toda su cadena.
//! - `show { Container(alignment = TopStart) { X } }` es medir `X` como raíz
//!   con `0..ancho × 0..alto` de la pantalla ([`SCREEN`]).

#![allow(dead_code)]

use std::collections::HashMap;

use super::fixture::{LeafSpec, NodeSpec, TestLeaves};
use unbound_ui_layout::{
    Alignment, Arrangement, Constraints, Density, Dp, Horizontal, Intrinsic, LayoutDirection,
    LayoutError, LayoutModifier, LayoutResult, LayoutTree, LeafMeasure, Measured, NodeKind, Rect,
    Size, Vertical,
};

/// Densidad de las pruebas portadas (la de un Pixel típico, no entera, para
/// que el redondeo importe).
pub const DENSITY: f32 = 2.625;

/// Pantalla de la actividad de prueba, en píxeles.
pub const SCREEN: (i32, i32) = (1080, 1920);

pub fn screen() -> Constraints {
    Constraints::new(0, SCREEN.0, 0, SCREEN.1)
}

/// `Int.toDp()` / `Float.toDp()`: píxeles a dp con la densidad dada.
pub fn to_dp(px: f32, density: f32) -> Dp {
    Dp(px / density)
}

/// `Dp.roundToPx()`.
pub fn px(dp: Dp, density: f32) -> i32 {
    dp.round_to_px(Density::new(density, 1.0))
}

/// `Dp.toPx()`.
pub fn to_px(dp: Dp, density: f32) -> f32 {
    dp.0 * density
}

pub fn leaf(key: u64, width: i32, height: i32) -> NodeSpec {
    NodeSpec {
        key,
        kind: NodeKind::Leaf,
        leaf: Some(LeafSpec {
            width,
            height,
            first_baseline: None,
            last_baseline: None,
            intrinsics: None,
        }),
        modifiers: Vec::new(),
        children: Vec::new(),
    }
}

/// Hoja con `FirstBaseline` (y `LastBaseline`).
pub fn baseline_leaf(key: u64, width: i32, height: i32, first: i32, last: i32) -> NodeSpec {
    let mut n = leaf(key, width, height);
    let l = n.leaf.as_mut().unwrap();
    l.first_baseline = Some(first);
    l.last_baseline = Some(last);
    n
}

/// Hoja con intrínsecas `[minW, maxW, minH, maxH]` distintas de su tamaño.
pub fn intrinsic_leaf(key: u64, width: i32, height: i32, intrinsics: [i32; 4]) -> NodeSpec {
    let mut n = leaf(key, width, height);
    n.leaf.as_mut().unwrap().intrinsics = Some(intrinsics);
    n
}

pub fn spacer(key: u64) -> NodeSpec {
    NodeSpec {
        key,
        kind: NodeKind::Spacer,
        leaf: None,
        modifiers: Vec::new(),
        children: Vec::new(),
    }
}

fn container(key: u64, kind: NodeKind, children: Vec<NodeSpec>) -> NodeSpec {
    NodeSpec {
        key,
        kind,
        leaf: None,
        modifiers: Vec::new(),
        children,
    }
}

/// `Box(contentAlignment = TopStart)`.
pub fn boxed(key: u64, children: Vec<NodeSpec>) -> NodeSpec {
    container(key, NodeKind::BOX, children)
}

pub fn box_aligned(
    key: u64,
    alignment: Alignment,
    propagate_min_constraints: bool,
    children: Vec<NodeSpec>,
) -> NodeSpec {
    container(
        key,
        NodeKind::Box {
            content_alignment: alignment,
            propagate_min_constraints,
        },
        children,
    )
}

/// `Row()` con los valores por defecto (Start, Top).
pub fn row(key: u64, children: Vec<NodeSpec>) -> NodeSpec {
    row_with(key, Arrangement::Start, Vertical::Top, children)
}

pub fn row_with(
    key: u64,
    arrangement: Arrangement,
    vertical_alignment: Vertical,
    children: Vec<NodeSpec>,
) -> NodeSpec {
    container(
        key,
        NodeKind::Row {
            arrangement,
            vertical_alignment,
        },
        children,
    )
}

/// `Column()` con los valores por defecto (Top, Start).
pub fn column(key: u64, children: Vec<NodeSpec>) -> NodeSpec {
    column_with(key, Arrangement::Top, Horizontal::Start, children)
}

pub fn column_with(
    key: u64,
    arrangement: Arrangement,
    horizontal_alignment: Horizontal,
    children: Vec<NodeSpec>,
) -> NodeSpec {
    container(
        key,
        NodeKind::Column {
            arrangement,
            horizontal_alignment,
        },
        children,
    )
}

impl NodeSpec {
    /// Añade un modificador al final de la cadena (`Modifier.a().b()`).
    pub fn m(mut self, modifier: LayoutModifier) -> Self {
        self.modifiers.push(modifier);
        self
    }
}

/// Hojas de prueba que además guardan las restricciones de su última medida
/// (lo que en androidx comprueba `BoxWithConstraints`).
#[derive(Default)]
pub struct Recorder {
    pub leaves: TestLeaves,
    pub constraints: HashMap<u64, Constraints>,
    /// Consultas intrínsecas recibidas por las hojas
    /// (`IntrinsicCallCountingMeasurePolicy`).
    pub intrinsic_calls: u32,
}

impl LeafMeasure for Recorder {
    fn measure(&mut self, key: u64, c: Constraints) -> Measured {
        self.constraints.insert(key, c);
        self.leaves.measure(key, c)
    }
    fn min_intrinsic_width(&mut self, key: u64, height: i32) -> i32 {
        self.intrinsic_calls += 1;
        self.leaves.min_intrinsic_width(key, height)
    }
    fn max_intrinsic_width(&mut self, key: u64, height: i32) -> i32 {
        self.intrinsic_calls += 1;
        self.leaves.max_intrinsic_width(key, height)
    }
    fn min_intrinsic_height(&mut self, key: u64, width: i32) -> i32 {
        self.intrinsic_calls += 1;
        self.leaves.min_intrinsic_height(key, width)
    }
    fn max_intrinsic_height(&mut self, key: u64, width: i32) -> i32 {
        self.intrinsic_calls += 1;
        self.leaves.max_intrinsic_height(key, width)
    }
}

/// Resultado de una pasada con acceso breve por clave.
pub struct Laid {
    pub result: LayoutResult,
    pub constraints: HashMap<u64, Constraints>,
    pub intrinsic_calls: u32,
}

impl Laid {
    /// Límites de `onGloballyPositioned` al final de la cadena.
    pub fn inner(&self, key: u64) -> Rect {
        self.result.inner(key).unwrap()
    }
    /// Límites de `onGloballyPositioned` al principio de la cadena.
    pub fn outer(&self, key: u64) -> Rect {
        self.result.outer(key).unwrap()
    }
    pub fn size(&self, key: u64) -> Size {
        let r = self.inner(key);
        Size::new(r.width, r.height)
    }
    pub fn pos(&self, key: u64) -> (i32, i32) {
        let r = self.inner(key);
        (r.x, r.y)
    }
    /// Restricciones con las que se midió la hoja `key`.
    pub fn constraints_of(&self, key: u64) -> Constraints {
        self.constraints[&key]
    }
}

fn build(root: &NodeSpec) -> (LayoutTree, unbound_ui_layout::NodeId, Recorder) {
    let mut tree = LayoutTree::new();
    let mut rec = Recorder::default();
    let id = root.add_to(&mut tree, &mut rec.leaves);
    (tree, id, rec)
}

pub fn try_lay(
    root: &NodeSpec,
    c: Constraints,
    density: f32,
    dir: LayoutDirection,
) -> Result<Laid, LayoutError> {
    let (tree, id, mut rec) = build(root);
    let result =
        unbound_ui_layout::layout(&tree, id, c, Density::new(density, 1.0), dir, &mut rec)?;
    Ok(Laid {
        result,
        constraints: rec.constraints,
        intrinsic_calls: rec.intrinsic_calls,
    })
}

pub fn lay(root: &NodeSpec, c: Constraints, density: f32, dir: LayoutDirection) -> Laid {
    try_lay(root, c, density, dir).unwrap()
}

/// `show { Container(alignment = TopStart) { root } }` en LTR.
pub fn show(root: &NodeSpec) -> Laid {
    lay(root, screen(), DENSITY, LayoutDirection::Ltr)
}

pub fn show_rtl(root: &NodeSpec) -> Laid {
    lay(root, screen(), DENSITY, LayoutDirection::Rtl)
}

/// Intrínsecas del nodo raíz (`testIntrinsics`).
pub struct Intrinsics {
    tree: LayoutTree,
    id: unbound_ui_layout::NodeId,
    rec: Recorder,
    density: f32,
}

impl Intrinsics {
    fn query(&mut self, q: Intrinsic, extent: i32) -> i32 {
        unbound_ui_layout::intrinsic(
            &self.tree,
            self.id,
            q,
            extent,
            Density::new(self.density, 1.0),
            LayoutDirection::Ltr,
            &mut self.rec,
        )
        .unwrap()
    }
    pub fn min_width(&mut self, height: i32) -> i32 {
        self.query(Intrinsic::MinWidth, height)
    }
    pub fn max_width(&mut self, height: i32) -> i32 {
        self.query(Intrinsic::MaxWidth, height)
    }
    pub fn min_height(&mut self, width: i32) -> i32 {
        self.query(Intrinsic::MinHeight, width)
    }
    pub fn max_height(&mut self, width: i32) -> i32 {
        self.query(Intrinsic::MaxHeight, width)
    }
}

pub fn intrinsics(root: &NodeSpec) -> Intrinsics {
    intrinsics_at(root, DENSITY)
}

pub fn intrinsics_at(root: &NodeSpec, density: f32) -> Intrinsics {
    let (tree, id, rec) = build(root);
    Intrinsics {
        tree,
        id,
        rec,
        density,
    }
}

pub const INF: i32 = Constraints::INFINITY;

pub fn sz(width: i32, height: i32) -> Size {
    Size::new(width, height)
}
