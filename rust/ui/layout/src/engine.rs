//! Motor de medida y colocación.
//!
//! Reproduce el modelo de nodos de Compose (androidx `compose/ui/ui` 1.13.0):
//! cada nodo tiene una cadena de coordinadores, uno por modificador de diseño
//! (`LayoutModifierNodeCoordinator`) más el interior con la política del nodo
//! (`InnerNodeCoordinator`). Medir el coordinador `i` ejecuta su modificador,
//! que mide el `i + 1`; el interior mide a los hijos (sus coordinadores 0).
//!
//! Lo que guarda cada coordinador y cómo se coloca sigue a `Placeable.kt`:
//!
//! - tamaño medido: lo que devolvió `layout(w, h)`; es lo que informa
//!   `onGloballyPositioned` (`NodeCoordinator.size`);
//! - tamaño aparente: el medido ajustado a las restricciones con que se midió
//!   (`Placeable.width/height`); es lo que ve quien lo coloca;
//! - posición real dentro de su envoltorio: la que pidió quien lo coloca más
//!   `apparentToRealOffset = ((aparente - medido) / 2)`, así que un hijo que
//!   no cabe queda centrado sobre su hueco.
//!
//! `placeRelative` refleja la x en RTL respecto al ancho *medido* de quien
//! coloca (`LookaheadCapablePlacementScope.parentWidth`).
//!
//! Las posiciones relativas se calculan al final de la medida de cada nodo
//! (la colocación de Compose solo depende de los valores capturados en la
//! medida) y una pasada final de arriba abajo las convierte a coordenadas de
//! la raíz. Las líneas de alineación (`FirstBaseline`/`LastBaseline`) se heredan
//! de los hijos como en `LayoutNodeAlignmentLines.kt`.
//!
//! # Relayout incremental
//!
//! La medida de un nodo depende solo de su subárbol, de las restricciones de
//! entrada, de la densidad y de la dirección; el resultado (tamaños y
//! posiciones *relativas* de sus coordinadores e hijos, y sus líneas de
//! alineación) no depende de dónde se coloque. Por eso el estado por nodo de
//! [`Layouter`] ya está separado en lo necesario para un relayout parcial:
//! bastará con guardar por nodo las restricciones de la última medida y una
//! marca de sucio que se propague a los antecesores; un nodo limpio medido con
//! las mismas restricciones reutiliza su resultado sin descender, y la pasada
//! final de posiciones absolutas (lineal y barata) se repite entera o solo en
//! los subárboles movidos. Las consultas intrínsecas son funciones puras de
//! `(nodo, coordinador, tipo, argumento)` y admiten la misma caché.

use std::collections::HashMap;

use crate::constraints::{Constraints, ConstraintsError, coerce_in};
use crate::error::LayoutError;
use crate::lazy_host::{LazyItemMeasure, LazyLists, LazyOutcome};
use crate::modifier::{LayoutModifier, ParentData};
use crate::tree::{Node, NodeId, NodeKind};
use crate::units::{Density, LayoutDirection, Rect, Size, round_f32};

/// Límite de anidamiento: suma, a lo largo de un camino desde la raíz, de los
/// coordinadores de cada nodo (modificadores de diseño + 1). Protege la pila;
/// Compose no tiene límite explícito pero desborda la pila mucho antes que la
/// JVM se queje de otra cosa.
///
/// Medida y consultas intrínsecas son recursivas. Con el árbol al límite
/// (512 niveles) el pase necesita unos 384 KiB de pila compilado en release
/// (≈ 0,75 KiB por nivel, contando las intrínsecas) y unos 2 MiB en debug
/// (≈ 4 KiB por nivel). Un hilo de Rust nuevo trae 2 MiB y el hilo principal
/// de Android 8 MiB; quien llame desde hilos con menos pila (p. ej. hilos JNI
/// adjuntos, ~1 MiB) debe tenerlo en cuenta.
pub const MAX_DEPTH: usize = 512;

/// `AlignmentLine.Unspecified`.
pub(crate) const UNSPECIFIED: i32 = i32::MIN;

/// `LargeDimension` de `Layout.kt`: sustituye a infinito en las medidas
/// intrínsecas por defecto.
const LARGE_DIMENSION: i32 = (1 << 15) - 1;

/// `MaxLayoutMask` de `LookaheadDelegate.kt` (`checkMeasuredSize`).
const MAX_LAYOUT_MASK: i32 = 0xFF00_0000_u32 as i32;

/// Resultado de medir una hoja.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Measured {
    /// Tamaño que devuelve el `layout(w, h)` de la hoja. Puede salirse de las
    /// restricciones: entonces se centra sobre el hueco aparente, como en
    /// Compose.
    pub size: Size,
    /// Línea base de la primera línea (`FirstBaseline`), desde arriba.
    pub first_baseline: Option<i32>,
    /// Línea base de la última línea (`LastBaseline`), desde arriba.
    pub last_baseline: Option<i32>,
}

/// Mide las hojas: el anfitrión (en Android, texto con `TextView`/`StaticLayout`).
///
/// Las medidas intrínsecas deben ser funciones puras de sus argumentos; el
/// motor puede llamarlas varias veces.
pub trait LeafMeasure {
    fn measure(&mut self, key: u64, constraints: Constraints) -> Measured;
    fn min_intrinsic_width(&mut self, key: u64, height: i32) -> i32;
    fn max_intrinsic_width(&mut self, key: u64, height: i32) -> i32;
    fn min_intrinsic_height(&mut self, key: u64, width: i32) -> i32;
    fn max_intrinsic_height(&mut self, key: u64, width: i32) -> i32;
}

