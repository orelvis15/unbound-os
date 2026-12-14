//! Errores de diseño: árboles inválidos y los casos en que Compose lanza una
//! excepción.

use std::fmt;

use crate::tree::NodeId;

/// Por qué no se puede medir y colocar un árbol.
///
/// Las variantes con `key` indican el nodo en el que Compose habría lanzado la
/// excepción equivalente (o el nodo inválido).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayoutError {
    /// El identificador no pertenece al árbol.
    UnknownNode(NodeId),
    /// Un nodo es su propio antecesor.
    Cycle { key: u64 },
    /// Un nodo cuelga de dos padres (un `LayoutNode` solo puede tener uno).
    SharedNode { key: u64 },
    /// Dos nodos alcanzables comparten clave.
    DuplicateKey(u64),
    /// El anidamiento de coordinadores supera [`crate::MAX_DEPTH`].
    DepthLimit { key: u64 },
    /// Una hoja o un `Spacer` con hijos.
    LeafWithChildren { key: u64 },
    /// Disposición de otro eje (p. ej. `Arrangement::Start` en una `Column`).
    InvalidArrangement { key: u64 },
    /// Modificador que Compose rechaza al crearlo (peso <= 0 o NaN, relleno
    /// negativo, relación de aspecto <= 0 o NaN).
    InvalidModifier { key: u64, reason: &'static str },
    /// Precondición de `Constraints(...)` incumplida (máximo < mínimo o mínimo
    /// negativo).
    InvalidConstraints {
        key: u64,
        min_width: i32,
        max_width: i32,
        min_height: i32,
        max_height: i32,
    },
    /// "Can't represent a width of W and height of H in Constraints".
    UnrepresentableConstraints { key: u64, width: i32, height: i32 },
    /// Tamaño medido fuera de `0..=0xFFFFFF` (`checkMeasuredSize`).
    SizeOutOfRange { key: u64, width: i32, height: i32 },
    /// `checkScrollableContainerConstraints`: un contenedor desplazable medido
    /// con máximo infinito en su eje (p. ej. desplazamiento vertical dentro de
    /// otro vertical).
    InfiniteScrollConstraints { key: u64, vertical: bool },
    /// Las restricciones de la raíz no son válidas.
    InvalidRootConstraints,
    /// Faltan por componer los elementos `start..end` de la lista `key`: hay
    /// que componerlos y repetir la pasada.
    LazyMissing { key: u64, start: usize, end: usize },
    /// Lista perezosa sin estado ([`crate::LazyLists`]) o medida intrínseca de
    /// una lista, que Compose no admite en `SubcomposeLayout`.
    LazyUnsupported { key: u64, reason: &'static str },
}

impl fmt::Display for LayoutError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            LayoutError::UnknownNode(id) => write!(f, "nodo desconocido {id:?}"),
            LayoutError::Cycle { key } => write!(f, "ciclo en el nodo {key}"),
            LayoutError::SharedNode { key } => write!(f, "el nodo {key} tiene dos padres"),
            LayoutError::DuplicateKey(key) => write!(f, "clave duplicada {key}"),
            LayoutError::DepthLimit { key } => {
                write!(f, "anidamiento excesivo en el nodo {key}")
            }
            LayoutError::LeafWithChildren { key } => write!(f, "la hoja {key} tiene hijos"),
            LayoutError::InvalidArrangement { key } => {
                write!(f, "disposición de otro eje en el nodo {key}")
            }
            LayoutError::InvalidModifier { key, reason } => {
                write!(f, "modificador inválido en el nodo {key}: {reason}")
            }
            LayoutError::InvalidConstraints {
                key,
                min_width,
                max_width,
                min_height,
                max_height,
            } => write!(
                f,
                "restricciones inválidas en el nodo {key}: \
                 ancho {min_width}..{max_width}, alto {min_height}..{max_height}"
            ),
            LayoutError::UnrepresentableConstraints { key, width, height } => write!(
                f,
                "restricciones no representables en el nodo {key}: ancho {width}, alto {height}"
            ),
            LayoutError::SizeOutOfRange { key, width, height } => {
                write!(
                    f,
                    "tamaño fuera de rango en el nodo {key}: {width}x{height}"
                )
            }
            LayoutError::InfiniteScrollConstraints { key, vertical } => write!(
                f,
                "contenedor desplazable {} medido con máximo infinito en el nodo {key}",
                if vertical { "vertical" } else { "horizontal" }
            ),
            LayoutError::InvalidRootConstraints => write!(f, "restricciones de raíz inválidas"),
            LayoutError::LazyMissing { key, start, end } => {
                write!(
                    f,
                    "lista {key}: faltan por componer los elementos {start}..{end}"
                )
            }
            LayoutError::LazyUnsupported { key, reason } => write!(f, "lista {key}: {reason}"),
        }
    }
}

impl std::error::Error for LayoutError {}
