// SPDX-License-Identifier: Apache-2.0
// Port de ZXing 3.5.4 (Copyright 2007 ZXing authors, Apache-2.0):
// com/google/zxing/common/BitMatrix.java.
//! Matriz de bits (`BitMatrix`), con lo que usa el decodificador QR.

use std::fmt;

/// `BitMatrix`: el bit (`x`, `y`) es el bit `x & 0x1f` de la palabra
/// `y * row_size + x / 32`; `true` es oscuro.
///
/// Las coordenadas son `i32` como en Java, y [`BitMatrix::try_get`] calcula
/// el índice igual que Java, sin comprobar `x` contra el ancho: con una `x`
/// fuera de la fila (incluso negativa) se lee el bit que toque de la palabra
/// a la que apunte el índice, como hace `get` en Java. Solo un índice fuera
/// del vector es un error (la `ArrayIndexOutOfBoundsException` que
/// `DefaultGridSampler` convierte en `NotFoundException`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct BitMatrix {
    width: i32,
    height: i32,
    row_size: i32,
    bits: Vec<u32>,
}

impl BitMatrix {
    /// `new BitMatrix(width, height)`. Java lanza `IllegalArgumentException`
    /// si alguna dimensión es menor que 1; aquí es un pánico (los llamadores
    /// lo comprueban antes).
    pub(crate) fn new(width: i32, height: i32) -> BitMatrix {
        assert!(
            width >= 1 && height >= 1,
            "Both dimensions must be greater than 0"
        );
        let row_size = (width + 31) / 32;
        let len = row_size as usize * height as usize;
        BitMatrix {
            width,
            height,
            row_size,
            bits: vec![0; len],
        }
    }

    /// `new BitMatrix(dimension)`: cuadrada.
    pub(crate) fn square(dimension: i32) -> BitMatrix {
        BitMatrix::new(dimension, dimension)
    }

    pub(crate) fn width(&self) -> i32 {
        self.width
    }

    pub(crate) fn height(&self) -> i32 {
        self.height
    }

    /// `y * rowSize + (x / 32)` con la aritmética de `int` de Java (división
    /// hacia cero y desbordamiento circular).
    fn offset(&self, x: i32, y: i32) -> Option<usize> {
        let offset = y.wrapping_mul(self.row_size).wrapping_add(x / 32);
        usize::try_from(offset)
            .ok()
            .filter(|&offset| offset < self.bits.len())
    }

    /// `get(x, y)` tal cual: `None` donde Java lanzaría
    /// `ArrayIndexOutOfBoundsException`.
    pub(crate) fn try_get(&self, x: i32, y: i32) -> Option<bool> {
        let offset = self.offset(x, y)?;
        Some(((self.bits[offset] >> (x & 0x1f)) & 1) != 0)
    }

    /// `get(x, y)`: si el bit está a 1 (oscuro). Todos los llamadores salvo
    /// `DefaultGridSampler` acotan las coordenadas a la matriz; fuera del
    /// vector es un pánico, como la excepción de Java.
    pub(crate) fn get(&self, x: i32, y: i32) -> bool {
        self.try_get(x, y)
            .unwrap_or_else(|| panic!("BitMatrix.get({x}, {y}) fuera de la matriz"))
    }

    /// `set(x, y)`: pone el bit a 1.
    pub(crate) fn set(&mut self, x: i32, y: i32) {
        let offset = self.offset(x, y).expect("BitMatrix.set fuera de la matriz");
        self.bits[offset] |= 1 << (x & 0x1f);
    }

    /// `flip(x, y)`: invierte el bit.
    pub(crate) fn flip(&mut self, x: i32, y: i32) {
        let offset = self
            .offset(x, y)
            .expect("BitMatrix.flip fuera de la matriz");
        self.bits[offset] ^= 1 << (x & 0x1f);
    }

    /// `setRegion(left, top, width, height)`: pone a 1 un rectángulo. Java
    /// lanza `IllegalArgumentException` si no cabe; aquí es un pánico.
    pub(crate) fn set_region(&mut self, left: i32, top: i32, width: i32, height: i32) {
        assert!(top >= 0 && left >= 0, "Left and top must be nonnegative");
        assert!(
            height >= 1 && width >= 1,
            "Height and width must be at least 1"
        );
        let right = left + width;
        let bottom = top + height;
        assert!(
            bottom <= self.height && right <= self.width,
            "The region must fit inside the matrix"
        );
        for y in top..bottom {
            let offset = y * self.row_size;
            for x in left..right {
                self.bits[(offset + (x / 32)) as usize] |= 1 << (x & 0x1f);
            }
        }
    }