/// Límites de un nodo en píxeles de la raíz.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct NodeLayout {
    /// Límites tal como los coloca el padre: lo que informa
    /// `Modifier.onGloballyPositioned` puesto el primero de la cadena (el
    /// coordinador más externo), con su tamaño medido.
    pub outer: Rect,
    /// Límites tras todos los modificadores de diseño: lo que informa
    /// `onGloballyPositioned` puesto el último (el coordinador interior). Dentro
    /// de un contenedor desplazable es el contenido completo, sin recortar.
    pub inner: Rect,
    /// Si la cadena tiene `VerticalScroll`/`HorizontalScroll`: límites del
    /// último de ellos, es decir, la ventana visible con el tamaño (ya
    /// acotado) que informa el modificador de desplazamiento.
    pub viewport: Option<Rect>,
}

/// Resultado de una pasada de diseño.
#[derive(Clone, Debug, Default)]
pub struct LayoutResult {
    entries: Vec<(u64, NodeLayout)>,
    index: HashMap<u64, u32>,
    root_size: Size,
}

impl LayoutResult {
    /// Límites del nodo con clave `key`.
    pub fn get(&self, key: u64) -> Option<&NodeLayout> {
        self.index.get(&key).map(|&i| &self.entries[i as usize].1)
    }

    /// Atajo de `get(key).outer`.
    pub fn outer(&self, key: u64) -> Option<Rect> {
        self.get(key).map(|n| n.outer)
    }

    /// Atajo de `get(key).inner`.
    pub fn inner(&self, key: u64) -> Option<Rect> {
        self.get(key).map(|n| n.inner)
    }

    /// Todos los nodos en preorden.
    pub fn iter(&self) -> impl Iterator<Item = (u64, &NodeLayout)> {
        self.entries.iter().map(|(k, n)| (*k, n))
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Tamaño aparente de la raíz (su tamaño medido ajustado a las
    /// restricciones de la raíz).
    pub fn root_size(&self) -> Size {
        self.root_size
    }
}

/// Mide y coloca `root` con las restricciones `constraints`, la densidad y la
/// dirección dadas. Ver [`Layouter`] para reutilizar memoria entre pasadas.
pub fn layout(
    tree: &crate::tree::LayoutTree,
    root: NodeId,
    constraints: Constraints,
    density: Density,
    direction: LayoutDirection,
    leaves: &mut dyn LeafMeasure,
) -> Result<LayoutResult, LayoutError> {
    Layouter::new().layout(tree, root, constraints, density, direction, leaves)
}

/// Medida intrínseca de `node` con toda su cadena de modificadores, como
/// `Measurable.minIntrinsicWidth(height)` y compañía sobre el nodo de Compose.
/// `extent` es el alto (consultas de ancho) o el ancho (consultas de alto)
/// disponible; [`Constraints::INFINITY`] si no está acotado.
pub fn intrinsic(
    tree: &crate::tree::LayoutTree,
    node: NodeId,
    query: Intrinsic,
    extent: i32,
    density: Density,
    direction: LayoutDirection,
    leaves: &mut dyn LeafMeasure,
) -> Result<i32, LayoutError> {
    Layouter::new().intrinsic(tree, node, query, extent, density, direction, leaves)
}

/// Datos por nodo calculados antes de medir.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Prep {
    /// Índice del coordinador 0 en `coords`.
    pub(crate) base: u32,
    /// Modificadores de diseño; el coordinador interior es `base + n`.
    pub(crate) n: u32,
    /// Datos para el padre.
    pub(crate) pd: ParentData,
    /// Coordinador del último desplazamiento (`u32::MAX` si no hay).
    pub(crate) viewport: u32,
    /// Padre (`u32::MAX` en la raíz).
    pub(crate) parent: u32,
}

/// Estado de un coordinador tras la medida.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Coord {
    /// Tamaño medido (`measuredSize`).
    pub(crate) mw: i32,
    pub(crate) mh: i32,
    /// Tamaño aparente (`width`/`height`).
    pub(crate) w: i32,
    pub(crate) h: i32,
    /// Posición real en su envoltorio (`NodeCoordinator.position`).
    pub(crate) x: i32,
    pub(crate) y: i32,
}

impl Coord {
    /// `apparentToRealOffset`.
    #[inline]
    pub(crate) fn offset(&self) -> (i32, i32) {
        (
            self.w.wrapping_sub(self.mw) / 2,
            self.h.wrapping_sub(self.mh) / 2,
        )
    }
}

/// Lo que ve quien mide: `Placeable` con tamaño aparente y medido.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Placeable {
    pub(crate) w: i32,
    pub(crate) h: i32,
}

/// Consulta intrínseca (`minIntrinsicWidth(height)`, etc.).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Intrinsic {
    /// `minIntrinsicWidth(height)`.
    MinWidth,
    /// `maxIntrinsicWidth(height)`.
    MaxWidth,
    /// `minIntrinsicHeight(width)`.
    MinHeight,
    /// `maxIntrinsicHeight(width)`.
    MaxHeight,
}

impl Intrinsic {
    /// Si la consulta devuelve un ancho (y recibe un alto).
    pub const fn is_width(self) -> bool {
        matches!(self, Intrinsic::MinWidth | Intrinsic::MaxWidth)
    }
}

/// Cómo se miden los envueltos/hijos: de verdad o con el
/// `DefaultIntrinsicMeasurable` de las intrínsecas por defecto.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mode {
    Real,
    Intrinsic(Intrinsic),
}

