//! Medida y colocación con la semántica de Jetpack Compose `foundation-layout`.
//!
//! Porta el algoritmo de diseño de Compose a Rust con paridad exacta al píxel,
//! verificada contra Compose real (ver `oracle/` y `tests/golden.rs`). Versiones
//! de referencia fijadas:
//!
//! - Jetpack Compose `androidx.compose.foundation:foundation-layout` 1.13.1
//!   (fuentes idénticas a 1.13.0 en `foundation-layout`, `ui`, `ui-unit` y
//!   `ui-util`);
//! - Compose Multiplatform 1.13.0, cuyo `foundation-layout` es el de androidx
//!   1.13.0 (el oráculo de escritorio).
//!
//! Cada archivo cita el código de origen que porta. Derivado de androidx bajo
//! Apache-2.0 (ver `NOTICE`).
//!
//! # Modelo
//!
//! El anfitrión construye un [`LayoutTree`] con nodos [`NodeKind`] (`Box`,
//! `Row`, `Column`, hojas y `Spacer`) y cadenas de [`LayoutModifier`]
//! aplicadas en orden, como `Modifier.a().b()`. Las hojas las mide el
//! anfitrión a través de [`LeafMeasure`]. [`layout`] devuelve, por clave, los
//! límites externos e internos de cada nodo ([`NodeLayout`]) en píxeles de la
//! raíz, los mismos que informaría `Modifier.onGloballyPositioned` al
//! principio y al final de la cadena.
//!
//! Sin `unsafe`, determinista y sin reservas de memoria en los bucles de
//! medida: la memoria de trabajo vive en [`Layouter`] y se reutiliza entre
//! pasadas. El diseño admite relayout incremental (ver el módulo `engine`).

mod alignment;
mod arrangement;
mod constraints;
mod engine;
mod error;
mod lazy;
mod lazy_host;
mod modifier;
mod modifier_measure;
mod row_column;
mod tree;
mod units;

pub use alignment::{Alignment, Horizontal, Vertical};
pub use arrangement::Arrangement;
pub use constraints::{Constraints, ConstraintsError};
pub use engine::{
    Intrinsic, LayoutResult, Layouter, LeafMeasure, MAX_DEPTH, Measured, NodeLayout, intrinsic,
    layout,
};
pub use error::LayoutError;
pub use lazy::{
    LazyColumnParams, LazyContentPadding, LazyItems, LazyItemsFn, LazyListError, LazyListItem,
    LazyListLayout, LazyListSemantics, LazyListState, LazyScroll, NotComposed, index_for_key,
};
pub use lazy_host::{LazyItemMeasure, LazyLists, LazyOutcome, LazyPlacement};
pub use modifier::{BaselineLine, ChildAlignment, FillDirection, IntrinsicSize, LayoutModifier};
pub use tree::{LayoutTree, Node, NodeId, NodeKind};
pub use units::{Density, Dp, LayoutDirection, Rect, Size, round_f32};
