//! Medida y colocación del árbol publicado con `unbound-ui-layout` (semántica
//! de Compose foundation-layout). Las hojas las mide el anfitrión.
//!
//! Correspondencia con Compose:
//!
//! | unbound-ui            | Compose                                         |
//! |-----------------------|-------------------------------------------------|
//! | `Column`              | `Column(verticalArrangement, horizontalAlignment)` |
//! | `Row`                 | `Row(horizontalArrangement, verticalAlignment)` |
//! | `Box`                 | `Box(contentAlignment)`                         |
//! | `VerticalScroll`      | `Column(modifier.verticalScroll(state))`        |
//! | `Spacer`              | `Spacer(modifier)`                              |
//! | `Text`/`Button`/`Switch`/`Radio` | hoja medida por la vista de Android   |
//!
//! La vista de cada nodo ocupa su rectángulo interior (tras todos los
//! modificadores); fondo, clic y semántica se aplican ahí, como
//! `Modifier.<diseño…>.background().clickable()` en Compose. En un nodo con
//! desplazamiento, la vista ocupa la ventana visible y su contenido mide el
//! rectángulo interior completo.

use unbound_ui::{
    Alignment, Arrangement, ContainerParams, Horizontal, Kind, Mod, NodeId, Tree, Vertical,
};
use unbound_ui_layout as lay;

use crate::window::Screen;

/// Infinito de Compose (`Constraints.Infinity`), igual que `Integer.MAX_VALUE`.
pub const INFINITY: i32 = lay::Constraints::INFINITY;

/// Medida de una hoja hecha por el anfitrión.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct LeafSize {
    pub width: i32,
    pub height: i32,
    pub first_baseline: Option<i32>,
    pub last_baseline: Option<i32>,
}

/// Qué intrínseca se pide (como `IntrinsicMeasurable`).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Intrinsic {
    MinWidth = 0,
    MaxWidth = 1,
    MinHeight = 2,
    MaxHeight = 3,
}