/// Colocación del envuelto que pide un modificador.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Place {
    /// `placeRelative(x, y)`.
    Relative(i32, i32),
    /// `place(x, y)`.
    Absolute(i32, i32),
}

/// Motor reutilizable: guarda la memoria de trabajo entre pasadas.
#[derive(Debug, Default)]
pub struct Layouter {
    prep: Vec<Prep>,
    chain: Vec<u32>,
    coords: Vec<Coord>,
    lines: Vec<[i32; 2]>,
    scratch: Vec<i32>,
    order: Vec<u32>,
    stack: Vec<(u32, u32, u32)>,
    state: Vec<u8>,
    keys: HashMap<u64, u32>,
    abs: Vec<(i32, i32)>,
}

impl Layouter {
    pub fn new() -> Self {
        Self::default()
    }

    /// Igual que [`layout`], reutilizando la memoria de este motor.
    pub fn layout(
        &mut self,
        tree: &crate::tree::LayoutTree,
        root: NodeId,
        constraints: Constraints,
        density: Density,
        direction: LayoutDirection,
        leaves: &mut dyn LeafMeasure,
    ) -> Result<LayoutResult, LayoutError> {
        self.layout_lazy(tree, root, constraints, density, direction, leaves, None)
    }

    /// Igual que [`Layouter::layout`], con el estado de las listas perezosas
    /// del árbol. Si a una lista le faltan elementos por componer, la pasada
    /// termina con [`LayoutError::LazyMissing`].
    #[allow(clippy::too_many_arguments)]
    pub fn layout_lazy(
        &mut self,
        tree: &crate::tree::LayoutTree,
        root: NodeId,
        constraints: Constraints,
        density: Density,
        direction: LayoutDirection,
        leaves: &mut dyn LeafMeasure,
        lazy: Option<&mut dyn LazyLists>,
    ) -> Result<LayoutResult, LayoutError> {
        let nodes = tree.nodes();
        if root.index() >= nodes.len() {
            return Err(LayoutError::UnknownNode(root));
        }
        if constraints.check().is_err() {
            return Err(LayoutError::InvalidRootConstraints);
        }
        self.prepare(nodes, root.0)?;
        let mut engine = Engine {
            nodes,
            density,
            direction,
            leaves,
            b: self,
            // Acorta la vida del objeto de rasgo a la de la pasada (no se
            // aplica a través de `Option` sin el cierre).
            lazy: lazy.map(|l| -> &mut dyn LazyLists { l }),
        };
        let root_placeable = engine.measure_coord(root.0, 0, constraints)?;
        // El envoltorio de la raíz la coloca con `place(0, 0)`.
        let base = engine.b.prep[root.index()].base as usize;
        let (ox, oy) = engine.b.coords[base].offset();
        engine.b.coords[base].x = ox;
        engine.b.coords[base].y = oy;
        Ok(self.finish(nodes, Size::new(root_placeable.w, root_placeable.h)))
    }

    /// Igual que [`intrinsic`], reutilizando la memoria de este motor.
    #[allow(clippy::too_many_arguments)]
    pub fn intrinsic(
        &mut self,
        tree: &crate::tree::LayoutTree,
        node: NodeId,
        query: Intrinsic,
        extent: i32,
        density: Density,
        direction: LayoutDirection,
        leaves: &mut dyn LeafMeasure,
    ) -> Result<i32, LayoutError> {
        let nodes = tree.nodes();
        if node.index() >= nodes.len() {
            return Err(LayoutError::UnknownNode(node));
        }
        self.prepare(nodes, node.0)?;
        let mut engine = Engine {
            nodes,
            density,
            direction,
            leaves,
            b: self,
            lazy: None,
        };
        engine.intrinsic(node.0, 0, query, extent)
    }

    /// Recorre el árbol desde la raíz: valida, calcula los datos para el padre
    /// y reparte los coordinadores.
    fn prepare(&mut self, nodes: &[Node], root: u32) -> Result<(), LayoutError> {
        self.state.clear();
        self.state.resize(nodes.len(), 0);
        if self.prep.len() < nodes.len() {
            self.prep.resize(nodes.len(), Prep::default());
        }
        if self.lines.len() < nodes.len() {
            self.lines.resize(nodes.len(), [UNSPECIFIED; 2]);
        }
        self.keys.clear();
        self.order.clear();
        self.chain.clear();
        self.stack.clear();
        let depth = self.enter(nodes, root, None, 0)?;
        self.stack.push((root, 0, depth));
        while let Some(top) = self.stack.last_mut() {
            let (node, next, depth) = *top;
            let children = &nodes[node as usize].children;
            if (next as usize) < children.len() {
                top.1 += 1;
                let child = children[next as usize];
                let ci = child.0;
                if child.index() >= nodes.len() {
                    return Err(LayoutError::UnknownNode(child));
                }
                match self.state[ci as usize] {
                    0 => {
                        let parent_kind = nodes[node as usize].kind;
                        let d = self.enter(nodes, ci, Some((node, parent_kind)), depth)?;
                        self.stack.push((ci, 0, d));
                    }
                    1 => {
                        return Err(LayoutError::Cycle {
                            key: nodes[ci as usize].key,
                        });
                    }
                    _ => {
                        return Err(LayoutError::SharedNode {
                            key: nodes[ci as usize].key,
                        });
                    }
                }
            } else {
                self.state[node as usize] = 2;
                self.stack.pop();
            }
        }
        self.coords.clear();
        self.coords.resize(self.chain.len(), Coord::default());
        Ok(())
    }

