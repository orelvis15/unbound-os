// SPDX-License-Identifier: Apache-2.0
// Port de ZXing 3.5.4 (Copyright 2008 ZXing authors, Apache-2.0):
// com/google/zxing/qrcode/encoder/ByteMatrix.java.
//! Matriz de trabajo del codificador (`ByteMatrix`).

use std::fmt;

/// `ByteMatrix`: celdas de -1 (vacía), 0 (claro) o 1 (oscuro), por filas;
/// `get(x, y)` es la celda de la columna `x` y la fila `y`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ByteMatrix {
    bytes: Vec<i8>,
    width: usize,
    height: usize,
}

impl ByteMatrix {
    /// Matriz `width` × `height` a 0, como `new byte[height][width]`.
    pub(crate) fn new(width: usize, height: usize) -> ByteMatrix {
        ByteMatrix {
            bytes: vec![0; width * height],
            width,
            height,
        }
    }

    pub(crate) fn height(&self) -> usize {
        self.height
    }

    pub(crate) fn width(&self) -> usize {
        self.width
    }

    pub(crate) fn get(&self, x: usize, y: usize) -> i8 {
        assert!(x < self.width, "x fuera de la matriz");
        self.bytes[y * self.width + x]
    }

    /// La fila `y`: `getArray()[y]`.
    pub(crate) fn row(&self, y: usize) -> &[i8] {
        &self.bytes[y * self.width..(y + 1) * self.width]
    }

    pub(crate) fn set(&mut self, x: usize, y: usize, value: i8) {
        assert!(x < self.width, "x fuera de la matriz");
        self.bytes[y * self.width + x] = value;
    }

    pub(crate) fn set_bool(&mut self, x: usize, y: usize, value: bool) {
        self.set(x, y, i8::from(value));
    }

    pub(crate) fn clear(&mut self, value: i8) {
        self.bytes.fill(value);
    }
}

/// `toString()`: `" 0"`, `" 1"` o `"  "` (vacía) por celda, una fila por línea.
impl fmt::Display for ByteMatrix {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut result = String::with_capacity(2 * self.width * self.height + 2);
        for y in 0..self.height {
            for &cell in self.row(y) {
                result.push_str(match cell {
                    0 => " 0",
                    1 => " 1",
                    _ => "  ",
                });
            }
            result.push('\n');
        }
        f.write_str(&result)
    }
}