/// Medición de hojas por el anfitrión (en Android, la vista nativa).
pub trait LeafHost {
    /// `c` = `[min_w, max_w, min_h, max_h]` en píxeles.
    fn measure(&mut self, id: u64, c: [i32; 4]) -> LeafSize;
    fn intrinsic(&mut self, id: u64, which: Intrinsic, value: i32) -> i32;
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct LayoutParams {
    /// `[min_w, max_w, min_h, max_h]` para la raíz.
    pub constraints: [i32; 4],
    pub screen: Screen,
}

/// Memoria reutilizada entre pasadas (árbol de diseño y motor).
#[derive(Default)]
pub struct LayoutState {
    tree: lay::LayoutTree,
    layouter: lay::Layouter,
}

/// Entradas por nodo en la salida: índice, generación, x, y, ancho, alto,
/// ancho y alto del contenido.
pub const STRIDE: usize = 8;

fn h(a: Horizontal) -> lay::Horizontal {
    match a {
        Horizontal::Start => lay::Horizontal::Start,
        Horizontal::CenterHorizontally => lay::Horizontal::CenterHorizontally,
        Horizontal::End => lay::Horizontal::End,
    }
}

fn v(a: Vertical) -> lay::Vertical {
    match a {
        Vertical::Top => lay::Vertical::Top,
        Vertical::CenterVertically => lay::Vertical::CenterVertically,
        Vertical::Bottom => lay::Vertical::Bottom,
    }
}

fn align2(a: Alignment) -> lay::Alignment {
    match a {
        Alignment::TopStart => lay::Alignment::TopStart,
        Alignment::TopCenter => lay::Alignment::TopCenter,
        Alignment::TopEnd => lay::Alignment::TopEnd,
        Alignment::CenterStart => lay::Alignment::CenterStart,
        Alignment::Center => lay::Alignment::Center,
        Alignment::CenterEnd => lay::Alignment::CenterEnd,
        Alignment::BottomStart => lay::Alignment::BottomStart,
        Alignment::BottomCenter => lay::Alignment::BottomCenter,
        Alignment::BottomEnd => lay::Alignment::BottomEnd,
    }
}

fn dp(d: unbound_ui::Dp) -> lay::Dp {
    lay::Dp(d.0)
}

/// `Arrangement` del eje principal: en columnas `Start`/`End` son `Top`/`Bottom`.
fn arrangement(a: Arrangement, vertical: bool) -> lay::Arrangement {
    match a {
        Arrangement::Start if vertical => lay::Arrangement::Top,
        Arrangement::Start => lay::Arrangement::Start,
        Arrangement::End if vertical => lay::Arrangement::Bottom,
        Arrangement::End => lay::Arrangement::End,
        Arrangement::Center => lay::Arrangement::Center,
        Arrangement::SpaceBetween => lay::Arrangement::SpaceBetween,
        Arrangement::SpaceAround => lay::Arrangement::SpaceAround,
        Arrangement::SpaceEvenly => lay::Arrangement::SpaceEvenly,
        Arrangement::SpacedBy(d) => lay::Arrangement::SpacedBy(dp(d)),
    }
}

fn kind(k: Kind, p: &ContainerParams) -> lay::NodeKind {
    match k {
        Kind::Column | Kind::VerticalScroll => lay::NodeKind::Column {
            arrangement: arrangement(p.arrangement, true),
            horizontal_alignment: h(p.horizontal),
        },
        Kind::Row => lay::NodeKind::Row {
            arrangement: arrangement(p.arrangement, false),
            vertical_alignment: v(p.vertical),
        },
        Kind::Box => lay::NodeKind::Box {
            content_alignment: align2(p.content_alignment),
            propagate_min_constraints: p.propagate_min_constraints,
        },
        // Raíz de su propia pasada: `DialogLayout` coloca cada hijo arriba a la
        // izquierda y mide lo que mida el mayor, como un `Box()`.
        Kind::Dialog => lay::NodeKind::BOX,
        // AlertDialog.kt (material3 1.4.0): ButtonsMainAxisSpacing y
        // ButtonsCrossAxisSpacing.
        Kind::DialogButtons => lay::NodeKind::DialogButtons {
            main_axis_spacing: lay::Dp(8.0),
            cross_axis_spacing: lay::Dp(12.0),
        },
        Kind::Spacer => lay::NodeKind::Spacer,
        Kind::LazyColumn => lay::NodeKind::LazyColumn {
            first: p.lazy.as_ref().map_or(0, |l| l.first),
        },
        // La imagen la mide el anfitrión con el tamaño propio del dibujo
        // (`Modifier.paint(sizeToIntrinsics = true)`).
        Kind::Text | Kind::Button | Kind::Switch | Kind::Radio | Kind::TextField | Kind::Image => {
            lay::NodeKind::Leaf
        }
    }
}

fn size_mod(min_w: lay::Dp, max_w: lay::Dp, min_h: lay::Dp, max_h: lay::Dp) -> lay::LayoutModifier {
    lay::LayoutModifier::Size {
        min_width: min_w,
        max_width: max_w,
        min_height: min_h,
        max_height: max_h,
        enforce_incoming: true,
    }
}

fn modifiers(chain: &[Mod], k: Kind, out: &mut Vec<lay::LayoutModifier>) {
    use lay::LayoutModifier as L;
    let u = lay::Dp::UNSPECIFIED;
    for m in chain {
        out.push(match *m {
            Mod::Padding {
                start,
                top,
                end,
                bottom,
            } => L::Padding {
                start: dp(start),
                top: dp(top),
                end: dp(end),
                bottom: dp(bottom),
            },
            Mod::Width(w) => size_mod(dp(w), dp(w), u, u),
            Mod::Height(hh) => size_mod(u, u, dp(hh), dp(hh)),
            Mod::Size(w, hh) => size_mod(dp(w), dp(w), dp(hh), dp(hh)),
            Mod::SizeIn {
                min_width,
                max_width,
                min_height,
                max_height,
            } => size_mod(
                min_width.map_or(u, dp),
                max_width.map_or(u, dp),
                min_height.map_or(u, dp),
                max_height.map_or(u, dp),
            ),
            Mod::FillMaxWidth(f) => L::Fill {
                direction: lay::FillDirection::Horizontal,
                fraction: f,
            },
            Mod::FillMaxHeight(f) => L::Fill {
                direction: lay::FillDirection::Vertical,
                fraction: f,
            },
            Mod::FillMaxSize(f) => L::Fill {
                direction: lay::FillDirection::Both,
                fraction: f,
            },
            Mod::WrapContentWidth(a) => L::WrapContentWidth {
                align: h(a),
                unbounded: false,
            },
            Mod::WrapContentHeight(a) => L::WrapContentHeight {
                align: v(a),
                unbounded: false,
            },
            Mod::Offset(x, y) => L::Offset { x: dp(x), y: dp(y) },
            Mod::AspectRatio(r) => L::AspectRatio {
                ratio: r,
                match_height_constraints_first: false,
            },
            Mod::Weight { weight, fill } => L::Weight { weight, fill },
            Mod::AlignHorizontal(a) => L::Align(h(a).into()),
            Mod::AlignVertical(a) => L::Align(v(a).into()),
            Mod::Align(a) => L::Align(align2(a).into()),
        });
    }
    if k == Kind::VerticalScroll {
        // Siempre el último: la ventana visible es el último coordinador.
        out.push(L::VerticalScroll);
    }
}

/// Construye el árbol de diseño desde `id` y devuelve su nodo. Los diálogos
/// que cuelgan de él no entran: cada uno se mide en su propia pasada.
fn build<M: Clone + 'static>(tree: &Tree<M>, id: NodeId, lt: &mut lay::LayoutTree) -> lay::NodeId {
    let k = tree.kind(id).expect("nodo vivo");
    let (chain, params) = tree.layout_data(id).expect("nodo vivo");
    let mut mods = Vec::with_capacity(chain.0.len() + 1);
    // El `modifier` de un diálogo no tiene a quién aplicarse (en Compose,
    // `Dialog` no lo recibe): la raíz de su pasada no lleva modificadores.
    if k != Kind::Dialog {
        modifiers(&chain.0, k, &mut mods);
    }
    let node = lt.add(id.to_u64(), kind(k, params), mods);
    for c in tree.children(id) {
        if tree.kind(*c) == Some(Kind::Dialog) {
            continue;
        }
        let child = build(tree, *c, lt);
        lt.append_child(node, child);
    }
    node
}