    /// Prepara un nodo; devuelve su profundidad acumulada.
    fn enter(
        &mut self,
        nodes: &[Node],
        id: u32,
        parent: Option<(u32, NodeKind)>,
        parent_depth: u32,
    ) -> Result<u32, LayoutError> {
        let node = &nodes[id as usize];
        let key = node.key;
        self.state[id as usize] = 1;
        self.order.push(id);
        if self.keys.insert(key, id).is_some() {
            return Err(LayoutError::DuplicateKey(key));
        }
        match node.kind {
            NodeKind::Leaf | NodeKind::Spacer if !node.children.is_empty() => {
                return Err(LayoutError::LeafWithChildren { key });
            }
            NodeKind::Row { arrangement, .. } if !arrangement.is_horizontal() => {
                return Err(LayoutError::InvalidArrangement { key });
            }
            NodeKind::Column { arrangement, .. } if !arrangement.is_vertical() => {
                return Err(LayoutError::InvalidArrangement { key });
            }
            _ => {}
        }
        let base = self.chain.len() as u32;
        let mut viewport = u32::MAX;
        for (mi, m) in node.modifiers.iter().enumerate() {
            validate_modifier(m, key)?;
            if m.is_layout() {
                if matches!(
                    m,
                    LayoutModifier::VerticalScroll | LayoutModifier::HorizontalScroll
                ) {
                    viewport = self.chain.len() as u32 - base;
                }
                self.chain.push(mi as u32);
            }
        }
        let n = self.chain.len() as u32 - base;
        // Hueco del coordinador interior.
        self.chain.push(u32::MAX);
        let mut pd = ParentData::None;
        for m in node.modifiers.iter().rev() {
            pd = pd.apply(m);
        }
        let depth = parent_depth + n + 1;
        if depth as usize > MAX_DEPTH {
            return Err(LayoutError::DepthLimit { key });
        }
        self.prep[id as usize] = Prep {
            base,
            n,
            pd,
            viewport,
            parent: parent.map_or(u32::MAX, |p| p.0),
        };
        Ok(depth)
    }

    /// Pasada final: posiciones absolutas y rectángulos por clave.
    fn finish(&mut self, nodes: &[Node], root_size: Size) -> LayoutResult {
        if self.abs.len() < nodes.len() {
            self.abs.resize(nodes.len(), (0, 0));
        }
        let mut entries = Vec::with_capacity(self.order.len());
        let mut index = HashMap::with_capacity(self.order.len());
        for &id in &self.order {
            let p = self.prep[id as usize];
            let (mut x, mut y) = if p.parent == u32::MAX {
                (0, 0)
            } else {
                self.abs[p.parent as usize]
            };
            let base = p.base as usize;
            let mut outer = Rect::default();
            let mut viewport = None;
            for i in 0..=p.n as usize {
                let c = self.coords[base + i];
                x = x.wrapping_add(c.x);
                y = y.wrapping_add(c.y);
                if i == 0 {
                    outer = Rect::new(x, y, c.mw, c.mh);
                }
                if i as u32 == p.viewport {
                    viewport = Some(Rect::new(x, y, c.mw, c.mh));
                }
            }
            let ci = self.coords[base + p.n as usize];
            self.abs[id as usize] = (x, y);
            let key = nodes[id as usize].key;
            index.insert(key, entries.len() as u32);
            entries.push((
                key,
                NodeLayout {
                    outer,
                    inner: Rect::new(x, y, ci.mw, ci.mh),
                    viewport,
                },
            ));
        }
        LayoutResult {
            entries,
            index,
            root_size,
        }
    }
}

/// Precondiciones de cada modificador (las `require` de sus constructores).
fn validate_modifier(m: &LayoutModifier, key: u64) -> Result<(), LayoutError> {
    let invalid = |reason| Err(LayoutError::InvalidModifier { key, reason });
    // `Padding must be non-negative` (PaddingElement admite Unspecified).
    let ok_pad = |d: crate::units::Dp| d.0 >= 0.0 || !d.is_specified();
    match *m {
        LayoutModifier::Padding {
            start,
            top,
            end,
            bottom,
        }
        | LayoutModifier::AbsolutePadding {
            left: start,
            top,
            right: end,
            bottom,
        } => {
            if !(ok_pad(start) && ok_pad(top) && ok_pad(end) && ok_pad(bottom)) {
                return invalid("padding negativo");
            }
        }
        LayoutModifier::AspectRatio { ratio, .. } if ratio.is_nan() || ratio <= 0.0 => {
            return invalid("aspectRatio debe ser > 0");
        }
        LayoutModifier::Weight { weight, .. } if weight.is_nan() || weight <= 0.0 => {
            return invalid("weight debe ser > 0");
        }
        _ => {}
    }
    // No se comprueba el ámbito: en Kotlin un modificador creado en un
    // ámbito puede usarse en el hijo de otro contenedor (p. ej. un
    // `ColumnScope.align(End)` capturado y aplicado dentro de una Row, como en
    // `testRow_withColumnAlignModifier_usesCorrectCrossAxisSize`). Cada padre
    // lee solo los datos que entiende, igual que aquí `ParentData`.
    Ok(())
}

/// Estado de una pasada.
pub(crate) struct Engine<'a> {
    pub(crate) nodes: &'a [Node],
    pub(crate) density: Density,
    pub(crate) direction: LayoutDirection,
    pub(crate) leaves: &'a mut dyn LeafMeasure,
    pub(crate) b: &'a mut Layouter,
    /// Estado de las listas perezosas (solo en [`Layouter::layout_lazy`]).
    pub(crate) lazy: Option<&'a mut dyn LazyLists>,
}

