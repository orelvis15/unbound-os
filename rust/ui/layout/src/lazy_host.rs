//! Listas perezosas dentro de una pasada del motor (`LazyColumn`).
//!
//! El estado de cada lista (posición, desplazamiento pendiente, la medida de
//! `measureLazyList`) vive fuera del motor, en quien implementa
//! [`LazyLists`]. El motor le pasa las restricciones de la lista y un
//! [`LazyItemMeasure`] que mide los elementos ya compuestos con la semántica
//! de siempre; después coloca los que la lista decidió colocar.
//!
//! Como `SubcomposeLayout`, una lista no tiene medidas intrínsecas: pedirlas
//! es un error ("Asking for intrinsic measurements of SubcomposeLayout layouts
//! is not supported").

use std::ops::Range;

use crate::constraints::Constraints;
use crate::error::LayoutError;
use crate::units::{Density, LayoutDirection, Size};

/// Mide elementos compuestos de una lista durante su medida.
pub trait LazyItemMeasure {
    /// Mide el elemento `index`; `None` si no está compuesto.
    fn measure(&mut self, index: usize, constraints: Constraints) -> Option<Size>;
}

/// Lo que coloca una lista: su tamaño y, por cada elemento colocado, su
/// índice y su posición en el interior de la lista (relleno incluido).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LazyPlacement {
    pub size: Size,
    pub placed: Vec<(usize, i32, i32)>,
}

/// Resultado de medir una lista.
#[derive(Clone, Debug, PartialEq)]
pub enum LazyOutcome {
    Placed(LazyPlacement),
    /// Faltan por componer los elementos de ese rango: hay que componerlos
    /// y repetir la pasada.
    Missing(Range<usize>),
}

/// Estado de las listas perezosas de una ventana.
pub trait LazyLists {
    /// Mide la lista de clave `key` con las restricciones entrantes.
    fn measure(
        &mut self,
        key: u64,
        constraints: Constraints,
        density: Density,
        direction: LayoutDirection,
        items: &mut dyn LazyItemMeasure,
    ) -> Result<LazyOutcome, LayoutError>;
}
