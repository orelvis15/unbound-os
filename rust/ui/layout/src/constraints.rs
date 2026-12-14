//! Restricciones de medida (`androidx.compose.ui.unit.Constraints`).
//!
//! Portado de `Constraints.kt` (androidx `compose/ui/ui-unit` 1.13.0). Compose
//! empaqueta las cuatro cotas en un `Long` con un reparto variable de bits
//! entre ancho y alto; aquí se guardan como cuatro `i32`, pero cada creación
//! dentro del motor comprueba las mismas precondiciones y el mismo límite de
//! codificación ([`Constraints::check`]), de modo que el motor falla
//! exactamente donde Compose lanzaría `IllegalArgumentException`.

use crate::units::Size;

/// Cotas mínimas y máximas de ancho y alto, en píxeles.
///
/// `max_width`/`max_height` valen [`Constraints::INFINITY`] cuando no hay cota.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Constraints {
    pub min_width: i32,
    pub max_width: i32,
    pub min_height: i32,
    pub max_height: i32,
}

/// Motivo por el que unas restricciones no existirían en Compose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConstraintsError {
    /// Falla la precondición de `Constraints(...)`: máximos menores que los
    /// mínimos o mínimos negativos.
    Invalid,
    /// "Can't represent a width of W and height of H in Constraints": los
    /// valores no caben en los 62 bits de la codificación de Compose.
    Unrepresentable { width: i32, height: i32 },
}

// Constantes de la codificación (Constraints.kt).
const MIN_FOCUS_BITS: i32 = 16;
const MAX_ALLOWED_FOR_MIN_FOCUS_BITS: i32 = (1 << (31 - MIN_FOCUS_BITS)) - 2;
const MIN_FOCUS_MASK: i32 = 0xFFFF;
const MIN_NON_FOCUS_BITS: i32 = 15;
const MAX_ALLOWED_FOR_MIN_NON_FOCUS_BITS: i32 = (1 << (31 - MIN_NON_FOCUS_BITS)) - 2;
const MIN_NON_FOCUS_MASK: i32 = 0x7FFF;
const MAX_FOCUS_BITS: i32 = 18;
const MAX_ALLOWED_FOR_MAX_FOCUS_BITS: i32 = (1 << (31 - MAX_FOCUS_BITS)) - 2;
const MAX_FOCUS_MASK: i32 = 0x3FFFF;
const MAX_NON_FOCUS_BITS: i32 = 13;
const MAX_ALLOWED_FOR_MAX_NON_FOCUS_BITS: i32 = (1 << (31 - MAX_NON_FOCUS_BITS)) - 2;
const MAX_NON_FOCUS_MASK: i32 = 0x1FFF;

/// `bitsNeedForSizeUnchecked`: bits que necesita un tamaño (255 = no cabe).
const fn bits_need_for_size(size: i32) -> i32 {
    if size < MAX_NON_FOCUS_MASK {
        MAX_NON_FOCUS_BITS
    } else if size < MIN_NON_FOCUS_MASK {
        MIN_NON_FOCUS_BITS
    } else if size < MIN_FOCUS_MASK {
        MIN_FOCUS_BITS
    } else if size < MAX_FOCUS_MASK {
        MAX_FOCUS_BITS
    } else {
        255
    }
}

/// `maxAllowedForSize`; `size` ya viene acotado por debajo de `MAX_FOCUS_MASK`.
const fn max_allowed_for_size(size: i32) -> i32 {
    if size < MAX_NON_FOCUS_MASK {
        MAX_ALLOWED_FOR_MAX_NON_FOCUS_BITS
    } else if size < MIN_NON_FOCUS_MASK {
        MAX_ALLOWED_FOR_MIN_NON_FOCUS_BITS
    } else if size < MIN_FOCUS_MASK {
        MAX_ALLOWED_FOR_MIN_FOCUS_BITS
    } else {
        MAX_ALLOWED_FOR_MAX_FOCUS_BITS
    }
}

/// `Int.fastCoerceIn(min, max)`: primero `atLeast(min)` y después
/// `atMost(max)`, sin validar el rango (si `min > max` gana `max`).
#[inline]
pub(crate) const fn coerce_in(value: i32, min: i32, max: i32) -> i32 {
    let v = if value < min { min } else { value };
    if v > max { max } else { v }
}

impl Constraints {
    /// `Constraints.Infinity`.
    pub const INFINITY: i32 = i32::MAX;