struct Leaves<'a>(&'a mut dyn LeafHost);

impl lay::LeafMeasure for Leaves<'_> {
    fn measure(&mut self, key: u64, c: lay::Constraints) -> lay::Measured {
        let s = self
            .0
            .measure(key, [c.min_width, c.max_width, c.min_height, c.max_height]);
        lay::Measured {
            size: lay::Size::new(s.width, s.height),
            first_baseline: s.first_baseline,
            last_baseline: s.last_baseline,
        }
    }
    fn min_intrinsic_width(&mut self, key: u64, height: i32) -> i32 {
        self.0.intrinsic(key, Intrinsic::MinWidth, height)
    }
    fn max_intrinsic_width(&mut self, key: u64, height: i32) -> i32 {
        self.0.intrinsic(key, Intrinsic::MaxWidth, height)
    }
    fn min_intrinsic_height(&mut self, key: u64, width: i32) -> i32 {
        self.0.intrinsic(key, Intrinsic::MinHeight, width)
    }
    fn max_intrinsic_height(&mut self, key: u64, width: i32) -> i32 {
        self.0.intrinsic(key, Intrinsic::MaxHeight, width)
    }
}

/// Mide y coloca el árbol desde `pass_root`: la raíz de la ventana
/// ([`NodeId::ROOT`]) o un diálogo, cuyo contenido va en su propia ventana.
/// Devuelve `[ancho, alto, (índice, generación, x, y, w, h, wc, hc)*]` en
/// preorden, con x e y relativas al contenido del padre (los hijos directos de
/// la raíz de la pasada, relativas a ella). De las listas perezosas solo salen
/// los elementos colocados: el resto de los compuestos no se ven. Los
/// diálogos que cuelgan del árbol no salen: tienen su propia pasada.
pub fn layout<M: Clone + 'static>(
    tree: &Tree<M>,
    pass_root: NodeId,
    p: &LayoutParams,
    leaves: &mut dyn LeafHost,
    state: &mut LayoutState,
    lists: &mut crate::lazy::Lists,
) -> Result<Vec<i32>, lay::LayoutError> {
    // Un diálogo que ya no existe (el anfitrión aún no aplicó su baja): nada
    // que colocar.
    if pass_root != NodeId::ROOT && tree.kind(pass_root) != Some(Kind::Dialog) {
        return Ok(Vec::new());
    }
    state.tree.clear();
    let root = build(tree, pass_root, &mut state.tree);
    let [min_w, max_w, min_h, max_h] = p.constraints;
    let c = lay::Constraints::new(min_w, max_w, min_h, max_h);
    let density = lay::Density::new(p.screen.density, p.screen.font_scale);
    let dir = if p.screen.rtl {
        lay::LayoutDirection::Rtl
    } else {
        lay::LayoutDirection::Ltr
    };
    let mut pass = crate::lazy::Pass { tree, lists };
    let result = state.layouter.layout_lazy(
        &state.tree,
        root,
        c,
        density,
        dir,
        &mut Leaves(leaves),
        Some(&mut pass),
    )?;
    let lists = pass.lists;

    let size = result.root_size();
    let mut out = Vec::with_capacity(2 + STRIDE * tree.len());
    out.push(size.width);
    out.push(size.height);
    // Preorden con el origen del contenido de cada padre.
    let root_inner = result.inner(pass_root.to_u64()).unwrap_or_default();
    let mut stack: Vec<(NodeId, i32, i32)> = tree
        .children(pass_root)
        .iter()
        .rev()
        .map(|c| (*c, root_inner.x, root_inner.y))
        .collect();
    while let Some((id, ox, oy)) = stack.pop() {
        let Some(n) = result.get(id.to_u64()) else {
            continue;
        };
        let view = n.viewport.unwrap_or(n.inner);
        out.extend_from_slice(&[
            id.index as i32,
            id.generation as i32,
            view.x - ox,
            view.y - oy,
            view.width,
            view.height,
            n.inner.width,
            n.inner.height,
        ]);
        let children = tree.children(id);
        if tree.kind(id) == Some(Kind::LazyColumn) {
            let first = tree
                .layout_data(id)
                .and_then(|(_, p)| p.lazy.as_ref())
                .map_or(0, |l| l.first);
            let placed = tree
                .key(id)
                .and_then(|k| lists.get(k))
                .map(|e| e.placed.as_slice())
                .unwrap_or(&[]);
            for &index in placed.iter().rev() {
                if let Some(c) = index.checked_sub(first).and_then(|k| children.get(k)) {
                    stack.push((*c, n.inner.x, n.inner.y));
                }
            }
        } else {
            for c in children.iter().rev() {
                stack.push((*c, n.inner.x, n.inner.y));
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use unbound_ui::{Modifier, TextStyle};

    /// Hojas de prueba: tamaño preferido fijo, como en el oráculo.
    struct Fixed;
    impl LeafHost for Fixed {
        fn measure(&mut self, _id: u64, c: [i32; 4]) -> LeafSize {
            LeafSize {
                width: 100.clamp(c[0], c[1]),
                height: 40.clamp(c[2], c[3]),
                first_baseline: Some(30),
                last_baseline: Some(30),
            }
        }
        fn intrinsic(&mut self, _id: u64, which: Intrinsic, _v: i32) -> i32 {
            match which {
                Intrinsic::MinWidth | Intrinsic::MaxWidth => 100,
                _ => 40,
            }
        }
    }

    fn params(w: i32, hh: i32) -> LayoutParams {
        LayoutParams {
            constraints: [w, w, hh, hh],
            screen: Screen {
                density: 2.0,
                font_scale: 1.0,
                rtl: false,
            },
        }
    }

    #[derive(Clone)]
    struct M;

    fn rects(out: &[i32]) -> Vec<[i32; 8]> {
        out[2..]
            .chunks(STRIDE)
            .map(|c| c.try_into().unwrap())
            .collect()
    }

    /// AlertDialog de material3 1.4.0 a 2,0 con hojas de 100×40: la pasada
    /// principal no ve el diálogo y la suya reproduce `BasicAlertDialog` (280
    /// dp de mínimo), `Column(padding 24)`, los márgenes del título (16) y del
    /// texto (24) y la fila de botones al final.
    #[test]
    fn alert_dialog_has_its_own_pass_with_material_geometry() {
        let mut t: Tree<M> = Tree::new();
        t.compose(|ui| {
            ui.column("c", |ui| {
                ui.text("a", "A");
                ui.alert_dialog(
                    "d",
                    unbound_ui::AlertDialog::new(M, unbound_ui::DialogButton::new("Cambiar", M))
                        .dismiss_button(unbound_ui::DialogButton::new("Cancelar", M))
                        .title("¿Cambiar?")
                        .text("Texto"),
                );
            });
        })
        .unwrap();
        let main = layout(
            &t,
            NodeId::ROOT,
            &params(800, 1600),
            &mut Fixed,
            &mut LayoutState::default(),
            &mut crate::lazy::Lists::default(),
        )
        .unwrap();
        // Solo la columna y su texto.
        assert_eq!(rects(&main).len(), 2);
        let column = t.children(NodeId::ROOT)[0];
        let dialog = t.children(column)[1];
        assert_eq!(t.kind(dialog), Some(Kind::Dialog));
        let p = LayoutParams {
            constraints: [0, 800, 0, 1600],
            ..params(800, 1600)
        };
        let out = layout(
            &t,
            dialog,
            &p,
            &mut Fixed,
            &mut LayoutState::default(),
            &mut crate::lazy::Lists::default(),
        )
        .unwrap();
        assert_eq!(&out[..2], &[560, 296]);
        let r: Vec<[i32; 4]> = rects(&out)
            .iter()
            .map(|e| [e[2], e[3], e[4], e[5]])
            .collect();
        assert_eq!(
            r,
            vec![
                [0, 0, 560, 296],    // BasicAlertDialog
                [0, 0, 560, 296],    // Surface
                [48, 48, 464, 200],  // Column(padding 24)
                [0, 0, 100, 40],     // caja del título
                [0, 0, 100, 40],     // título
                [0, 72, 100, 40],    // caja del texto
                [0, 0, 100, 40],     // texto
                [248, 160, 216, 40], // caja de los botones (al final)
                [0, 0, 216, 40],     // AlertDialogFlowRow
                [0, 0, 100, 40],     // Cancelar
                [116, 0, 100, 40],   // Cambiar
            ]
        );
        // Un id que no es un diálogo no se coloca.
        let none = layout(
            &t,
            column,
            &p,
            &mut Fixed,
            &mut LayoutState::default(),
            &mut crate::lazy::Lists::default(),
        )
        .unwrap();
        assert!(none.is_empty());
    }

    #[test]
    fn centered_column_with_padding_matches_compose_arithmetic() {
        let mut t: Tree<M> = Tree::new();
        t.compose(|ui| {
            ui.column("c", |ui| {
                ui.text("a", "A").style(TextStyle::Headline);
                ui.text("b", "B");
            })
            .modifier(Modifier::new().fill_max_size().padding(24.0))
            .arrangement(Arrangement::Center)
            .horizontal(Horizontal::CenterHorizontally);
        })
        .unwrap();
        let out = layout(
            &t,
            NodeId::ROOT,
            &params(1000, 2000),
            &mut Fixed,
            &mut LayoutState::default(),
            &mut crate::lazy::Lists::default(),
        )
        .unwrap();
        assert_eq!(&out[..2], &[1000, 2000]);
        let r = rects(&out);
        // Columna: relleno de 24 dp = 48 px; ocupa el resto.
        assert_eq!(r[0][2..6], [48, 48, 904, 1904]);
        // Hijos centrados: alto total 80 → empieza en (1904 - 80) / 2 = 912.
        assert_eq!(r[1][2..6], [402, 912, 100, 40]);
        assert_eq!(r[2][2..6], [402, 952, 100, 40]);
    }

    #[test]
    fn row_with_weights_and_spacing() {
        let mut t: Tree<M> = Tree::new();
        t.compose(|ui| {
            ui.row("r", |ui| {
                ui.text("a", "A").modifier(Modifier::new().weight(1.0));
                ui.text("b", "B").modifier(Modifier::new().weight(2.0));
            })
            .modifier(Modifier::new().fill_max_width())
            .arrangement(Arrangement::SpacedBy(unbound_ui::dp(10.0)));
        })
        .unwrap();
        let out = layout(
            &t,
            NodeId::ROOT,
            &params(320, 100),
            &mut Fixed,
            &mut LayoutState::default(),
            &mut crate::lazy::Lists::default(),
        )
        .unwrap();
        let r = rects(&out);
        // 320 - 20 px de separación = 300 → 100 y 200.
        assert_eq!(r[1][2..6], [0, 0, 100, 40]);
        assert_eq!(r[2][2..6], [120, 0, 200, 40]);
    }

    #[test]
    fn rtl_mirrors_row_positions() {
        let mut t: Tree<M> = Tree::new();
        t.compose(|ui| {
            ui.row("r", |ui| {
                ui.text("a", "A");
            })
            .modifier(Modifier::new().fill_max_width());
        })
        .unwrap();
        let mut p = params(300, 100);
        p.screen.rtl = true;
        let out = layout(
            &t,
            NodeId::ROOT,
            &p,
            &mut Fixed,
            &mut LayoutState::default(),
            &mut crate::lazy::Lists::default(),
        )
        .unwrap();
        assert_eq!(rects(&out)[1][2..6], [200, 0, 100, 40]);
    }

    #[test]
    fn scroll_reports_viewport_and_full_content() {
        let mut t: Tree<M> = Tree::new();
        t.compose(|ui| {
            ui.vertical_scroll("s", |ui| {
                for i in 0..10u64 {
                    ui.text(i, format!("fila {i}"));
                }
            })
            .modifier(Modifier::new().fill_max_size());
        })
        .unwrap();
        let out = layout(
            &t,
            NodeId::ROOT,
            &params(300, 200),
            &mut Fixed,
            &mut LayoutState::default(),
            &mut crate::lazy::Lists::default(),
        )
        .unwrap();
        let r = rects(&out);
        assert_eq!(
            r[0][2..8],
            [0, 0, 300, 200, 300, 400],
            "ventana 200, contenido 10 × 40"
        );
        assert_eq!(
            r[10][2..6],
            [0, 360, 100, 40],
            "hijos relativos al contenido"
        );
    }

    #[test]
    fn spacer_takes_its_fixed_size_without_asking_the_host() {
        struct Panic;
        impl LeafHost for Panic {
            fn measure(&mut self, _: u64, _: [i32; 4]) -> LeafSize {
                panic!("un Spacer no es una hoja del anfitrión")
            }
            fn intrinsic(&mut self, _: u64, _: Intrinsic, _: i32) -> i32 {
                panic!()
            }
        }
        let mut t: Tree<M> = Tree::new();
        t.compose(|ui| {
            ui.spacer("s").modifier(Modifier::new().size(10.0, 20.0));
        })
        .unwrap();
        let out = layout(
            &t,
            NodeId::ROOT,
            &params(300, 200),
            &mut Panic,
            &mut LayoutState::default(),
            &mut crate::lazy::Lists::default(),
        )
        .unwrap();
        assert_eq!(rects(&out)[0][2..6], [0, 0, 20, 40]);
    }
}
