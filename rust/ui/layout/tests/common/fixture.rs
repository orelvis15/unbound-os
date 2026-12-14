//! Formato de los casos de paridad (el mismo que lee el oráculo de Kotlin) y
//! hoja de prueba determinista.
//!
//! Un archivo es `{"fixtures": [caso, ...]}`. Un caso:
//!
//! ```json
//! {"name": "...", "density": 2.625, "fontScale": 1, "layoutDirection": "Ltr",
//!  "constraints": [minW, maxW, minH, maxH], "root": nodo}
//! ```
//!
//! con `"inf"` para `Constraints.Infinity`. Un nodo lleva `key`, `kind`
//! (`box`, `row`, `column`, `leaf`, `spacer`), sus parámetros, `modifiers` y
//! `children`. Las hojas tienen `width`, `height`, `firstBaseline`,
//! `lastBaseline` opcionales e `intrinsics` opcional (`[minW, maxW, minH,
//! maxH]`, por defecto `[w, w, h, h]`).

#![allow(dead_code)]

use std::collections::HashMap;

use unbound_ui_layout::{
    Alignment, Arrangement, BaselineLine, ChildAlignment, Constraints, Density, Dp, FillDirection,
    Horizontal, IntrinsicSize, LayoutDirection, LayoutError, LayoutModifier, LayoutResult,
    LayoutTree, LeafMeasure, Measured, NodeId, NodeKind, Size, Vertical,
};

use super::json::Value;