    /// `Constraints()`: sin cotas.
    pub const UNBOUNDED: Constraints = Constraints::new(0, Self::INFINITY, 0, Self::INFINITY);

    /// Construye sin validar; ver [`Constraints::check`].
    pub const fn new(min_width: i32, max_width: i32, min_height: i32, max_height: i32) -> Self {
        Constraints {
            min_width,
            max_width,
            min_height,
            max_height,
        }
    }

    /// `Constraints.fixed(width, height)`.
    pub const fn fixed(width: i32, height: i32) -> Self {
        Constraints::new(width, width, height, height)
    }

    /// `Constraints.fixedWidth(width)`.
    pub const fn fixed_width(width: i32) -> Self {
        Constraints::new(width, width, 0, Self::INFINITY)
    }

    /// `Constraints.fixedHeight(height)`.
    pub const fn fixed_height(height: i32) -> Self {
        Constraints::new(0, Self::INFINITY, height, height)
    }

    /// Comprueba lo mismo que la función `Constraints(...)` de Compose: la
    /// precondición (`max >= min >= 0`) y que la pareja de tamaños quepa en la
    /// codificación de 64 bits (`createConstraints`).
    pub const fn check(self) -> Result<Constraints, ConstraintsError> {
        if !(self.max_width >= self.min_width
            && self.max_height >= self.min_height
            && self.min_width >= 0
            && self.min_height >= 0)
        {
            return Err(ConstraintsError::Invalid);
        }
        let height = if self.max_height == Self::INFINITY {
            self.min_height
        } else {
            self.max_height
        };
        let width = if self.max_width == Self::INFINITY {
            self.min_width
        } else {
            self.max_width
        };
        if bits_need_for_size(width) + bits_need_for_size(height) > 31 {
            return Err(ConstraintsError::Unrepresentable { width, height });
        }
        Ok(self)
    }

    pub const fn has_bounded_width(&self) -> bool {
        self.max_width != Self::INFINITY
    }

    pub const fn has_bounded_height(&self) -> bool {
        self.max_height != Self::INFINITY
    }

    pub const fn has_fixed_width(&self) -> bool {
        self.min_width == self.max_width
    }

    pub const fn has_fixed_height(&self) -> bool {
        self.min_height == self.max_height
    }

    /// `isZero`: algún máximo vale 0.
    pub const fn is_zero(&self) -> bool {
        self.max_width == 0 || self.max_height == 0
    }

    /// `copyMaxDimensions()`: mismos máximos y mínimos a cero.
    pub const fn copy_max_dimensions(&self) -> Constraints {
        Constraints::new(0, self.max_width, 0, self.max_height)
    }

    /// `Constraints.constrain(otherConstraints)`: lleva `other` dentro de
    /// `self` cota a cota.
    pub const fn constrain(&self, other: Constraints) -> Constraints {
        Constraints::new(
            coerce_in(other.min_width, self.min_width, self.max_width),
            coerce_in(other.max_width, self.min_width, self.max_width),
            coerce_in(other.min_height, self.min_height, self.max_height),
            coerce_in(other.max_height, self.min_height, self.max_height),
        )
    }

    /// `Constraints.constrain(size)`.
    pub const fn constrain_size(&self, size: Size) -> Size {
        Size::new(
            coerce_in(size.width, self.min_width, self.max_width),
            coerce_in(size.height, self.min_height, self.max_height),
        )
    }

    /// `constrainWidth`.
    pub const fn constrain_width(&self, width: i32) -> i32 {
        coerce_in(width, self.min_width, self.max_width)
    }

    /// `constrainHeight`.
    pub const fn constrain_height(&self, height: i32) -> i32 {
        coerce_in(height, self.min_height, self.max_height)
    }

    /// `isSatisfiedBy(size)`.
    pub const fn is_satisfied_by(&self, size: Size) -> bool {
        size.width >= self.min_width
            && size.width <= self.max_width
            && size.height >= self.min_height
            && size.height <= self.max_height
    }

    /// `Constraints.offset(horizontal, vertical)`: desplaza las cotas sin bajar
    /// de cero; los máximos infinitos siguen siéndolo.
    pub const fn offset(&self, horizontal: i32, vertical: i32) -> Constraints {
        const fn add_max(max: i32, value: i32) -> i32 {
            if max == Constraints::INFINITY {
                max
            } else {
                let v = max.wrapping_add(value);
                if v < 0 { 0 } else { v }
            }
        }
        let min_w = self.min_width.wrapping_add(horizontal);
        let min_h = self.min_height.wrapping_add(vertical);
        Constraints::new(
            if min_w < 0 { 0 } else { min_w },
            add_max(self.max_width, horizontal),
            if min_h < 0 { 0 } else { min_h },
            add_max(self.max_height, vertical),
        )
    }

