//! Alineaciones (`androidx.compose.ui.Alignment`).
//!
//! Portado de `Alignment.kt` (androidx `compose/ui/ui` 1.13.0): `BiasAlignment`,
//! `BiasAlignment.Horizontal/Vertical` y `BiasAbsoluteAlignment`. Todas las
//! alineaciones de Compose son sesgos en [-1, 1] y se calculan en `f32` con el
//! redondeo de [`round_f32`]; las relativas invierten el sesgo horizontal en
//! RTL y las absolutas no.

use crate::units::{LayoutDirection, Size, round_f32};

/// Alineación horizontal (`Alignment.Horizontal`).
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum Horizontal {
    /// `Alignment.Start` (sesgo -1, relativo a la dirección).
    #[default]
    Start,
    /// `Alignment.CenterHorizontally` (sesgo 0).
    CenterHorizontally,
    /// `Alignment.End` (sesgo 1, relativo).
    End,
    /// `AbsoluteAlignment.Left` (sesgo -1 sin invertir en RTL).
    Left,
    /// `AbsoluteAlignment.Right` (sesgo 1 sin invertir en RTL).
    Right,
    /// `BiasAlignment.Horizontal(bias)`.
    Bias(f32),
    /// `BiasAbsoluteAlignment.Horizontal(bias)`.
    AbsoluteBias(f32),
}

/// Alineación vertical (`Alignment.Vertical`).
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum Vertical {
    /// `Alignment.Top` (sesgo -1).
    #[default]
    Top,
    /// `Alignment.CenterVertically` (sesgo 0).
    CenterVertically,
    /// `Alignment.Bottom` (sesgo 1).
    Bottom,
    /// `BiasAlignment.Vertical(bias)`.
    Bias(f32),
}

/// Alineación en dos dimensiones (`Alignment`).
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum Alignment {
    #[default]
    TopStart,
    TopCenter,
    TopEnd,
    CenterStart,
    Center,
    CenterEnd,
    BottomStart,
    BottomCenter,
    BottomEnd,
    /// `AbsoluteAlignment.TopLeft` y compañía: no se invierten en RTL.
    TopLeft,
    TopRight,
    CenterLeft,
    CenterRight,
    BottomLeft,
    BottomRight,
    /// `BiasAlignment(horizontalBias, verticalBias)`.
    Bias {
        horizontal: f32,
        vertical: f32,
    },
    /// `BiasAbsoluteAlignment(horizontalBias, verticalBias)`.
    AbsoluteBias {
        horizontal: f32,
        vertical: f32,
    },
}

impl Horizontal {
    /// Sesgo y si es absoluto.
    const fn bias(self) -> (f32, bool) {
        match self {
            Horizontal::Start => (-1.0, false),
            Horizontal::CenterHorizontally => (0.0, false),
            Horizontal::End => (1.0, false),
            Horizontal::Left => (-1.0, true),
            Horizontal::Right => (1.0, true),
            Horizontal::Bias(b) => (b, false),
            Horizontal::AbsoluteBias(b) => (b, true),
        }
    }

    /// `Alignment.Horizontal.align(size, space, layoutDirection)`.
    pub fn align(self, size: i32, space: i32, direction: LayoutDirection) -> i32 {
        let (bias, absolute) = self.bias();
        let center = space.wrapping_sub(size) as f32 / 2.0;
        let resolved = if absolute || direction == LayoutDirection::Ltr {
            bias
        } else {
            -bias
        };
        round_f32(center * (1.0 + resolved))
    }
}

impl Vertical {
    const fn bias(self) -> f32 {
        match self {
            Vertical::Top => -1.0,
            Vertical::CenterVertically => 0.0,
            Vertical::Bottom => 1.0,
            Vertical::Bias(b) => b,
        }
    }

    /// `Alignment.Vertical.align(size, space)`.
    pub fn align(self, size: i32, space: i32) -> i32 {
        let center = space.wrapping_sub(size) as f32 / 2.0;
        round_f32(center * (1.0 + self.bias()))
    }
}

impl Alignment {
    /// Componente horizontal.
    pub const fn horizontal(self) -> Horizontal {
        match self {
            Alignment::TopStart | Alignment::CenterStart | Alignment::BottomStart => {
                Horizontal::Start
            }
            Alignment::TopCenter | Alignment::Center | Alignment::BottomCenter => {
                Horizontal::CenterHorizontally
            }
            Alignment::TopEnd | Alignment::CenterEnd | Alignment::BottomEnd => Horizontal::End,
            Alignment::TopLeft | Alignment::CenterLeft | Alignment::BottomLeft => Horizontal::Left,
            Alignment::TopRight | Alignment::CenterRight | Alignment::BottomRight => {
                Horizontal::Right
            }
            Alignment::Bias { horizontal, .. } => Horizontal::Bias(horizontal),
            Alignment::AbsoluteBias { horizontal, .. } => Horizontal::AbsoluteBias(horizontal),
        }
    }

    /// Componente vertical.
    pub const fn vertical(self) -> Vertical {
        match self {
            Alignment::TopStart
            | Alignment::TopCenter
            | Alignment::TopEnd
            | Alignment::TopLeft
            | Alignment::TopRight => Vertical::Top,
            Alignment::CenterStart
            | Alignment::Center
            | Alignment::CenterEnd
            | Alignment::CenterLeft
            | Alignment::CenterRight => Vertical::CenterVertically,
            Alignment::BottomStart
            | Alignment::BottomCenter
            | Alignment::BottomEnd
            | Alignment::BottomLeft
            | Alignment::BottomRight => Vertical::Bottom,
            Alignment::Bias { vertical, .. } | Alignment::AbsoluteBias { vertical, .. } => {
                Vertical::Bias(vertical)
            }
        }
    }

    /// `Alignment.align(size, space, layoutDirection)`. `BiasAlignment` y
    /// `BiasAbsoluteAlignment` calculan cada eje con la misma fórmula que sus
    /// componentes, así que el resultado es el de cada eje por separado.
    pub fn align(self, size: Size, space: Size, direction: LayoutDirection) -> (i32, i32) {
        (
            self.horizontal().align(size.width, space.width, direction),
            self.vertical().align(size.height, space.height),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use LayoutDirection::*;

    #[test]
    fn bias_rounding_ties_up() {
        // (5 - 0) / 2 = 2.5 -> 3; (-5) / 2 = -2.5 -> -2.
        assert_eq!(Horizontal::CenterHorizontally.align(0, 5, Ltr), 3);
        assert_eq!(Horizontal::CenterHorizontally.align(5, 0, Ltr), -2);
        assert_eq!(Vertical::CenterVertically.align(0, 5), 3);
        assert_eq!(Horizontal::End.align(10, 100, Ltr), 90);
        assert_eq!(Horizontal::End.align(10, 100, Rtl), 0);
        assert_eq!(Horizontal::Start.align(10, 100, Rtl), 90);
        assert_eq!(Horizontal::Right.align(10, 100, Rtl), 90);
        assert_eq!(Horizontal::Left.align(10, 100, Rtl), 0);
    }

    #[test]
    fn two_dimensional() {
        let s = Size::new(10, 20);
        let space = Size::new(101, 51);
        assert_eq!(Alignment::Center.align(s, space, Ltr), (46, 16));
        assert_eq!(Alignment::BottomEnd.align(s, space, Rtl), (0, 31));
        assert_eq!(Alignment::BottomRight.align(s, space, Rtl), (91, 31));
    }
}
