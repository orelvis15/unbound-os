//! Árbol de diseño: arena de nodos con clave, tipo, modificadores e hijos.

use crate::alignment::{Alignment, Horizontal, Vertical};
use crate::arrangement::Arrangement;
use crate::modifier::LayoutModifier;

/// Identificador de un nodo dentro de su [`LayoutTree`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NodeId(pub(crate) u32);

impl NodeId {
    /// Posición del nodo en la arena (orden de creación).
    pub const fn index(self) -> usize {
        self.0 as usize
    }
}

/// Política de medida del nodo (el `MeasurePolicy` de su `Layout`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NodeKind {
    /// `Box(contentAlignment, propagateMinConstraints)`; sin hijos equivale a
    /// `Box(modifier)`.
    Box {
        content_alignment: Alignment,
        propagate_min_constraints: bool,
    },
    /// `Row(horizontalArrangement, verticalAlignment)`.
    Row {
        arrangement: Arrangement,
        vertical_alignment: Vertical,
    },
    /// `Column(verticalArrangement, horizontalAlignment)`.
    Column {
        arrangement: Arrangement,
        horizontal_alignment: Horizontal,
    },
    /// Hoja medida por el anfitrión ([`crate::LeafMeasure`]); sin hijos.
    Leaf,
    /// `Spacer(modifier)`: ocupa la cota máxima solo en los ejes fijos y 0 en
    /// los demás. Sin hijos.
    Spacer,
    /// Lista perezosa vertical. Sus hijos son los elementos compuestos, en
    /// orden: el hijo `k` es el elemento `first + k`. La mide quien implementa
    /// [`crate::LazyLists`].
    LazyColumn { first: usize },
    /// Fila de botones de `AlertDialog` (`AlertDialogFlowRow`, material3
    /// 1.4.0): los botones van al final y, si no caben, en otra línea; la
    /// última línea (la del botón de confirmar) queda arriba.
    DialogButtons {
        main_axis_spacing: crate::Dp,
        cross_axis_spacing: crate::Dp,
    },
}

impl NodeKind {
    /// `Box()` con los valores por defecto.
    pub const BOX: NodeKind = NodeKind::Box {
        content_alignment: Alignment::TopStart,
        propagate_min_constraints: false,
    };
    /// `Row()` con los valores por defecto.
    pub const ROW: NodeKind = NodeKind::Row {
        arrangement: Arrangement::Start,
        vertical_alignment: Vertical::Top,
    };
    /// `Column()` con los valores por defecto.
    pub const COLUMN: NodeKind = NodeKind::Column {
        arrangement: Arrangement::Top,
        horizontal_alignment: Horizontal::Start,
    };
}

/// Un nodo del árbol.
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub key: u64,
    pub kind: NodeKind,
    pub modifiers: Vec<LayoutModifier>,
    pub children: Vec<NodeId>,
}

/// Arena de nodos. Los nodos no se borran: para reconstruir se llama a
/// [`LayoutTree::clear`], que conserva la memoria reservada.
#[derive(Clone, Debug, Default)]
pub struct LayoutTree {
    nodes: Vec<Node>,
}

impl LayoutTree {
    pub fn new() -> Self {
        LayoutTree { nodes: Vec::new() }
    }

    pub fn with_capacity(capacity: usize) -> Self {
        LayoutTree {
            nodes: Vec::with_capacity(capacity),
        }
    }

    /// Añade un nodo sin hijos y devuelve su identificador. La clave la elige
    /// quien llama y debe ser única entre los nodos alcanzables desde la raíz
    /// que se mida (si no, [`crate::layout`] devuelve
    /// [`crate::LayoutError::DuplicateKey`]).
    pub fn add(&mut self, key: u64, kind: NodeKind, modifiers: Vec<LayoutModifier>) -> NodeId {
        let id = NodeId(u32::try_from(self.nodes.len()).expect("demasiados nodos"));
        self.nodes.push(Node {
            key,
            kind,
            modifiers,
            children: Vec::new(),
        });
        id
    }

    /// Añade `child` al final de los hijos de `parent`.
    ///
    /// # Panics
    /// Si `parent` no pertenece a este árbol.
    pub fn append_child(&mut self, parent: NodeId, child: NodeId) {
        self.nodes[parent.index()].children.push(child);
    }

    /// Sustituye los hijos de `parent`.
    pub fn set_children(&mut self, parent: NodeId, children: &[NodeId]) {
        let c = &mut self.nodes[parent.index()].children;
        c.clear();
        c.extend_from_slice(children);
    }

    /// Sustituye la cadena de modificadores de `id`.
    pub fn set_modifiers(&mut self, id: NodeId, modifiers: Vec<LayoutModifier>) {
        self.nodes[id.index()].modifiers = modifiers;
    }

    /// Cambia el tipo de `id`.
    pub fn set_kind(&mut self, id: NodeId, kind: NodeKind) {
        self.nodes[id.index()].kind = kind;
    }

    /// El nodo `id`, si existe.
    pub fn get(&self, id: NodeId) -> Option<&Node> {
        self.nodes.get(id.index())
    }

    /// Número de nodos en la arena.
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// Vacía la arena conservando la memoria.
    pub fn clear(&mut self) {
        self.nodes.clear();
    }

    pub(crate) fn nodes(&self) -> &[Node] {
        &self.nodes
    }
}