    /// `Constraints.fitPrioritizingWidth`: recorta el alto para que el ancho
    /// pedido quepa en la codificación. El resultado aún pasa por
    /// [`Constraints::check`] (la precondición), como en Compose.
    pub const fn fit_prioritizing_width(
        min_width: i32,
        max_width: i32,
        min_height: i32,
        max_height: i32,
    ) -> Result<Constraints, ConstraintsError> {
        let min_w = min(min_width, MAX_FOCUS_MASK - 1);
        let max_w = if max_width == Self::INFINITY {
            Self::INFINITY
        } else {
            min(max_width, MAX_FOCUS_MASK - 1)
        };
        let consumed = if max_w == Self::INFINITY {
            min_w
        } else {
            max_w
        };
        let max_allowed = max_allowed_for_size(consumed);
        let max_h = if max_height == Self::INFINITY {
            Self::INFINITY
        } else {
            min(max_allowed, max_height)
        };
        let min_h = min(max_allowed, min_height);
        Constraints::new(min_w, max_w, min_h, max_h).check()
    }

    /// `Constraints.fitPrioritizingHeight`.
    pub const fn fit_prioritizing_height(
        min_width: i32,
        max_width: i32,
        min_height: i32,
        max_height: i32,
    ) -> Result<Constraints, ConstraintsError> {
        let min_h = min(min_height, MAX_FOCUS_MASK - 1);
        let max_h = if max_height == Self::INFINITY {
            Self::INFINITY
        } else {
            min(max_height, MAX_FOCUS_MASK - 1)
        };
        let consumed = if max_h == Self::INFINITY {
            min_h
        } else {
            max_h
        };
        let max_allowed = max_allowed_for_size(consumed);
        let max_w = if max_width == Self::INFINITY {
            Self::INFINITY
        } else {
            min(max_allowed, max_width)
        };
        let min_w = min(max_allowed, min_width);
        Constraints::new(min_w, max_w, min_h, max_h).check()
    }
}

impl Default for Constraints {
    fn default() -> Self {
        Constraints::UNBOUNDED
    }
}

const fn min(a: i32, b: i32) -> i32 {
    if a < b { a } else { b }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encoding_limits_match_compose() {
        // 13 + 18 bits: cabe.
        assert!(Constraints::new(0, 8190, 0, 262_142).check().is_ok());
        // 15 + 18 bits: no cabe.
        assert_eq!(
            Constraints::new(0, 8191, 0, 262_142).check(),
            Err(ConstraintsError::Unrepresentable {
                width: 8191,
                height: 262_142
            })
        );
        // Con máximo infinito cuenta el mínimo.
        assert!(
            Constraints::new(65_534, Constraints::INFINITY, 0, 0)
                .check()
                .is_ok()
        );
        assert!(
            Constraints::new(262_143, Constraints::INFINITY, 0, 0)
                .check()
                .is_err()
        );
        assert_eq!(
            Constraints::new(5, 4, 0, 0).check(),
            Err(ConstraintsError::Invalid)
        );
        assert_eq!(
            Constraints::new(-1, 4, 0, 0).check(),
            Err(ConstraintsError::Invalid)
        );
    }

    #[test]
    fn offset_and_constrain() {
        let c = Constraints::new(10, 100, 20, Constraints::INFINITY);
        assert_eq!(
            c.offset(-30, -5),
            Constraints::new(0, 70, 15, Constraints::INFINITY)
        );
        assert_eq!(c.offset(-200, 0).max_width, 0);
        let o = Constraints::new(0, 500, 30, 40);
        assert_eq!(c.constrain(o), Constraints::new(10, 100, 30, 40));
        assert_eq!(
            c.copy_max_dimensions(),
            Constraints::new(0, 100, 0, Constraints::INFINITY)
        );
    }

    #[test]
    fn fit_prioritizing() {
        let c = Constraints::fit_prioritizing_width(0, 100_000, 0, 100_000).unwrap();
        assert_eq!(c, Constraints::new(0, 100_000, 0, 8190));
        let c = Constraints::fit_prioritizing_height(0, 100_000, 0, 100).unwrap();
        assert_eq!(c, Constraints::new(0, 100_000, 0, 100));
    }
}