    /// `parse(stringRepresentation, setString, unsetString)`, para las
    /// pruebas.
    #[cfg(test)]
    pub(crate) fn parse(representation: &str, set: &str, unset: &str) -> BitMatrix {
        let mut bits = Vec::new();
        let mut row_start = 0;
        let mut row_length: Option<usize> = None;
        let mut rows = 0;
        let mut rest = representation;
        let mut end_row = |bits: &Vec<bool>, row_start: &mut usize| {
            if bits.len() > *row_start {
                let length = bits.len() - *row_start;
                match row_length {
                    None => row_length = Some(length),
                    Some(l) => assert_eq!(l, length, "row lengths do not match"),
                }
                *row_start = bits.len();
                rows += 1;
            }
        };
        while !rest.is_empty() {
            if rest.starts_with('\n') || rest.starts_with('\r') {
                end_row(&bits, &mut row_start);
                rest = &rest[1..];
            } else if let Some(r) = rest.strip_prefix(set) {
                bits.push(true);
                rest = r;
            } else if let Some(r) = rest.strip_prefix(unset) {
                bits.push(false);
                rest = r;
            } else {
                panic!("illegal character encountered: {rest}");
            }
        }
        end_row(&bits, &mut row_start);
        let width = row_length.expect("matriz vacía");
        let mut matrix = BitMatrix::new(width as i32, rows);
        for (i, &bit) in bits.iter().enumerate() {
            if bit {
                matrix.set((i % width) as i32, (i / width) as i32);
            }
        }
        matrix
    }
}

/// `toString()`: `"X "` para 1 y `"  "` para 0, una fila por línea.
impl fmt::Display for BitMatrix {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut result = String::with_capacity((self.height * (self.width + 1)) as usize);
        for y in 0..self.height {
            for x in 0..self.width {
                result.push_str(if self.get(x, y) { "X " } else { "  " });
            }
            result.push('\n');
        }
        f.write_str(&result)
    }
}

/// Port de las partes de `BitMatrixTestCase` que tocan lo portado.
#[cfg(test)]
mod tests {
    use super::*;

    // BitMatrixTestCase.testGetSet.
    #[test]
    fn get_set() {
        let mut matrix = BitMatrix::square(33);
        assert_eq!(33, matrix.height());
        for y in 0..33 {
            for x in 0..33 {
                if y * x % 3 == 0 {
                    matrix.set(x, y);
                }
            }
        }
        for y in 0..33 {
            for x in 0..33 {
                assert_eq!(y * x % 3 == 0, matrix.get(x, y));
            }
        }
    }

    // BitMatrixTestCase.testSetRegion.
    #[test]
    fn set_region() {
        let mut matrix = BitMatrix::square(5);
        matrix.set_region(1, 1, 3, 3);
        for y in 0..5 {
            for x in 0..5 {
                assert_eq!(
                    (1..=3).contains(&y) && (1..=3).contains(&x),
                    matrix.get(x, y)
                );
            }
        }
    }

    // BitMatrixTestCase.testRectangularMatrix (get/set/flip).
    #[test]
    fn rectangular_matrix() {
        let mut matrix = BitMatrix::new(75, 20);
        assert_eq!(75, matrix.width());
        assert_eq!(20, matrix.height());
        matrix.set(10, 0);
        matrix.set(11, 1);
        matrix.set(50, 2);
        matrix.set(51, 3);
        matrix.flip(74, 4);
        matrix.flip(0, 5);
        assert!(matrix.get(10, 0));
        assert!(matrix.get(11, 1));
        assert!(matrix.get(50, 2));
        assert!(matrix.get(51, 3));
        assert!(matrix.get(74, 4));
        assert!(matrix.get(0, 5));
        matrix.flip(50, 2);
        matrix.flip(51, 3);
        assert!(!matrix.get(50, 2));
        assert!(!matrix.get(51, 3));
    }

    // BitMatrixTestCase.testParse y testToString (con "X " y "  ").
    #[test]
    fn parse_and_to_string() {
        let full = BitMatrix::parse("X X X \nX X X \nX X X \n", "X ", "  ");
        assert_eq!(3, full.width());
        assert_eq!(3, full.height());
        for y in 0..3 {
            for x in 0..3 {
                assert!(full.get(x, y));
            }
        }
        let center = BitMatrix::parse("      \n  X   \n      \n", "X ", "  ");
        let mut expected = BitMatrix::square(3);
        expected.set(1, 1);
        assert_eq!(expected, center);
        assert_eq!("      \n  X   \n      \n", center.to_string());
    }

    /// `get` con `x` fuera de la fila lee lo que haya en el vector, como
    /// Java; solo un índice fuera del vector falla.
    #[test]
    fn java_indexing() {
        let mut matrix = BitMatrix::new(40, 3);
        // Fila 1, palabra 0, bit 27: lo que lee Java con x = -5 en la fila 1
        // (-5 / 32 == 0, -5 & 0x1f == 27).
        matrix.set(27, 1);
        assert_eq!(Some(true), matrix.try_get(-5, 1));
        // x = 64 en la fila 0 es la primera palabra de la fila 1 (row_size 2).
        matrix.set(3, 1);
        assert_eq!(Some(true), matrix.try_get(64 + 3, 0));
        assert_eq!(None, matrix.try_get(0, 3));
        assert_eq!(None, matrix.try_get(0, -1));
        assert_eq!(None, matrix.try_get(i32::MAX, i32::MAX));
    }
}
