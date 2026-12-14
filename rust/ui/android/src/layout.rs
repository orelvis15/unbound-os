//! Medida y colocación del árbol publicado con `unbound-ui-layout` (semántica
//! de Compose foundation-layout). Las hojas las mide el anfitrión.

use unbound_ui::Tree;

use crate::window::Screen;

/// Infinito de Compose (`Constraints.Infinity`), igual que `Integer.MAX_VALUE`.
pub const INFINITY: i32 = i32::MAX;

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

/// Mide y coloca todo el árbol. Pendiente de `unbound-ui-layout`: hasta
/// entonces no coloca nada (el anfitrión deja la ventana vacía).
pub fn layout<M: Clone + 'static>(
    _tree: &Tree<M>,
    _p: &LayoutParams,
    _leaves: &mut dyn LeafHost,
) -> Vec<i32> {
    Vec::new()
}
