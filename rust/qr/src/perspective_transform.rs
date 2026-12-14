// SPDX-License-Identifier: Apache-2.0
// Port de ZXing 3.5.4 (Copyright 2007 ZXing authors, Apache-2.0):
// com/google/zxing/common/PerspectiveTransform.java.
//! Transformación de perspectiva entre cuadriláteros
//! (`PerspectiveTransform`), en `float` como en Java y con las operaciones en
//! el mismo orden.

/// Matriz 3x3 de la transformación. Los campos se llaman como en Java
/// (`a11`… `a33`); el constructor recibe los coeficientes por columnas,
/// igual que el privado de Java.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PerspectiveTransform {
    a11: f32,
    a12: f32,
    a13: f32,
    a21: f32,
    a22: f32,
    a23: f32,
    a31: f32,
    a32: f32,
    a33: f32,
}

impl PerspectiveTransform {
    #[allow(clippy::too_many_arguments)]
    fn new(
        a11: f32,
        a21: f32,
        a31: f32,
        a12: f32,
        a22: f32,
        a32: f32,
        a13: f32,
        a23: f32,
        a33: f32,
    ) -> PerspectiveTransform {
        PerspectiveTransform {
            a11,
            a12,
            a13,
            a21,
            a22,
            a23,
            a31,
            a32,
            a33,
        }
    }

    /// `quadrilateralToQuadrilateral`: lleva (x0, y0)…(x3, y3) a
    /// (x0p, y0p)…(x3p, y3p).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn quadrilateral_to_quadrilateral(
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
        x3: f32,
        y3: f32,
        x0p: f32,
        y0p: f32,
        x1p: f32,
        y1p: f32,
        x2p: f32,
        y2p: f32,
        x3p: f32,
        y3p: f32,
    ) -> PerspectiveTransform {
        let q_to_s = PerspectiveTransform::quadrilateral_to_square(x0, y0, x1, y1, x2, y2, x3, y3);
        let s_to_q =
            PerspectiveTransform::square_to_quadrilateral(x0p, y0p, x1p, y1p, x2p, y2p, x3p, y3p);
        s_to_q.times(&q_to_s)
    }

    /// `transformPoints(float[] points)`: pares x, y en su sitio.
    pub(crate) fn transform_points(&self, points: &mut [f32]) {
        let a11 = self.a11;
        let a12 = self.a12;
        let a13 = self.a13;
        let a21 = self.a21;
        let a22 = self.a22;
        let a23 = self.a23;
        let a31 = self.a31;
        let a32 = self.a32;
        let a33 = self.a33;
        // points.len() ha de ser par (si no, el último se queda igual).
        for pair in points.as_chunks_mut::<2>().0 {
            let x = pair[0];
            let y = pair[1];
            let denominator = a13 * x + a23 * y + a33;
            pair[0] = (a11 * x + a21 * y + a31) / denominator;
            pair[1] = (a12 * x + a22 * y + a32) / denominator;
        }
    }

    /// `squareToQuadrilateral`: del cuadrado unidad a (x0, y0)…(x3, y3).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn square_to_quadrilateral(
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
        x3: f32,
        y3: f32,
    ) -> PerspectiveTransform {
        let dx3 = x0 - x1 + x2 - x3;
        let dy3 = y0 - y1 + y2 - y3;
        if dx3 == 0.0 && dy3 == 0.0 {
            // Afín.
            PerspectiveTransform::new(x1 - x0, x2 - x1, x0, y1 - y0, y2 - y1, y0, 0.0, 0.0, 1.0)
        } else {
            let dx1 = x1 - x2;
            let dx2 = x3 - x2;
            let dy1 = y1 - y2;
            let dy2 = y3 - y2;
            let denominator = dx1 * dy2 - dx2 * dy1;
            let a13 = (dx3 * dy2 - dx2 * dy3) / denominator;
            let a23 = (dx1 * dy3 - dx3 * dy1) / denominator;
            PerspectiveTransform::new(
                x1 - x0 + a13 * x1,
                x3 - x0 + a23 * x3,
                x0,
                y1 - y0 + a13 * y1,
                y3 - y0 + a23 * y3,
                y0,
                a13,
                a23,
                1.0,
            )
        }
    }

    /// `quadrilateralToSquare`: la adjunta hace de inversa.
    #[allow(clippy::too_many_arguments)]
    fn quadrilateral_to_square(
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
        x3: f32,
        y3: f32,
    ) -> PerspectiveTransform {
        PerspectiveTransform::square_to_quadrilateral(x0, y0, x1, y1, x2, y2, x3, y3)
            .build_adjoint()
    }

    /// `buildAdjoint()`: la traspuesta de la matriz de cofactores.
    fn build_adjoint(&self) -> PerspectiveTransform {
        let (a11, a12, a13) = (self.a11, self.a12, self.a13);
        let (a21, a22, a23) = (self.a21, self.a22, self.a23);
        let (a31, a32, a33) = (self.a31, self.a32, self.a33);
        PerspectiveTransform::new(
            a22 * a33 - a23 * a32,
            a23 * a31 - a21 * a33,
            a21 * a32 - a22 * a31,
            a13 * a32 - a12 * a33,
            a11 * a33 - a13 * a31,
            a12 * a31 - a11 * a32,
            a12 * a23 - a13 * a22,
            a13 * a21 - a11 * a23,
            a11 * a22 - a12 * a21,
        )
    }

    /// `times(other)`.
    fn times(&self, other: &PerspectiveTransform) -> PerspectiveTransform {
        let s = self;
        let o = other;
        PerspectiveTransform::new(
            s.a11 * o.a11 + s.a21 * o.a12 + s.a31 * o.a13,
            s.a11 * o.a21 + s.a21 * o.a22 + s.a31 * o.a23,
            s.a11 * o.a31 + s.a21 * o.a32 + s.a31 * o.a33,
            s.a12 * o.a11 + s.a22 * o.a12 + s.a32 * o.a13,
            s.a12 * o.a21 + s.a22 * o.a22 + s.a32 * o.a23,
            s.a12 * o.a31 + s.a22 * o.a32 + s.a32 * o.a33,
            s.a13 * o.a11 + s.a23 * o.a12 + s.a33 * o.a13,
            s.a13 * o.a21 + s.a23 * o.a22 + s.a33 * o.a23,
            s.a13 * o.a31 + s.a23 * o.a32 + s.a33 * o.a33,
        )
    }
}