impl Engine<'_> {
    #[inline]
    pub(crate) fn b_chain(&self, index: u32) -> u32 {
        self.b.chain[index as usize]
    }

    #[inline]
    pub(crate) fn scratch_len(&self) -> usize {
        self.b.scratch.len()
    }

    #[inline]
    pub(crate) fn scratch_grow(&mut self, len: usize) {
        self.b.scratch.resize(len, 0);
    }

    #[inline]
    pub(crate) fn scratch_truncate(&mut self, len: usize) {
        self.b.scratch.truncate(len);
    }

    #[inline]
    pub(crate) fn scratch_set(&mut self, index: usize, value: i32) {
        self.b.scratch[index] = value;
    }

    #[inline]
    pub(crate) fn scratch_get(&self, index: usize) -> i32 {
        self.b.scratch[index]
    }

    /// Dos tramos consecutivos de `count` valores desde `base`.
    #[inline]
    pub(crate) fn scratch_split(&mut self, base: usize, count: usize) -> (&[i32], &mut [i32]) {
        let (a, b) = self.b.scratch[base..base + 2 * count].split_at_mut(count);
        (a, b)
    }

    #[inline]
    pub(crate) fn key(&self, node: u32) -> u64 {
        self.nodes[node as usize].key
    }

    #[inline]
    pub(crate) fn prep(&self, node: u32) -> Prep {
        self.b.prep[node as usize]
    }

    #[inline]
    pub(crate) fn coord(&self, node: u32, i: u32) -> Coord {
        self.b.coords[(self.b.prep[node as usize].base + i) as usize]
    }

    #[inline]
    fn coord_mut(&mut self, node: u32, i: u32) -> &mut Coord {
        let base = self.b.prep[node as usize].base;
        &mut self.b.coords[(base + i) as usize]
    }

    /// Crea restricciones como la función `Constraints(...)` de Compose.
    pub(crate) fn cons(&self, node: u32, c: Constraints) -> Result<Constraints, LayoutError> {
        c.check().map_err(|e| self.cons_error(node, c, e))
    }

    pub(crate) fn cons_error(&self, node: u32, c: Constraints, e: ConstraintsError) -> LayoutError {
        let key = self.key(node);
        match e {
            ConstraintsError::Invalid => LayoutError::InvalidConstraints {
                key,
                min_width: c.min_width,
                max_width: c.max_width,
                min_height: c.min_height,
                max_height: c.max_height,
            },
            ConstraintsError::Unrepresentable { width, height } => {
                LayoutError::UnrepresentableConstraints { key, width, height }
            }
        }
    }

    /// `checkMeasuredSize`.
    pub(crate) fn check_size(&self, node: u32, w: i32, h: i32) -> Result<(), LayoutError> {
        if (w & MAX_LAYOUT_MASK) == 0 && (h & MAX_LAYOUT_MASK) == 0 {
            Ok(())
        } else {
            Err(LayoutError::SizeOutOfRange {
                key: self.key(node),
                width: w,
                height: h,
            })
        }
    }

    /// Mide de verdad el coordinador `i` de `node` (`NodeCoordinator.measure`).
    pub(crate) fn measure_coord(
        &mut self,
        node: u32,
        i: u32,
        c: Constraints,
    ) -> Result<Placeable, LayoutError> {
        let p = self.prep(node);
        let (mw, mh) = if i < p.n {
            let (mw, mh, place) = self.modifier_measure(node, i, c, Mode::Real)?;
            // Colocación del envuelto (coordinador i + 1).
            let wrapped = self.coord(node, i + 1);
            let (x, y) = self.resolve(place, mw, wrapped.w);
            let (ox, oy) = wrapped.offset();
            let wc = self.coord_mut(node, i + 1);
            wc.x = x.wrapping_add(ox);
            wc.y = y.wrapping_add(oy);
            (mw, mh)
        } else {
            self.policy_measure(node, c)?
        };
        self.check_size(node, mw, mh)?;
        let w = coerce_in(mw, c.min_width, c.max_width);
        let h = coerce_in(mh, c.min_height, c.max_height);
        *self.coord_mut(node, i) = Coord {
            mw,
            mh,
            w,
            h,
            x: 0,
            y: 0,
        };
        Ok(Placeable { w, h })
    }

    /// Posición pedida por quien coloca, con el reflejo de `placeRelative`.
    #[inline]
    pub(crate) fn resolve(&self, place: Place, parent_width: i32, width: i32) -> (i32, i32) {
        match place {
            Place::Absolute(x, y) => (x, y),
            Place::Relative(x, y) => {
                if self.direction == LayoutDirection::Ltr || parent_width == 0 {
                    (x, y)
                } else {
                    (parent_width.wrapping_sub(width).wrapping_sub(x), y)
                }
            }
        }
    }

    /// Coloca el coordinador 0 de `child` en `(x, y)` dentro del interior de
    /// su padre con `place` (la que usan Box, Row y Column).
    pub(crate) fn place_child(&mut self, child: u32, x: i32, y: i32) {
        let c = self.coord(child, 0);
        let (ox, oy) = c.offset();
        let cc = self.coord_mut(child, 0);
        cc.x = x.wrapping_add(ox);
        cc.y = y.wrapping_add(oy);
    }

    /// Mide el coordinador `i` de `node` según el modo: de verdad o como
    /// `DefaultIntrinsicMeasurable` (`Layout.kt`, `LayoutModifierNode.kt`), que
    /// devuelve un `Placeable` vacío con la intrínseca en un eje y la cota
    /// máxima (o `LargeDimension`) en el otro.
    pub(crate) fn measure_target(
        &mut self,
        node: u32,
        i: u32,
        c: Constraints,
        mode: Mode,
    ) -> Result<Placeable, LayoutError> {
        match mode {
            Mode::Real => self.measure_coord(node, i, c),
            Mode::Intrinsic(k) => {
                let (mw, mh) = if k.is_width() {
                    let w = self.intrinsic(node, i, k, c.max_height)?;
                    let h = if c.has_bounded_height() {
                        c.max_height
                    } else {
                        LARGE_DIMENSION
                    };
                    (w, h)
                } else {
                    let h = self.intrinsic(node, i, k, c.max_width)?;
                    let w = if c.has_bounded_width() {
                        c.max_width
                    } else {
                        LARGE_DIMENSION
                    };
                    (w, h)
                };
                // `measurementConstraints` por defecto: 0..Infinity.
                Ok(Placeable {
                    w: mw.max(0),
                    h: mh.max(0),
                })
            }
        }
    }

    /// Medida intrínseca del coordinador `i` de `node`.
    pub(crate) fn intrinsic(
        &mut self,
        node: u32,
        i: u32,
        k: Intrinsic,
        arg: i32,
    ) -> Result<i32, LayoutError> {
        let p = self.prep(node);
        if i < p.n {
            return self.modifier_intrinsic(node, i, k, arg);
        }
        match self.nodes[node as usize].kind {
            NodeKind::Leaf => {
                let key = self.key(node);
                Ok(match k {
                    Intrinsic::MinWidth => self.leaves.min_intrinsic_width(key, arg),
                    Intrinsic::MaxWidth => self.leaves.max_intrinsic_width(key, arg),
                    Intrinsic::MinHeight => self.leaves.min_intrinsic_height(key, arg),
                    Intrinsic::MaxHeight => self.leaves.max_intrinsic_height(key, arg),
                })
            }
            NodeKind::Row { .. } | NodeKind::Column { .. } => {
                self.row_column_intrinsic(node, k, arg)
            }
            NodeKind::LazyColumn { .. } => Err(LayoutError::LazyUnsupported {
                key: self.key(node),
                reason: "una lista perezosa no tiene medidas intrínsecas",
            }),
            NodeKind::Box { .. } | NodeKind::Spacer | NodeKind::DialogButtons { .. } => {
                // Intrínsecas por defecto de `MeasurePolicy`: medir con
                // `DefaultIntrinsicMeasurable` y `Constraints(maxHeight = h)`.
                let c = if k.is_width() {
                    Constraints::new(0, Constraints::INFINITY, 0, arg)
                } else {
                    Constraints::new(0, arg, 0, Constraints::INFINITY)
                };
                let c = self.cons(node, c)?;
                let (w, h) = match self.nodes[node as usize].kind {
                    NodeKind::Spacer => spacer_size(c),
                    NodeKind::DialogButtons { .. } => {
                        self.dialog_buttons_measure(node, c, Mode::Intrinsic(k))?
                    }
                    _ => self.box_measure(node, c, Mode::Intrinsic(k))?,
                };
                Ok(self.intrinsic_layout(node, w, h, k)?)
            }
        }
    }

    /// `IntrinsicsMeasureScope.layout`: ajusta a >= 0, comprueba el tamaño y
    /// devuelve el eje consultado.
    pub(crate) fn intrinsic_layout(
        &self,
        node: u32,
        w: i32,
        h: i32,
        k: Intrinsic,
    ) -> Result<i32, LayoutError> {
        let w = w.max(0);
        let h = h.max(0);
        self.check_size(node, w, h)?;
        Ok(if k.is_width() { w } else { h })
    }

    /// Medida de la política del nodo (coordinador interior).
    fn policy_measure(&mut self, node: u32, c: Constraints) -> Result<(i32, i32), LayoutError> {
        match self.nodes[node as usize].kind {
            NodeKind::Leaf => {
                let m = self.leaves.measure(self.key(node), c);
                self.b.lines[node as usize] = [
                    m.first_baseline.unwrap_or(UNSPECIFIED),
                    m.last_baseline.unwrap_or(UNSPECIFIED),
                ];
                Ok((m.size.width, m.size.height))
            }
            NodeKind::Spacer => {
                self.b.lines[node as usize] = [UNSPECIFIED; 2];
                Ok(spacer_size(c))
            }
            NodeKind::Box { .. } => self.box_measure(node, c, Mode::Real),
            NodeKind::Row { .. } => self.row_column_measure(node, c, true),
            NodeKind::Column { .. } => self.row_column_measure(node, c, false),
            NodeKind::LazyColumn { first } => self.lazy_measure(node, c, first),
            NodeKind::DialogButtons { .. } => self.dialog_buttons_measure(node, c, Mode::Real),
        }
    }

    /// `AlertDialogFlowRow` (material3 1.4.0, `AlertDialog.kt`): cada botón se
    /// mide con las cotas del nodo; una línea nueva empieza cuando el botón no
    /// cabe en `maxWidth`. Las líneas se guardan al revés (la última arriba) y
    /// cada una se reparte con `Arrangement.End`.
    fn dialog_buttons_measure(
        &mut self,
        node: u32,
        c: Constraints,
        mode: Mode,
    ) -> Result<(i32, i32), LayoutError> {
        let nodes = self.nodes;
        let n = &nodes[node as usize];
        let NodeKind::DialogButtons {
            main_axis_spacing,
            cross_axis_spacing,
        } = n.kind
        else {
            unreachable!("dialog_buttons_measure en un nodo que no es DialogButtons")
        };
        let main_spacing = main_axis_spacing.round_to_px(self.density);
        let cross_spacing = cross_axis_spacing.round_to_px(self.density);
        // Líneas en el orden de colocación (`sequences.add(0, …)`), con el
        // ancho de cada botón; las posiciones verticales van en el orden en
        // que se cerraron las líneas, como en el original.
        let mut sequences: Vec<Vec<(u32, i32)>> = Vec::new();
        let mut cross_positions: Vec<i32> = Vec::new();
        let mut main_space = 0i32;
        let mut cross_space = 0i32;
        let mut current: Vec<(u32, i32)> = Vec::new();
        let mut current_main = 0i32;
        let mut current_cross = 0i32;
        let mut start_new = |current: &mut Vec<(u32, i32)>,
                             current_main: &mut i32,
                             current_cross: &mut i32,
                             sequences: &mut Vec<Vec<(u32, i32)>>| {
            if !sequences.is_empty() {
                cross_space = cross_space.wrapping_add(cross_spacing);
            }
            sequences.insert(0, std::mem::take(current));
            cross_positions.push(cross_space);
            cross_space = cross_space.wrapping_add(*current_cross);
            main_space = main_space.max(*current_main);
            *current_main = 0;
            *current_cross = 0;
        };
        for &child in &n.children {
            let p = self.measure_target(child.0, 0, c, mode)?;
            let fits = current.is_empty()
                || current_main.wrapping_add(main_spacing).wrapping_add(p.w) <= c.max_width;
            if !fits {
                start_new(
                    &mut current,
                    &mut current_main,
                    &mut current_cross,
                    &mut sequences,
                );
            }
            if !current.is_empty() {
                current_main = current_main.wrapping_add(main_spacing);
            }
            current.push((child.0, p.w));
            current_main = current_main.wrapping_add(p.w);
            current_cross = current_cross.max(p.h);
        }
        if !current.is_empty() {
            start_new(
                &mut current,
                &mut current_main,
                &mut current_cross,
                &mut sequences,
            );
        }
        let width = main_space.max(c.min_width);
        let height = cross_space.max(c.min_height);
        if mode == Mode::Real {
            let mut sizes = Vec::new();
            let mut positions = Vec::new();
            for (i, line) in sequences.iter().enumerate() {
                sizes.clear();
                sizes.extend(
                    line.iter()
                        .enumerate()
                        .map(|(j, &(_, w))| w + if j + 1 < line.len() { main_spacing } else { 0 }),
                );
                positions.clear();
                positions.resize(line.len(), 0);
                crate::Arrangement::End.arrange_horizontal(
                    self.density,
                    width,
                    &sizes,
                    self.direction,
                    &mut positions,
                );
                for (j, &(ch, _)) in line.iter().enumerate() {
                    // `place`: `Arrangement.End` ya tiene en cuenta la dirección.
                    self.place_child(ch, positions[j], cross_positions[i]);
                }
            }
            self.b.lines[node as usize] = [UNSPECIFIED; 2];
        }
        Ok((width, height))
    }

    /// Medida de una lista perezosa: la decide su estado ([`LazyLists`]); el
    /// motor mide los elementos compuestos y coloca los que la lista coloca.
    fn lazy_measure(
        &mut self,
        node: u32,
        c: Constraints,
        first: usize,
    ) -> Result<(i32, i32), LayoutError> {
        let key = self.key(node);
        let Some(lists) = self.lazy.take() else {
            return Err(LayoutError::LazyUnsupported {
                key,
                reason: "lista perezosa sin estado",
            });
        };
        let nodes = self.nodes;
        let children = &nodes[node as usize].children;
        let mut items = Items {
            engine: self,
            children,
            first,
            error: None,
        };
        let (density, direction) = (items.engine.density, items.engine.direction);
        let outcome = lists.measure(key, c, density, direction, &mut items);
        let error = items.error.take();
        self.lazy = Some(lists);
        if let Some(e) = error {
            return Err(e);
        }
        let placement = match outcome? {
            LazyOutcome::Placed(p) => p,
            LazyOutcome::Missing(r) => {
                return Err(LayoutError::LazyMissing {
                    key,
                    start: r.start,
                    end: r.end,
                });
            }
        };
        for &(index, x, y) in &placement.placed {
            let Some(child) = index.checked_sub(first).and_then(|k| children.get(k)) else {
                return Err(LayoutError::LazyUnsupported {
                    key,
                    reason: "la lista colocó un elemento sin componer",
                });
            };
            self.place_child(child.0, x, y);
        }
        // Una lista no aporta líneas base a su padre.
        self.b.lines[node as usize] = [UNSPECIFIED; 2];
        Ok((placement.size.width, placement.size.height))
    }

    /// `BoxMeasurePolicy.measure` (foundation-layout 1.13.0, `Box.kt`), en modo
    /// real o con los hijos envueltos para las intrínsecas por defecto.
    pub(crate) fn box_measure(
        &mut self,
        node: u32,
        c: Constraints,
        mode: Mode,
    ) -> Result<(i32, i32), LayoutError> {
        let nodes = self.nodes;
        let n = &nodes[node as usize];
        let NodeKind::Box {
            content_alignment,
            propagate_min_constraints,
        } = n.kind
        else {
            unreachable!("box_measure en un nodo que no es Box")
        };
        let children = &n.children;
        if children.is_empty() {
            if mode == Mode::Real {
                self.b.lines[node as usize] = [UNSPECIFIED; 2];
            }
            return Ok((c.min_width, c.min_height));
        }
        let content = if propagate_min_constraints {
            c
        } else {
            c.copy_max_dimensions()
        };
        let (box_w, box_h) = if children.len() == 1 {
            let child = children[0].0;
            let (mps, _) = self.prep(child).pd.box_data();
            if !mps {
                let p = self.measure_target(child, 0, content, mode)?;
                (c.min_width.max(p.w), c.min_height.max(p.h))
            } else {
                let fixed = self.cons(node, Constraints::fixed(c.min_width, c.min_height))?;
                self.measure_target(child, 0, fixed, mode)?;
                (c.min_width, c.min_height)
            }
        } else {
            let mut has_mps = false;
            let mut box_w = c.min_width;
            let mut box_h = c.min_height;
            for &child in children {
                let (mps, _) = self.prep(child.0).pd.box_data();
                if !mps {
                    let p = self.measure_target(child.0, 0, content, mode)?;
                    box_w = box_w.max(p.w);
                    box_h = box_h.max(p.h);
                } else {
                    has_mps = true;
                }
            }
            if has_mps {
                // La comprobación de infinito es para las intrínsecas por defecto.
                let mc = self.cons(
                    node,
                    Constraints::new(
                        if box_w != Constraints::INFINITY {
                            box_w
                        } else {
                            0
                        },
                        box_w,
                        if box_h != Constraints::INFINITY {
                            box_h
                        } else {
                            0
                        },
                        box_h,
                    ),
                )?;
                for &child in children {
                    if self.prep(child.0).pd.box_data().0 {
                        self.measure_target(child.0, 0, mc, mode)?;
                    }
                }
            }
            (box_w, box_h)
        };
        if mode == Mode::Real {
            // `placeInBox`.
            let space = Size::new(box_w, box_h);
            for &child in children {
                let ch = child.0;
                let alignment = self.prep(ch).pd.box_data().1.unwrap_or(content_alignment);
                let cc = self.coord(ch, 0);
                let (x, y) = alignment.align(Size::new(cc.w, cc.h), space, self.direction);
                self.place_child(ch, x, y);
            }
            self.merge_lines(node);
        }
        Ok((box_w, box_h))
    }

    /// `AlignmentLines.recalculate` para un contenedor: hereda las líneas de los
    /// hijos colocados, trasladadas al interior del nodo; `FirstBaseline` se
    /// queda con el mínimo y `LastBaseline` con el máximo.
    pub(crate) fn merge_lines(&mut self, node: u32) {
        let mut merged = [UNSPECIFIED; 2];
        let nodes = self.nodes;
        for &child in &nodes[node as usize].children {
            let ch = child.0;
            let lines = self.b.lines[ch as usize];
            if lines == [UNSPECIFIED; 2] {
                continue;
            }
            let p = self.prep(ch);
            for (li, &line) in lines.iter().enumerate() {
                if line == UNSPECIFIED {
                    continue;
                }
                // `Offset` en `Float`, del interior hacia fuera.
                let mut pos = line as f32;
                for i in (0..=p.n).rev() {
                    pos += self.coord(ch, i).y as f32;
                }
                let v = round_f32(pos);
                merged[li] = if merged[li] == UNSPECIFIED {
                    v
                } else if li == 0 {
                    merged[li].min(v)
                } else {
                    merged[li].max(v)
                };
            }
        }
        self.b.lines[node as usize] = merged;
    }

    /// `placeable[line]` del coordinador 0 de `node` (lo que lee el padre):
    /// `LookaheadCapablePlaceable.get` y
    /// `calculateAlignmentAndPlaceChildAsNeeded`. Igual que en Compose, el
    /// desplazamiento aparente→real de los coordinadores envueltos se suma dos
    /// veces (una en `get` y otra en `position`).
    pub(crate) fn line_get(&self, node: u32, line: usize) -> i32 {
        let p = self.prep(node);
        let mut v = self.b.lines[node as usize][line];
        if v == UNSPECIFIED {
            return UNSPECIFIED;
        }
        v = v.wrapping_add(self.coord(node, p.n).offset().1);
        for i in (0..p.n).rev() {
            if v == UNSPECIFIED {
                return UNSPECIFIED;
            }
            v = v.wrapping_add(self.coord(node, i + 1).y);
            if v == UNSPECIFIED {
                return UNSPECIFIED;
            }
            v = v.wrapping_add(self.coord(node, i).offset().1);
        }
        v
    }
}

/// `SpacerMeasurePolicy` (foundation-layout 1.13.0, `Spacer.kt`).
/// Medida de los elementos compuestos de una lista durante su medida.
struct Items<'e, 'a> {
    engine: &'e mut Engine<'a>,
    children: &'a [crate::tree::NodeId],
    first: usize,
    error: Option<LayoutError>,
}

impl LazyItemMeasure for Items<'_, '_> {
    fn measure(&mut self, index: usize, constraints: Constraints) -> Option<Size> {
        let child = index
            .checked_sub(self.first)
            .and_then(|k| self.children.get(k))?;
        if self.error.is_some() {
            return Some(Size::new(0, 0));
        }
        match self.engine.measure_coord(child.0, 0, constraints) {
            Ok(p) => Some(Size::new(p.w, p.h)),
            Err(e) => {
                self.error = Some(e);
                Some(Size::new(0, 0))
            }
        }
    }
}

fn spacer_size(c: Constraints) -> (i32, i32) {
    (
        if c.has_fixed_width() { c.max_width } else { 0 },
        if c.has_fixed_height() {
            c.max_height
        } else {
            0
        },
    )
}
