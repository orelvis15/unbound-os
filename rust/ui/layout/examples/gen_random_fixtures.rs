//! Generador determinista de árboles aleatorios para la prueba de paridad.
//!
//! `cargo run -p unbound-ui-layout --example gen_random_fixtures -- <dir> [semilla] [árboles]`
//!
//! Escribe `random_NN.json` (100 árboles por archivo) en `<dir>` con el
//! formato de `tests/common/fixture.rs`. La misma semilla produce siempre los
//! mismos archivos (PRNG propio, sin dependencias). Los árboles combinan
//! contenedores, hojas, espaciadores y todos los modificadores, cada uno en
//! el ámbito donde Compose lo permite; los casos en que Compose lanza una
//! excepción (p. ej. scroll dentro de scroll) también cuentan.

#[path = "../tests/common/mod.rs"]
mod common;

use std::fs;
use std::path::PathBuf;

use common::fixture::{Fixture, LeafSpec, NodeSpec, fixtures_to_file};
use unbound_ui_layout::{
    Alignment, Arrangement, BaselineLine, ChildAlignment, Constraints, Dp, FillDirection,
    Horizontal, IntrinsicSize, LayoutDirection, LayoutModifier, NodeKind, Vertical,
};

const PER_FILE: usize = 100;
const DENSITIES: [f32; 9] = [1.0, 1.5, 2.0, 2.625, 2.75, 3.0, 3.5, 1.3312501, 0.75];