#[derive(Clone, Debug, PartialEq)]
pub struct LeafSpec {
    pub width: i32,
    pub height: i32,
    pub first_baseline: Option<i32>,
    pub last_baseline: Option<i32>,
    /// `[minW, maxW, minH, maxH]`.
    pub intrinsics: Option<[i32; 4]>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NodeSpec {
    pub key: u64,
    pub kind: NodeKind,
    pub leaf: Option<LeafSpec>,
    pub modifiers: Vec<LayoutModifier>,
    pub children: Vec<NodeSpec>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Fixture {
    pub name: String,
    pub density: f32,
    pub font_scale: f32,
    pub direction: LayoutDirection,
    pub constraints: Constraints,
    pub root: NodeSpec,
}

/// Hojas de prueba: miden `constraints.constrain(w, h)`.
#[derive(Default)]
pub struct TestLeaves {
    pub specs: HashMap<u64, LeafSpec>,
}

impl TestLeaves {
    fn spec(&self, key: u64) -> &LeafSpec {
        &self.specs[&key]
    }

    fn intrinsics(&self, key: u64) -> [i32; 4] {
        let s = self.spec(key);
        s.intrinsics
            .unwrap_or([s.width, s.width, s.height, s.height])
    }
}

impl LeafMeasure for TestLeaves {
    fn measure(&mut self, key: u64, c: Constraints) -> Measured {
        let s = self.spec(key);
        Measured {
            size: c.constrain_size(Size::new(s.width, s.height)),
            first_baseline: s.first_baseline,
            last_baseline: s.last_baseline,
        }
    }

    fn min_intrinsic_width(&mut self, key: u64, _height: i32) -> i32 {
        self.intrinsics(key)[0]
    }

    fn max_intrinsic_width(&mut self, key: u64, _height: i32) -> i32 {
        self.intrinsics(key)[1]
    }

    fn min_intrinsic_height(&mut self, key: u64, _width: i32) -> i32 {
        self.intrinsics(key)[2]
    }

    fn max_intrinsic_height(&mut self, key: u64, _width: i32) -> i32 {
        self.intrinsics(key)[3]
    }
}

impl NodeSpec {
    pub fn add_to(&self, tree: &mut LayoutTree, leaves: &mut TestLeaves) -> NodeId {
        let id = tree.add(self.key, self.kind, self.modifiers.clone());
        if let Some(l) = &self.leaf {
            leaves.specs.insert(self.key, l.clone());
        }
        for c in &self.children {
            let cid = c.add_to(tree, leaves);
            tree.append_child(id, cid);
        }
        id
    }

    pub fn count(&self) -> usize {
        1 + self.children.iter().map(NodeSpec::count).sum::<usize>()
    }
}

impl Fixture {
    pub fn run(&self) -> Result<LayoutResult, LayoutError> {
        let mut tree = LayoutTree::new();
        let mut leaves = TestLeaves::default();
        let root = self.root.add_to(&mut tree, &mut leaves);
        unbound_ui_layout::layout(
            &tree,
            root,
            self.constraints,
            Density::new(self.density, self.font_scale),
            self.direction,
            &mut leaves,
        )
    }
}

// --- JSON -> modelo -------------------------------------------------------------

pub fn dp(v: Option<&Value>) -> Dp {
    Dp(v.map_or(f32::NAN, Value::as_f32))
}

fn dp0(o: &Value, k: &str) -> Dp {
    match o.get(k) {
        None => Dp(0.0),
        some => dp(some),
    }
}

pub fn horizontal_from(v: &Value) -> Horizontal {
    if let Some(b) = v.get("bias") {
        return Horizontal::Bias(b.as_f32());
    }
    if let Some(b) = v.get("absoluteBias") {
        return Horizontal::AbsoluteBias(b.as_f32());
    }
    match v.as_str().unwrap() {
        "Start" => Horizontal::Start,
        "CenterHorizontally" => Horizontal::CenterHorizontally,
        "End" => Horizontal::End,
        "Left" => Horizontal::Left,
        "Right" => Horizontal::Right,
        s => panic!("alineación horizontal desconocida {s}"),
    }
}

pub fn vertical_from(v: &Value) -> Vertical {
    if let Some(b) = v.get("bias") {
        return Vertical::Bias(b.as_f32());
    }
    match v.as_str().unwrap() {
        "Top" => Vertical::Top,
        "CenterVertically" => Vertical::CenterVertically,
        "Bottom" => Vertical::Bottom,
        s => panic!("alineación vertical desconocida {s}"),
    }
}

pub fn alignment_from(v: &Value) -> Alignment {
    if let Some(b) = v.get("bias") {
        let a = b.as_array();
        return Alignment::Bias {
            horizontal: a[0].as_f32(),
            vertical: a[1].as_f32(),
        };
    }
    if let Some(b) = v.get("absoluteBias") {
        let a = b.as_array();
        return Alignment::AbsoluteBias {
            horizontal: a[0].as_f32(),
            vertical: a[1].as_f32(),
        };
    }
    match v.as_str().unwrap() {
        "TopStart" => Alignment::TopStart,
        "TopCenter" => Alignment::TopCenter,
        "TopEnd" => Alignment::TopEnd,
        "CenterStart" => Alignment::CenterStart,
        "Center" => Alignment::Center,
        "CenterEnd" => Alignment::CenterEnd,
        "BottomStart" => Alignment::BottomStart,
        "BottomCenter" => Alignment::BottomCenter,
        "BottomEnd" => Alignment::BottomEnd,
        "TopLeft" => Alignment::TopLeft,
        "TopRight" => Alignment::TopRight,
        "CenterLeft" => Alignment::CenterLeft,
        "CenterRight" => Alignment::CenterRight,
        "BottomLeft" => Alignment::BottomLeft,
        "BottomRight" => Alignment::BottomRight,
        s => panic!("alineación desconocida {s}"),
    }
}

pub fn arrangement_from(v: &Value) -> Arrangement {
    if let Some(s) = v.get("spacedBy") {
        let space = dp(Some(s));
        if let Some(h) = v.get("horizontal") {
            return Arrangement::SpacedByHorizontal(space, horizontal_from(h));
        }
        if let Some(vv) = v.get("vertical") {
            return Arrangement::SpacedByVertical(space, vertical_from(vv));
        }
        return Arrangement::SpacedBy(space);
    }
    if let Some(s) = v.get("absoluteSpacedBy") {
        let space = dp(Some(s));
        if let Some(h) = v.get("horizontal") {
            return Arrangement::AbsoluteSpacedByHorizontal(space, horizontal_from(h));
        }
        if let Some(vv) = v.get("vertical") {
            return Arrangement::AbsoluteSpacedByVertical(space, vertical_from(vv));
        }
        return Arrangement::AbsoluteSpacedBy(space);
    }
    if let Some(h) = v.get("alignedHorizontal") {
        return Arrangement::AlignedHorizontal(horizontal_from(h));
    }
    if let Some(vv) = v.get("alignedVertical") {
        return Arrangement::AlignedVertical(vertical_from(vv));
    }
    if let Some(h) = v.get("absoluteAligned") {
        return Arrangement::AbsoluteAligned(horizontal_from(h));
    }
    match v.as_str().unwrap() {
        "Start" => Arrangement::Start,
        "End" => Arrangement::End,
        "Top" => Arrangement::Top,
        "Bottom" => Arrangement::Bottom,
        "Center" => Arrangement::Center,
        "SpaceEvenly" => Arrangement::SpaceEvenly,
        "SpaceBetween" => Arrangement::SpaceBetween,
        "SpaceAround" => Arrangement::SpaceAround,
        "Absolute.Left" => Arrangement::AbsoluteLeft,
        "Absolute.Center" => Arrangement::AbsoluteCenter,
        "Absolute.Right" => Arrangement::AbsoluteRight,
        "Absolute.SpaceBetween" => Arrangement::AbsoluteSpaceBetween,
        "Absolute.SpaceEvenly" => Arrangement::AbsoluteSpaceEvenly,
        "Absolute.SpaceAround" => Arrangement::AbsoluteSpaceAround,
        s => panic!("disposición desconocida {s}"),
    }
}

fn intrinsic_size(v: Option<&Value>) -> IntrinsicSize {
    match v.and_then(Value::as_str) {
        Some("Min") => IntrinsicSize::Min,
        Some("Max") => IntrinsicSize::Max,
        other => panic!("IntrinsicSize desconocido {other:?}"),
    }
}

fn bool_or(o: &Value, k: &str, default: bool) -> bool {
    o.get(k).map_or(default, Value::as_bool)
}

pub fn modifier_from(o: &Value) -> LayoutModifier {
    let t = o.get("type").and_then(Value::as_str).unwrap();
    match t {
        "padding" => LayoutModifier::Padding {
            start: dp0(o, "start"),
            top: dp0(o, "top"),
            end: dp0(o, "end"),
            bottom: dp0(o, "bottom"),
        },
        "absolutePadding" => LayoutModifier::AbsolutePadding {
            left: dp0(o, "left"),
            top: dp0(o, "top"),
            right: dp0(o, "right"),
            bottom: dp0(o, "bottom"),
        },
        "size" => LayoutModifier::Size {
            min_width: dp(o.get("minWidth")),
            max_width: dp(o.get("maxWidth")),
            min_height: dp(o.get("minHeight")),
            max_height: dp(o.get("maxHeight")),
            enforce_incoming: bool_or(o, "enforceIncoming", true),
        },
        "fillMaxWidth" | "fillMaxHeight" | "fillMaxSize" => LayoutModifier::Fill {
            direction: match t {
                "fillMaxWidth" => FillDirection::Horizontal,
                "fillMaxHeight" => FillDirection::Vertical,
                _ => FillDirection::Both,
            },
            fraction: o.get("fraction").unwrap().as_f32(),
        },
        "wrapContentWidth" => LayoutModifier::WrapContentWidth {
            align: horizontal_from(o.get("align").unwrap()),
            unbounded: bool_or(o, "unbounded", false),
        },
        "wrapContentHeight" => LayoutModifier::WrapContentHeight {
            align: vertical_from(o.get("align").unwrap()),
            unbounded: bool_or(o, "unbounded", false),
        },
        "wrapContentSize" => LayoutModifier::WrapContentSize {
            align: alignment_from(o.get("align").unwrap()),
            unbounded: bool_or(o, "unbounded", false),
        },
        "defaultMinSize" => LayoutModifier::DefaultMinSize {
            min_width: dp(o.get("minWidth")),
            min_height: dp(o.get("minHeight")),
        },
        "offset" => LayoutModifier::Offset {
            x: dp0(o, "x"),
            y: dp0(o, "y"),
        },
        "absoluteOffset" => LayoutModifier::AbsoluteOffset {
            x: dp0(o, "x"),
            y: dp0(o, "y"),
        },
        "aspectRatio" => LayoutModifier::AspectRatio {
            ratio: o.get("ratio").unwrap().as_f32(),
            match_height_constraints_first: bool_or(o, "matchHeightConstraintsFirst", false),
        },
        "intrinsicWidth" => LayoutModifier::IntrinsicWidth {
            size: intrinsic_size(o.get("size")),
            enforce_incoming: bool_or(o, "enforceIncoming", true),
        },
        "intrinsicHeight" => LayoutModifier::IntrinsicHeight {
            size: intrinsic_size(o.get("size")),
            enforce_incoming: bool_or(o, "enforceIncoming", true),
        },
        "verticalScroll" => LayoutModifier::VerticalScroll,
        "horizontalScroll" => LayoutModifier::HorizontalScroll,
        "weight" => LayoutModifier::Weight {
            weight: o.get("weight").unwrap().as_f32(),
            fill: bool_or(o, "fill", true),
        },
        "align" => {
            if let Some(b) = o.get("box") {
                LayoutModifier::Align(ChildAlignment::Box(alignment_from(b)))
            } else if let Some(v) = o.get("vertical") {
                LayoutModifier::Align(ChildAlignment::Vertical(vertical_from(v)))
            } else {
                LayoutModifier::Align(ChildAlignment::Horizontal(horizontal_from(
                    o.get("horizontal").unwrap(),
                )))
            }
        }
        "matchParentSize" => LayoutModifier::MatchParentSize,
        "alignByBaseline" => LayoutModifier::AlignByBaseline,
        "alignBy" => LayoutModifier::AlignBy(match o.get("line").and_then(Value::as_str) {
            Some("Last") => BaselineLine::Last,
            _ => BaselineLine::First,
        }),
        other => panic!("modificador desconocido {other}"),
    }
}

pub fn node_from(v: &Value) -> NodeSpec {
    let key = v.get("key").unwrap().as_i64() as u64;
    let kind_name = v.get("kind").and_then(Value::as_str).unwrap();
    let mut leaf = None;
    let kind = match kind_name {
        "box" => NodeKind::Box {
            content_alignment: v
                .get("contentAlignment")
                .map_or(Alignment::TopStart, alignment_from),
            propagate_min_constraints: bool_or(v, "propagateMinConstraints", false),
        },
        "row" => NodeKind::Row {
            arrangement: v
                .get("arrangement")
                .map_or(Arrangement::Start, arrangement_from),
            vertical_alignment: v
                .get("verticalAlignment")
                .map_or(Vertical::Top, vertical_from),
        },
        "column" => NodeKind::Column {
            arrangement: v
                .get("arrangement")
                .map_or(Arrangement::Top, arrangement_from),
            horizontal_alignment: v
                .get("horizontalAlignment")
                .map_or(Horizontal::Start, horizontal_from),
        },
        "leaf" => {
            leaf = Some(LeafSpec {
                width: v.get("width").unwrap().as_i32(),
                height: v.get("height").unwrap().as_i32(),
                first_baseline: v.get("firstBaseline").map(Value::as_i32),
                last_baseline: v.get("lastBaseline").map(Value::as_i32),
                intrinsics: v.get("intrinsics").map(|a| {
                    let a = a.as_array();
                    [a[0].as_i32(), a[1].as_i32(), a[2].as_i32(), a[3].as_i32()]
                }),
            });
            NodeKind::Leaf
        }
        "spacer" => NodeKind::Spacer,
        "dialogButtons" => NodeKind::DialogButtons {
            main_axis_spacing: Dp(v.get("mainAxisSpacing").unwrap().as_f32()),
            cross_axis_spacing: Dp(v.get("crossAxisSpacing").unwrap().as_f32()),
        },
        other => panic!("tipo de nodo desconocido {other}"),
    };
    NodeSpec {
        key,
        kind,
        leaf,
        modifiers: v
            .get("modifiers")
            .map_or(&[][..], Value::as_array)
            .iter()
            .map(modifier_from)
            .collect(),
        children: v
            .get("children")
            .map_or(&[][..], Value::as_array)
            .iter()
            .map(node_from)
            .collect(),
    }
}

pub fn fixture_from(v: &Value) -> Fixture {
    let c = v.get("constraints").unwrap().as_array();
    Fixture {
        name: v.get("name").and_then(Value::as_str).unwrap().to_string(),
        density: v.get("density").unwrap().as_f32(),
        font_scale: v.get("fontScale").map_or(1.0, Value::as_f32),
        direction: match v.get("layoutDirection").and_then(Value::as_str) {
            Some("Rtl") => LayoutDirection::Rtl,
            _ => LayoutDirection::Ltr,
        },
        constraints: Constraints::new(c[0].as_i32(), c[1].as_i32(), c[2].as_i32(), c[3].as_i32()),
        root: node_from(v.get("root").unwrap()),
    }
}

pub fn fixtures_from_file(text: &str) -> Vec<Fixture> {
    let doc = super::json::parse(text);
    doc.get("fixtures")
        .unwrap()
        .as_array()
        .iter()
        .map(fixture_from)
        .collect()
}

// --- Modelo -> JSON (para el generador aleatorio) -------------------------------

fn dpv(d: Dp) -> Value {
    Value::float(d.0)
}

pub fn horizontal_to(h: Horizontal) -> Value {
    match h {
        Horizontal::Start => Value::str("Start"),
        Horizontal::CenterHorizontally => Value::str("CenterHorizontally"),
        Horizontal::End => Value::str("End"),
        Horizontal::Left => Value::str("Left"),
        Horizontal::Right => Value::str("Right"),
        Horizontal::Bias(b) => Value::obj(vec![("bias", Value::float(b))]),
        Horizontal::AbsoluteBias(b) => Value::obj(vec![("absoluteBias", Value::float(b))]),
    }
}

pub fn vertical_to(v: Vertical) -> Value {
    match v {
        Vertical::Top => Value::str("Top"),
        Vertical::CenterVertically => Value::str("CenterVertically"),
        Vertical::Bottom => Value::str("Bottom"),
        Vertical::Bias(b) => Value::obj(vec![("bias", Value::float(b))]),
    }
}

pub fn alignment_to(a: Alignment) -> Value {
    let s = match a {
        Alignment::TopStart => "TopStart",
        Alignment::TopCenter => "TopCenter",
        Alignment::TopEnd => "TopEnd",
        Alignment::CenterStart => "CenterStart",
        Alignment::Center => "Center",
        Alignment::CenterEnd => "CenterEnd",
        Alignment::BottomStart => "BottomStart",
        Alignment::BottomCenter => "BottomCenter",
        Alignment::BottomEnd => "BottomEnd",
        Alignment::TopLeft => "TopLeft",
        Alignment::TopRight => "TopRight",
        Alignment::CenterLeft => "CenterLeft",
        Alignment::CenterRight => "CenterRight",
        Alignment::BottomLeft => "BottomLeft",
        Alignment::BottomRight => "BottomRight",
        Alignment::Bias {
            horizontal,
            vertical,
        } => {
            return Value::obj(vec![(
                "bias",
                Value::Array(vec![Value::float(horizontal), Value::float(vertical)]),
            )]);
        }
        Alignment::AbsoluteBias {
            horizontal,
            vertical,
        } => {
            return Value::obj(vec![(
                "absoluteBias",
                Value::Array(vec![Value::float(horizontal), Value::float(vertical)]),
            )]);
        }
    };
    Value::str(s)
}

pub fn arrangement_to(a: Arrangement) -> Value {
    let s = match a {
        Arrangement::Start => "Start",
        Arrangement::End => "End",
        Arrangement::Top => "Top",
        Arrangement::Bottom => "Bottom",
        Arrangement::Center => "Center",
        Arrangement::SpaceEvenly => "SpaceEvenly",
        Arrangement::SpaceBetween => "SpaceBetween",
        Arrangement::SpaceAround => "SpaceAround",
        Arrangement::AbsoluteLeft => "Absolute.Left",
        Arrangement::AbsoluteCenter => "Absolute.Center",
        Arrangement::AbsoluteRight => "Absolute.Right",
        Arrangement::AbsoluteSpaceBetween => "Absolute.SpaceBetween",
        Arrangement::AbsoluteSpaceEvenly => "Absolute.SpaceEvenly",
        Arrangement::AbsoluteSpaceAround => "Absolute.SpaceAround",
        Arrangement::SpacedBy(s) => return Value::obj(vec![("spacedBy", dpv(s))]),
        Arrangement::SpacedByHorizontal(s, h) => {
            return Value::obj(vec![("spacedBy", dpv(s)), ("horizontal", horizontal_to(h))]);
        }
        Arrangement::SpacedByVertical(s, v) => {
            return Value::obj(vec![("spacedBy", dpv(s)), ("vertical", vertical_to(v))]);
        }
        Arrangement::AlignedHorizontal(h) => {
            return Value::obj(vec![("alignedHorizontal", horizontal_to(h))]);
        }
        Arrangement::AlignedVertical(v) => {
            return Value::obj(vec![("alignedVertical", vertical_to(v))]);
        }
        Arrangement::AbsoluteSpacedBy(s) => return Value::obj(vec![("absoluteSpacedBy", dpv(s))]),
        Arrangement::AbsoluteSpacedByHorizontal(s, h) => {
            return Value::obj(vec![
                ("absoluteSpacedBy", dpv(s)),
                ("horizontal", horizontal_to(h)),
            ]);
        }
        Arrangement::AbsoluteSpacedByVertical(s, v) => {
            return Value::obj(vec![
                ("absoluteSpacedBy", dpv(s)),
                ("vertical", vertical_to(v)),
            ]);
        }
        Arrangement::AbsoluteAligned(h) => {
            return Value::obj(vec![("absoluteAligned", horizontal_to(h))]);
        }
    };
    Value::str(s)
}

pub fn modifier_to(m: &LayoutModifier) -> Value {
    let ty = |t: &str| ("type", Value::str(t));
    match *m {
        LayoutModifier::Padding {
            start,
            top,
            end,
            bottom,
        } => Value::obj(vec![
            ty("padding"),
            ("start", dpv(start)),
            ("top", dpv(top)),
            ("end", dpv(end)),
            ("bottom", dpv(bottom)),
        ]),
        LayoutModifier::AbsolutePadding {
            left,
            top,
            right,
            bottom,
        } => Value::obj(vec![
            ty("absolutePadding"),
            ("left", dpv(left)),
            ("top", dpv(top)),
            ("right", dpv(right)),
            ("bottom", dpv(bottom)),
        ]),
        LayoutModifier::Size {
            min_width,
            max_width,
            min_height,
            max_height,
            enforce_incoming,
        } => Value::obj(vec![
            ty("size"),
            ("minWidth", dpv(min_width)),
            ("maxWidth", dpv(max_width)),
            ("minHeight", dpv(min_height)),
            ("maxHeight", dpv(max_height)),
            ("enforceIncoming", Value::Bool(enforce_incoming)),
        ]),
        LayoutModifier::Fill {
            direction,
            fraction,
        } => Value::obj(vec![
            ty(match direction {
                FillDirection::Horizontal => "fillMaxWidth",
                FillDirection::Vertical => "fillMaxHeight",
                FillDirection::Both => "fillMaxSize",
            }),
            ("fraction", Value::float(fraction)),
        ]),
        LayoutModifier::WrapContentWidth { align, unbounded } => Value::obj(vec![
            ty("wrapContentWidth"),
            ("align", horizontal_to(align)),
            ("unbounded", Value::Bool(unbounded)),
        ]),
        LayoutModifier::WrapContentHeight { align, unbounded } => Value::obj(vec![
            ty("wrapContentHeight"),
            ("align", vertical_to(align)),
            ("unbounded", Value::Bool(unbounded)),
        ]),
        LayoutModifier::WrapContentSize { align, unbounded } => Value::obj(vec![
            ty("wrapContentSize"),
            ("align", alignment_to(align)),
            ("unbounded", Value::Bool(unbounded)),
        ]),
        LayoutModifier::DefaultMinSize {
            min_width,
            min_height,
        } => Value::obj(vec![
            ty("defaultMinSize"),
            ("minWidth", dpv(min_width)),
            ("minHeight", dpv(min_height)),
        ]),
        LayoutModifier::Offset { x, y } => {
            Value::obj(vec![ty("offset"), ("x", dpv(x)), ("y", dpv(y))])
        }
        LayoutModifier::AbsoluteOffset { x, y } => {
            Value::obj(vec![ty("absoluteOffset"), ("x", dpv(x)), ("y", dpv(y))])
        }
        LayoutModifier::AspectRatio {
            ratio,
            match_height_constraints_first,
        } => Value::obj(vec![
            ty("aspectRatio"),
            ("ratio", Value::float(ratio)),
            (
                "matchHeightConstraintsFirst",
                Value::Bool(match_height_constraints_first),
            ),
        ]),
        LayoutModifier::IntrinsicWidth {
            size,
            enforce_incoming,
        } => Value::obj(vec![
            ty("intrinsicWidth"),
            (
                "size",
                Value::str(if size == IntrinsicSize::Min {
                    "Min"
                } else {
                    "Max"
                }),
            ),
            ("enforceIncoming", Value::Bool(enforce_incoming)),
        ]),
        LayoutModifier::IntrinsicHeight {
            size,
            enforce_incoming,
        } => Value::obj(vec![
            ty("intrinsicHeight"),
            (
                "size",
                Value::str(if size == IntrinsicSize::Min {
                    "Min"
                } else {
                    "Max"
                }),
            ),
            ("enforceIncoming", Value::Bool(enforce_incoming)),
        ]),
        LayoutModifier::VerticalScroll => Value::obj(vec![ty("verticalScroll")]),
        LayoutModifier::HorizontalScroll => Value::obj(vec![ty("horizontalScroll")]),
        LayoutModifier::Weight { weight, fill } => Value::obj(vec![
            ty("weight"),
            ("weight", Value::float(weight)),
            ("fill", Value::Bool(fill)),
        ]),
        LayoutModifier::Align(ChildAlignment::Box(a)) => {
            Value::obj(vec![ty("align"), ("box", alignment_to(a))])
        }
        LayoutModifier::Align(ChildAlignment::Vertical(v)) => {
            Value::obj(vec![ty("align"), ("vertical", vertical_to(v))])
        }
        LayoutModifier::Align(ChildAlignment::Horizontal(h)) => {
            Value::obj(vec![ty("align"), ("horizontal", horizontal_to(h))])
        }
        LayoutModifier::MatchParentSize => Value::obj(vec![ty("matchParentSize")]),
        LayoutModifier::AlignByBaseline => Value::obj(vec![ty("alignByBaseline")]),
        LayoutModifier::AlignBy(line) => Value::obj(vec![
            ty("alignBy"),
            (
                "line",
                Value::str(if line == BaselineLine::Last {
                    "Last"
                } else {
                    "First"
                }),
            ),
        ]),
    }
}

pub fn node_to(n: &NodeSpec) -> Value {
    let mut f: Vec<(&str, Value)> = vec![("key", Value::int(n.key as i64))];
    match n.kind {
        NodeKind::Box {
            content_alignment,
            propagate_min_constraints,
        } => {
            f.push(("kind", Value::str("box")));
            f.push(("contentAlignment", alignment_to(content_alignment)));
            f.push((
                "propagateMinConstraints",
                Value::Bool(propagate_min_constraints),
            ));
        }
        NodeKind::Row {
            arrangement,
            vertical_alignment,
        } => {
            f.push(("kind", Value::str("row")));
            f.push(("arrangement", arrangement_to(arrangement)));
            f.push(("verticalAlignment", vertical_to(vertical_alignment)));
        }
        NodeKind::Column {
            arrangement,
            horizontal_alignment,
        } => {
            f.push(("kind", Value::str("column")));
            f.push(("arrangement", arrangement_to(arrangement)));
            f.push(("horizontalAlignment", horizontal_to(horizontal_alignment)));
        }
        NodeKind::Leaf => {
            let l = n.leaf.as_ref().unwrap();
            f.push(("kind", Value::str("leaf")));
            f.push(("width", Value::int(l.width as i64)));
            f.push(("height", Value::int(l.height as i64)));
            if let Some(b) = l.first_baseline {
                f.push(("firstBaseline", Value::int(b as i64)));
            }
            if let Some(b) = l.last_baseline {
                f.push(("lastBaseline", Value::int(b as i64)));
            }
            if let Some(i) = l.intrinsics {
                f.push((
                    "intrinsics",
                    Value::Array(i.iter().map(|&x| Value::int(x as i64)).collect()),
                ));
            }
        }
        NodeKind::Spacer => f.push(("kind", Value::str("spacer"))),
        NodeKind::DialogButtons {
            main_axis_spacing,
            cross_axis_spacing,
        } => {
            f.push(("kind", Value::str("dialogButtons")));
            f.push(("mainAxisSpacing", Value::float(main_axis_spacing.0)));
            f.push(("crossAxisSpacing", Value::float(cross_axis_spacing.0)));
        }
        // El oráculo de la medida de listas está en las pruebas de lazy.
        NodeKind::LazyColumn { .. } => unreachable!("las fijaciones no generan listas perezosas"),
    }
    if !n.modifiers.is_empty() {
        f.push((
            "modifiers",
            Value::Array(n.modifiers.iter().map(modifier_to).collect()),
        ));
    }
    if !n.children.is_empty() {
        f.push((
            "children",
            Value::Array(n.children.iter().map(node_to).collect()),
        ));
    }
    Value::obj(f)
}

fn constraint_to(v: i32) -> Value {
    if v == Constraints::INFINITY {
        Value::str("inf")
    } else {
        Value::int(v as i64)
    }
}

pub fn fixture_to(f: &Fixture) -> Value {
    Value::obj(vec![
        ("name", Value::str(&f.name)),
        ("density", Value::float(f.density)),
        ("fontScale", Value::float(f.font_scale)),
        (
            "layoutDirection",
            Value::str(if f.direction == LayoutDirection::Rtl {
                "Rtl"
            } else {
                "Ltr"
            }),
        ),
        (
            "constraints",
            Value::Array(vec![
                constraint_to(f.constraints.min_width),
                constraint_to(f.constraints.max_width),
                constraint_to(f.constraints.min_height),
                constraint_to(f.constraints.max_height),
            ]),
        ),
        ("root", node_to(&f.root)),
    ])
}

/// Un archivo de casos, un caso por línea.
pub fn fixtures_to_file(fixtures: &[Fixture]) -> String {
    let mut s = String::from("{\"fixtures\": [\n");
    for (i, f) in fixtures.iter().enumerate() {
        s.push_str(&super::json::to_string(&fixture_to(f)));
        if i + 1 < fixtures.len() {
            s.push(',');
        }
        s.push('\n');
    }
    s.push_str("]}\n");
    s
}