/// Port de `PerspectiveTransformTestCase`.
#[cfg(test)]
mod tests {
    use super::*;

    const EPSILON: f32 = 1.0e-4;

    fn assert_point_equals(
        expected_x: f32,
        expected_y: f32,
        source_x: f32,
        source_y: f32,
        pt: &PerspectiveTransform,
    ) {
        let mut points = [source_x, source_y];
        pt.transform_points(&mut points);
        assert!((expected_x - points[0]).abs() <= EPSILON, "{points:?}");
        assert!((expected_y - points[1]).abs() <= EPSILON, "{points:?}");
    }

    #[test]
    fn square_to_quadrilateral() {
        let pt = PerspectiveTransform::square_to_quadrilateral(
            2.0, 3.0, 10.0, 4.0, 16.0, 15.0, 4.0, 9.0,
        );
        assert_point_equals(2.0, 3.0, 0.0, 0.0, &pt);
        assert_point_equals(10.0, 4.0, 1.0, 0.0, &pt);
        assert_point_equals(4.0, 9.0, 0.0, 1.0, &pt);
        assert_point_equals(16.0, 15.0, 1.0, 1.0, &pt);
        assert_point_equals(6.535211, 6.8873234, 0.5, 0.5, &pt);
        assert_point_equals(48.0, 42.42857, 1.5, 1.5, &pt);
    }

    #[test]
    fn quadrilateral_to_quadrilateral() {
        let pt = PerspectiveTransform::quadrilateral_to_quadrilateral(
            2.0, 3.0, 10.0, 4.0, 16.0, 15.0, 4.0, 9.0, 103.0, 110.0, 300.0, 120.0, 290.0, 270.0,
            150.0, 280.0,
        );
        assert_point_equals(103.0, 110.0, 2.0, 3.0, &pt);
        assert_point_equals(300.0, 120.0, 10.0, 4.0, &pt);
        assert_point_equals(290.0, 270.0, 16.0, 15.0, &pt);
        assert_point_equals(150.0, 280.0, 4.0, 9.0, &pt);
        assert_point_equals(7.1516876, -64.60185, 0.5, 0.5, &pt);
        assert_point_equals(328.09116, 334.16385, 50.0, 50.0, &pt);
    }
}