/// SplitMix64.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }

    fn range(&mut self, lo: i32, hi: i32) -> i32 {
        lo + self.below((hi - lo + 1) as u64) as i32
    }

    fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }

    fn pick<T: Copy>(&mut self, items: &[T]) -> T {
        items[self.below(items.len() as u64) as usize]
    }

    /// Dp con hasta dos decimales, a veces entero.
    fn dp(&mut self, max: i32) -> Dp {
        if self.chance(50) {
            Dp(self.range(0, max) as f32)
        } else {
            let hundredths = self.range(0, max * 100);
            // Texto corto para que Kotlin y Rust lean el mismo f32.
            Dp(format!("{}.{:02}", hundredths / 100, hundredths % 100)
                .parse()
                .unwrap())
        }
    }

    fn dp_or_unspecified(&mut self, max: i32) -> Dp {
        if self.chance(35) {
            Dp::UNSPECIFIED
        } else {
            self.dp(max)
        }
    }

    fn fraction(&mut self) -> f32 {
        self.pick(&[1.0, 1.0, 0.5, 0.33, 0.25, 0.75, 0.9, 0.1, 0.0])
    }

    fn horizontal(&mut self) -> Horizontal {
        match self.below(9) {
            0 | 1 => Horizontal::Start,
            2 | 3 => Horizontal::CenterHorizontally,
            4 => Horizontal::End,
            5 => Horizontal::Left,
            6 => Horizontal::Right,
            7 => Horizontal::Bias(self.pick(&[-0.5, 0.3, 0.75, -1.0])),
            _ => Horizontal::AbsoluteBias(self.pick(&[-0.25, 0.6])),
        }
    }

    fn vertical(&mut self) -> Vertical {
        match self.below(7) {
            0 | 1 => Vertical::Top,
            2 | 3 => Vertical::CenterVertically,
            4 | 5 => Vertical::Bottom,
            _ => Vertical::Bias(self.pick(&[-0.5, 0.3, 0.8])),
        }
    }

    fn alignment(&mut self) -> Alignment {
        match self.below(18) {
            0 => Alignment::TopStart,
            1 => Alignment::TopCenter,
            2 => Alignment::TopEnd,
            3 => Alignment::CenterStart,
            4 => Alignment::Center,
            5 => Alignment::CenterEnd,
            6 => Alignment::BottomStart,
            7 => Alignment::BottomCenter,
            8 => Alignment::BottomEnd,
            9 => Alignment::TopLeft,
            10 => Alignment::TopRight,
            11 => Alignment::CenterLeft,
            12 => Alignment::CenterRight,
            13 => Alignment::BottomLeft,
            14 => Alignment::BottomRight,
            15 => Alignment::Bias {
                horizontal: self.pick(&[-0.3, 0.5, 1.0]),
                vertical: self.pick(&[0.2, -0.9]),
            },
            16 => Alignment::AbsoluteBias {
                horizontal: self.pick(&[0.4, -0.6]),
                vertical: self.pick(&[0.1, 0.7]),
            },
            _ => Alignment::TopStart,
        }
    }

    fn row_arrangement(&mut self) -> Arrangement {
        match self.below(20) {
            0..=3 => Arrangement::Start,
            4 => Arrangement::End,
            5 => Arrangement::Center,
            6 => Arrangement::SpaceEvenly,
            7 => Arrangement::SpaceBetween,
            8 => Arrangement::SpaceAround,
            9 => Arrangement::AbsoluteLeft,
            10 => Arrangement::AbsoluteCenter,
            11 => Arrangement::AbsoluteRight,
            12 => Arrangement::AbsoluteSpaceBetween,
            13 => Arrangement::AbsoluteSpaceEvenly,
            14 => Arrangement::AbsoluteSpaceAround,
            15 => Arrangement::SpacedBy(self.dp(12)),
            16 => Arrangement::SpacedByHorizontal(self.dp(12), self.horizontal()),
            17 => Arrangement::AbsoluteSpacedBy(self.dp(12)),
            18 => Arrangement::AbsoluteSpacedByHorizontal(self.dp(12), self.horizontal()),
            _ => {
                if self.chance(50) {
                    Arrangement::AlignedHorizontal(self.horizontal())
                } else {
                    Arrangement::AbsoluteAligned(self.horizontal())
                }
            }
        }
    }

    fn column_arrangement(&mut self) -> Arrangement {
        match self.below(13) {
            0..=3 => Arrangement::Top,
            4 => Arrangement::Bottom,
            5 => Arrangement::Center,
            6 => Arrangement::SpaceEvenly,
            7 => Arrangement::SpaceBetween,
            8 => Arrangement::SpaceAround,
            9 => Arrangement::SpacedBy(self.dp(12)),
            10 => Arrangement::SpacedByVertical(self.dp(12), self.vertical()),
            11 => Arrangement::AbsoluteSpacedByVertical(self.dp(12), self.vertical()),
            _ => Arrangement::AlignedVertical(self.vertical()),
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Parent {
    Root,
    Box,
    Row,
    Column,
}

struct Gen {
    rng: Rng,
    nodes: usize,
    max_nodes: usize,
}

impl Gen {
    fn modifier(&mut self, parent: Parent, container: bool) -> LayoutModifier {
        let r = &mut self.rng;
        // Modificadores de datos del padre según el ámbito; a veces de otro
        // ámbito (Kotlin lo permite si el `Modifier` se capturó fuera).
        if r.chance(22) {
            let scope = if r.chance(10) {
                r.pick(&[Parent::Box, Parent::Row, Parent::Column])
            } else {
                parent
            };
            match scope {
                Parent::Box => {
                    return if r.chance(25) {
                        LayoutModifier::MatchParentSize
                    } else {
                        LayoutModifier::Align(ChildAlignment::Box(r.alignment()))
                    };
                }
                Parent::Row => {
                    return match r.below(5) {
                        0 | 1 => LayoutModifier::Weight {
                            weight: r.pick(&[1.0, 2.0, 0.5, 0.33, 3.7]),
                            fill: r.chance(70),
                        },
                        2 => LayoutModifier::Align(ChildAlignment::Vertical(r.vertical())),
                        3 => LayoutModifier::AlignByBaseline,
                        _ => LayoutModifier::AlignBy(if r.chance(50) {
                            BaselineLine::First
                        } else {
                            BaselineLine::Last
                        }),
                    };
                }
                Parent::Column => {
                    return if r.chance(60) {
                        LayoutModifier::Weight {
                            weight: r.pick(&[1.0, 2.0, 0.5, 0.25]),
                            fill: r.chance(70),
                        }
                    } else {
                        LayoutModifier::Align(ChildAlignment::Horizontal(r.horizontal()))
                    };
                }
                Parent::Root => {}
            }
        }
        let choices = if container && r.chance(15) { 22 } else { 20 };
        match r.below(choices) {
            0..=2 => LayoutModifier::Padding {
                start: r.dp(16),
                top: r.dp(16),
                end: r.dp(16),
                bottom: r.dp(16),
            },
            3 => LayoutModifier::AbsolutePadding {
                left: r.dp(16),
                top: r.dp(16),
                right: r.dp(16),
                bottom: r.dp(16),
            },
            4..=6 => {
                let w = r.dp(150);
                let h = r.dp(150);
                match r.below(4) {
                    0 => LayoutModifier::size_wh(w, h),
                    1 => LayoutModifier::width(w),
                    2 => LayoutModifier::height(h),
                    _ => LayoutModifier::required_size_wh(w, h),
                }
            }
            7 => LayoutModifier::Size {
                min_width: r.dp_or_unspecified(80),
                max_width: r.dp_or_unspecified(200),
                min_height: r.dp_or_unspecified(80),
                max_height: r.dp_or_unspecified(200),
                enforce_incoming: r.chance(70),
            },
            8 | 9 => LayoutModifier::Fill {
                direction: r.pick(&[
                    FillDirection::Horizontal,
                    FillDirection::Vertical,
                    FillDirection::Both,
                ]),
                fraction: r.fraction(),
            },
            10 => LayoutModifier::WrapContentWidth {
                align: r.horizontal(),
                unbounded: r.chance(20),
            },
            11 => LayoutModifier::WrapContentHeight {
                align: r.vertical(),
                unbounded: r.chance(20),
            },
            12 => LayoutModifier::WrapContentSize {
                align: r.alignment(),
                unbounded: r.chance(20),
            },
            13 => LayoutModifier::DefaultMinSize {
                min_width: r.dp_or_unspecified(90),
                min_height: r.dp_or_unspecified(90),
            },
            14 => {
                let x = Dp(r.dp(20).0 * if r.chance(30) { -1.0 } else { 1.0 });
                let y = Dp(r.dp(20).0 * if r.chance(30) { -1.0 } else { 1.0 });
                if r.chance(50) {
                    LayoutModifier::Offset { x, y }
                } else {
                    LayoutModifier::AbsoluteOffset { x, y }
                }
            }
            15 | 16 => LayoutModifier::AspectRatio {
                ratio: r.pick(&[1.0, 2.0, 0.5, 1.7777, 0.75, 3.0]),
                match_height_constraints_first: r.chance(30),
            },
            17 => LayoutModifier::IntrinsicWidth {
                size: r.pick(&[IntrinsicSize::Min, IntrinsicSize::Max]),
                enforce_incoming: r.chance(75),
            },
            18 => LayoutModifier::IntrinsicHeight {
                size: r.pick(&[IntrinsicSize::Min, IntrinsicSize::Max]),
                enforce_incoming: r.chance(75),
            },
            19 => LayoutModifier::Padding {
                start: r.dp(4),
                top: Dp(0.0),
                end: Dp(0.0),
                bottom: r.dp(4),
            },
            20 => LayoutModifier::VerticalScroll,
            _ => LayoutModifier::HorizontalScroll,
        }
    }

    fn modifiers(&mut self, parent: Parent, container: bool) -> Vec<LayoutModifier> {
        let count = match self.rng.below(10) {
            0..=2 => 0,
            3..=5 => 1,
            6..=7 => 2,
            8 => 3,
            _ => 5,
        };
        let mut mods: Vec<_> = (0..count)
            .map(|_| self.modifier(parent, container))
            .collect();
        // Como en el núcleo, a veces el scroll va al final de la cadena.
        if container && self.rng.chance(4) {
            mods.push(if self.rng.chance(60) {
                LayoutModifier::VerticalScroll
            } else {
                LayoutModifier::HorizontalScroll
            });
        }
        mods
    }

    fn node(&mut self, parent: Parent, depth: u32) -> NodeSpec {
        self.nodes += 1;
        // La raíz siempre es un contenedor; la probabilidad baja con la
        // profundidad para que haya árboles anchos y profundos.
        let container_chance = if depth >= 6 || self.nodes >= self.max_nodes {
            0
        } else {
            [100, 70, 50, 38, 25, 15][depth as usize]
        };
        let r = self.rng.below(100);
        if r < container_chance {
            let kind = match self.rng.below(3) {
                0 => NodeKind::Box {
                    content_alignment: self.rng.alignment(),
                    propagate_min_constraints: self.rng.chance(20),
                },
                1 => NodeKind::Row {
                    arrangement: self.rng.row_arrangement(),
                    vertical_alignment: self.rng.vertical(),
                },
                _ => NodeKind::Column {
                    arrangement: self.rng.column_arrangement(),
                    horizontal_alignment: self.rng.horizontal(),
                },
            };
            let me = match kind {
                NodeKind::Box { .. } => Parent::Box,
                NodeKind::Row { .. } => Parent::Row,
                _ => Parent::Column,
            };
            let modifiers = self.modifiers(parent, true);
            let count = if self.rng.chance(8) {
                0
            } else {
                self.rng.range(1, 5)
            };
            let mut children = Vec::new();
            for _ in 0..count {
                if self.nodes >= self.max_nodes {
                    break;
                }
                children.push(self.node(me, depth + 1));
            }
            NodeSpec {
                key: 0,
                kind,
                leaf: None,
                modifiers,
                children,
            }
        } else if r < container_chance + 8 {
            NodeSpec {
                key: 0,
                kind: NodeKind::Spacer,
                leaf: None,
                modifiers: self.modifiers(parent, false),
                children: Vec::new(),
            }
        } else {
            let width = self.rng.range(0, 120);
            let height = self.rng.range(0, 90);
            let baseline = |rng: &mut Rng| {
                if rng.chance(55) {
                    Some(rng.range(0, height.max(1)))
                } else {
                    None
                }
            };
            let first_baseline = baseline(&mut self.rng);
            let last_baseline = baseline(&mut self.rng);
            let intrinsics = if self.rng.chance(30) {
                let min_w = self.rng.range(0, width);
                let min_h = self.rng.range(0, height);
                Some([min_w, width, min_h, height + self.rng.range(0, 30)])
            } else {
                None
            };
            NodeSpec {
                key: 0,
                kind: NodeKind::Leaf,
                leaf: Some(LeafSpec {
                    width,
                    height,
                    first_baseline,
                    last_baseline,
                    intrinsics,
                }),
                modifiers: self.modifiers(parent, false),
                children: Vec::new(),
            }
        }
    }
}

fn number(node: &mut NodeSpec, next: &mut u64) {
    *next += 1;
    node.key = *next;
    for c in &mut node.children {
        number(c, next);
    }
}

fn root_constraints(rng: &mut Rng) -> Constraints {
    let bounded = |rng: &mut Rng| rng.range(0, 400);
    match rng.below(10) {
        0 => Constraints::new(0, Constraints::INFINITY, 0, Constraints::INFINITY),
        1 => Constraints::new(0, bounded(rng), 0, Constraints::INFINITY),
        2 => Constraints::new(0, Constraints::INFINITY, 0, bounded(rng)),
        3 => {
            let w = bounded(rng);
            let h = bounded(rng);
            Constraints::fixed(w, h)
        }
        4 => {
            let max_w = bounded(rng);
            let max_h = bounded(rng);
            Constraints::new(rng.range(0, max_w), max_w, rng.range(0, max_h), max_h)
        }
        _ => Constraints::new(0, bounded(rng), 0, bounded(rng)),
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let dir = PathBuf::from(
        args.next()
            .expect("uso: gen_random_fixtures <dir> [semilla] [árboles]"),
    );
    let seed: u64 = args.next().map_or(0x5EED_1A70_u64, |s| s.parse().unwrap());
    let count: usize = args.next().map_or(2000, |s| s.parse().unwrap());
    fs::create_dir_all(&dir).unwrap();
    let mut rng = Rng(seed);
    let mut fixtures = Vec::new();
    for i in 0..count {
        let mut g = Gen {
            rng: Rng(rng.next()),
            nodes: 0,
            max_nodes: 6 + (i % 10) * 6,
        };
        let mut root = g.node(Parent::Root, 0);
        number(&mut root, &mut 0);
        let r = &mut g.rng;
        let density = if r.chance(85) {
            r.pick(&DENSITIES)
        } else {
            r.range(50, 400) as f32 / 100.0
        };
        let constraints = root_constraints(r);
        fixtures.push(Fixture {
            name: format!("random_{seed:x}_{i}"),
            density,
            font_scale: if r.chance(80) { 1.0 } else { 1.3 },
            direction: if r.chance(30) {
                LayoutDirection::Rtl
            } else {
                LayoutDirection::Ltr
            },
            constraints,
            root,
        });
    }
    for (n, chunk) in fixtures.chunks(PER_FILE).enumerate() {
        let path = dir.join(format!("random_{n:02}.json"));
        fs::write(&path, fixtures_to_file(chunk)).unwrap();
    }
    println!(
        "{} árboles en {} archivos (semilla {seed:#x})",
        fixtures.len(),
        fixtures.len().div_ceil(PER_FILE)
    );
}
