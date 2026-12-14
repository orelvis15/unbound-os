// SPDX-License-Identifier: Apache-2.0
// Port de ZXing 3.5.4 (Copyright 2007 ZXing authors, Apache-2.0):
// com/google/zxing/ResultPoint.java.
//! Puntos de la imagen (`ResultPoint`) y orden de los tres patrones de
//! posición.

use crate::math_utils;

/// Un punto de la imagen en coordenadas `float` (`ResultPoint`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ResultPoint {
    pub(crate) x: f32,
    pub(crate) y: f32,
}

impl ResultPoint {
    /// `ResultPoint.distance`.
    pub(crate) fn distance(a: ResultPoint, b: ResultPoint) -> f32 {
        math_utils::distance(a.x, a.y, b.x, b.y)
    }

    /// `crossProductZ(pointA, pointB, pointC)`: componente z de BC x BA.
    fn cross_product_z(a: ResultPoint, b: ResultPoint, c: ResultPoint) -> f32 {
        let b_x = b.x;
        let b_y = b.y;
        ((c.x - b_x) * (a.y - b_y)) - ((c.y - b_y) * (a.x - b_x))
    }
}

/// `ResultPoint.orderBestPatterns`: ordena tres patrones como A, B, C, con B
/// en la esquina (el más cercano a los otros dos) y A y C en el sentido que
/// da `crossProductZ >= 0`. Devuelve la permutación: `order[k]` es el índice
/// de entrada que va en la posición `k`.
pub(crate) fn order_best_patterns(patterns: [ResultPoint; 3]) -> [usize; 3] {
    // Distancias entre los centros.
    let zero_one_distance = ResultPoint::distance(patterns[0], patterns[1]);
    let one_two_distance = ResultPoint::distance(patterns[1], patterns[2]);
    let zero_two_distance = ResultPoint::distance(patterns[0], patterns[2]);

    // B es el más cercano a los otros dos; A y C, de momento, al azar.
    let (point_b, mut point_a, mut point_c);
    if one_two_distance >= zero_one_distance && one_two_distance >= zero_two_distance {
        point_b = 0;
        point_a = 1;
        point_c = 2;
    } else if zero_two_distance >= one_two_distance && zero_two_distance >= zero_one_distance {
        point_b = 1;
        point_a = 0;
        point_c = 2;
    } else {
        point_b = 2;
        point_a = 0;
        point_c = 1;
    }

    // Con el producto vectorial se ve si A y C están al revés: BC x BA ha de
    // tener componente z positiva.
    if ResultPoint::cross_product_z(patterns[point_a], patterns[point_b], patterns[point_c]) < 0.0 {
        std::mem::swap(&mut point_a, &mut point_c);
    }

    [point_a, point_b, point_c]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(x: f32, y: f32) -> ResultPoint {
        ResultPoint { x, y }
    }

    /// Las seis permutaciones de un mismo triángulo dan el mismo orden:
    /// abajo a la izquierda, arriba a la izquierda, arriba a la derecha.
    #[test]
    fn order_is_canonical() {
        let bottom_left = p(10.0, 100.0);
        let top_left = p(10.0, 10.0);
        let top_right = p(100.0, 10.0);
        let input = [bottom_left, top_left, top_right];
        let perms = [
            [0, 1, 2],
            [0, 2, 1],
            [1, 0, 2],
            [1, 2, 0],
            [2, 0, 1],
            [2, 1, 0],
        ];
        for perm in perms {
            let patterns = [input[perm[0]], input[perm[1]], input[perm[2]]];
            let order = order_best_patterns(patterns);
            assert_eq!(
                [bottom_left, top_left, top_right],
                [patterns[order[0]], patterns[order[1]], patterns[order[2]]]
            );
        }
    }
}
