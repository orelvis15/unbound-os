// SPDX-License-Identifier: Apache-2.0
// Port de ZXing 3.5.4 (Copyright 2012 ZXing authors, Apache-2.0):
// com/google/zxing/common/detector/MathUtils.java.
//! Redondeo y distancias con la aritmética de Java (`MathUtils`).

/// `MathUtils.round(float)`: `(int) (d + (d < 0.0f ? -0.5f : 0.5f))`. Los
/// medios se alejan del cero (distinto de `Math.round`); la conversión trunca
/// hacia cero, satura y da 0 con NaN, igual que `as i32`.
pub(crate) fn round(d: f32) -> i32 {
    (d + if d < 0.0 { -0.5 } else { 0.5 }) as i32
}

/// `MathUtils.distance(float, float, float, float)`: la resta en `float` y la
/// raíz en `double`.
pub(crate) fn distance(a_x: f32, a_y: f32, b_x: f32, b_y: f32) -> f32 {
    let x_diff = f64::from(a_x - b_x);
    let y_diff = f64::from(a_y - b_y);
    (x_diff * x_diff + y_diff * y_diff).sqrt() as f32
}

/// `MathUtils.distance(int, int, int, int)`.
pub(crate) fn distance_int(a_x: i32, a_y: i32, b_x: i32, b_y: i32) -> f32 {
    let x_diff = f64::from(a_x - b_x);
    let y_diff = f64::from(a_y - b_y);
    (x_diff * x_diff + y_diff * y_diff).sqrt() as f32
}

/// Port de `MathUtilsTestCase` (salvo `sum`, que no se usa).
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_cases() {
        assert_eq!(-1, round(-1.0));
        assert_eq!(0, round(0.0));
        assert_eq!(1, round(1.0));
        assert_eq!(2, round(1.9));
        assert_eq!(2, round(2.1));
        assert_eq!(3, round(2.5));
        assert_eq!(-2, round(-1.9));
        assert_eq!(-2, round(-2.1));
        assert_eq!(-3, round(-2.5)); // distinto de Math.round()
        assert_eq!(i32::MAX, round(i32::MAX as f32));
        assert_eq!(i32::MIN, round(i32::MIN as f32));
        assert_eq!(i32::MAX, round(f32::INFINITY));
        assert_eq!(i32::MIN, round(f32::NEG_INFINITY));
        assert_eq!(0, round(f32::NAN));
    }

    #[test]
    fn distance_cases() {
        let eps = 1.0e-8;
        assert!((8.0f64.sqrt() as f32 - distance(1.0, 2.0, 3.0, 4.0)).abs() <= eps);
        assert!(distance(1.0, 2.0, 1.0, 2.0).abs() <= eps);
        assert!((8.0f64.sqrt() as f32 - distance_int(1, 2, 3, 4)).abs() <= eps);
        assert!(distance_int(1, 2, 1, 2).abs() <= eps);
    }
}
