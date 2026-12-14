//! Unidades: `Dp`, densidad, redondeo a píxeles y geometría entera.
//!
//! El diseño trabaja en píxeles enteros, igual que Compose. Las conversiones
//! reproducen bit a bit la aritmética de `Float` de Kotlin en la JVM (IEEE 754
//! de precisión simple, estricto desde Java 17), de modo que los redondeos
//! coinciden con los de Compose en cualquier densidad.

use crate::constraints::Constraints;

/// `Float.fastRoundToInt()`: el entero más cercano, con los empates hacia
/// +infinito; NaN da 0 y los valores fuera de rango se saturan.
///
/// Portado de `Math.round(float)` de OpenJDK 21, que es la implementación de
/// `fastRoundToInt` en la JVM (androidx `compose/ui/ui-util` 1.13.0,
/// `InlineClassHelper.jvmAndAndroid.kt`). No equivale a `f32::round` (que
/// rompe los empates alejándose de cero) ni a `floor(x + 0.5)` (que falla con
/// 0.49999997).
pub fn round_f32(a: f32) -> i32 {
    const SIGNIFICAND_WIDTH: i32 = 24;
    const EXP_BIAS: i32 = 127;
    const EXP_BIT_MASK: i32 = 0x7F80_0000;
    const SIGNIF_BIT_MASK: i32 = 0x007F_FFFF;
    let int_bits = a.to_bits() as i32;
    let biased_exp = (int_bits & EXP_BIT_MASK) >> (SIGNIFICAND_WIDTH - 1);
    let shift = (SIGNIFICAND_WIDTH - 2 + EXP_BIAS) - biased_exp;
    if (shift & -32) == 0 {
        // 0 <= shift < 32: hay bits fraccionarios que redondear.
        let mut r = (int_bits & SIGNIF_BIT_MASK) | (SIGNIF_BIT_MASK + 1);
        if int_bits < 0 {
            r = -r;
        }
        ((r >> shift) + 1) >> 1
    } else {
        // NaN, infinito, ya entero o demasiado pequeño: conversión de Java
        // `(int) a`, que satura y lleva NaN a 0 igual que `as` en Rust.
        a as i32
    }
}

/// Píxeles independientes de la densidad (`androidx.compose.ui.unit.Dp`).
#[derive(Clone, Copy, Debug, PartialEq, PartialOrd, Default)]
pub struct Dp(pub f32);

impl Dp {
    /// `Dp.Unspecified` (NaN): "sin valor", p. ej. en `sizeIn`.
    pub const UNSPECIFIED: Dp = Dp(f32::NAN);
    /// `Dp.Infinity`.
    pub const INFINITY: Dp = Dp(f32::INFINITY);
    /// `0.dp`.
    pub const ZERO: Dp = Dp(0.0);

    /// `Dp.isSpecified`: falso solo para NaN.
    pub const fn is_specified(self) -> bool {
        !self.0.is_nan()
    }

    /// `Density.toPx()`: `value * density` en `f32`.
    pub fn to_px(self, density: Density) -> f32 {
        self.0 * density.density
    }

    /// `Density.roundToPx()` (ui-unit 1.13.0, `Density.kt`): si el producto es
    /// infinito (de cualquier signo) devuelve `Constraints.Infinity`; si no,
    /// [`round_f32`]. `Dp::UNSPECIFIED` da 0.
    pub fn round_to_px(self, density: Density) -> i32 {
        let px = self.to_px(density);
        if px.is_infinite() {
            Constraints::INFINITY
        } else {
            round_f32(px)
        }
    }
}

/// Densidad de pantalla (`androidx.compose.ui.unit.Density`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Density {
    /// Factor de escala de `Dp` a píxeles (1.0 = mdpi).
    pub density: f32,
    /// Escala de fuente; el diseño no la usa, pero viaja con la densidad como
    /// en Compose.
    pub font_scale: f32,
}

impl Density {
    pub const fn new(density: f32, font_scale: f32) -> Self {
        Density {
            density,
            font_scale,
        }
    }
}

impl Default for Density {
    fn default() -> Self {
        Density::new(1.0, 1.0)
    }
}

/// Dirección de lectura (`LocalLayoutDirection`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum LayoutDirection {
    #[default]
    Ltr,
    Rtl,
}

/// Tamaño en píxeles enteros (`IntSize`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct Size {
    pub width: i32,
    pub height: i32,
}

impl Size {
    pub const fn new(width: i32, height: i32) -> Self {
        Size { width, height }
    }
}

/// Rectángulo en píxeles de la raíz: esquina superior izquierda y tamaño.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, width: i32, height: i32) -> Self {
        Rect {
            x,
            y,
            width,
            height,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_matches_java_math_round() {
        // Empates hacia +infinito.
        assert_eq!(round_f32(0.5), 1);
        assert_eq!(round_f32(1.5), 2);
        assert_eq!(round_f32(2.5), 3);
        assert_eq!(round_f32(-0.5), 0);
        assert_eq!(round_f32(-1.5), -1);
        assert_eq!(round_f32(-2.5), -2);
        // El caso clásico de floor(x + 0.5).
        assert_eq!(round_f32(0.499_999_97), 0);
        assert_eq!(round_f32(-0.0), 0);
        assert_eq!(round_f32(f32::NAN), 0);
        assert_eq!(round_f32(f32::INFINITY), i32::MAX);
        assert_eq!(round_f32(f32::NEG_INFINITY), i32::MIN);
        assert_eq!(round_f32(3.0e10), i32::MAX);
        assert_eq!(round_f32(-3.0e10), i32::MIN);
        assert_eq!(round_f32(8_388_609.0), 8_388_609);
        assert_eq!(round_f32(1.0e-40), 0);
    }

    #[test]
    fn round_to_px_matches_compose() {
        let d = Density::new(2.625, 1.0);
        assert_eq!(Dp(1.0).round_to_px(d), 3);
        assert_eq!(Dp(2.0).round_to_px(d), 5); // 5.25
        assert_eq!(Dp(10.0).round_to_px(d), 26); // 26.25
        assert_eq!(Dp(-2.0).round_to_px(d), -5);
        assert_eq!(Dp::INFINITY.round_to_px(d), Constraints::INFINITY);
        assert_eq!(Dp(f32::NEG_INFINITY).round_to_px(d), Constraints::INFINITY);
        assert_eq!(Dp::UNSPECIFIED.round_to_px(d), 0);
        let d = Density::new(1.5, 1.0);
        assert_eq!(Dp(1.0).round_to_px(d), 2); // 1.5 -> 2
        assert_eq!(Dp(-1.0).round_to_px(d), -1); // -1.5 -> -1
    }
}
