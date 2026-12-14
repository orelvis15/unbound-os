// SPDX-License-Identifier: Apache-2.0
// Port de ZXing 3.5.4 (Copyright 2008 ZXing authors, Apache-2.0):
// com/google/zxing/qrcode/encoder/MaskUtil.java.
//! Penalizaciones de las máscaras y bit de máscara de cada celda (`MaskUtil`).

use crate::byte_matrix::ByteMatrix;

// Pesos de penalización de la sección 6.8.2.1.
const N1: i32 = 3;
const N2: i32 = 3;
const N3: i32 = 40;
const N4: i32 = 10;

/// Regla 1: tramos de 5 o más celdas seguidas del mismo color, en filas y en
/// columnas. Ejemplo: 00000 o 11111.
pub(crate) fn apply_mask_penalty_rule1(matrix: &ByteMatrix) -> i32 {
    apply_mask_penalty_rule1_internal(matrix, true)
        + apply_mask_penalty_rule1_internal(matrix, false)
}

/// Regla 2: bloques de 2×2 del mismo color. Equivale a la regla de la norma
/// (bloques de M×N con penalización proporcional a (M-1)×(N-1)), porque ese
/// es el número de bloques de 2×2 que contiene uno de M×N.
pub(crate) fn apply_mask_penalty_rule2(matrix: &ByteMatrix) -> i32 {
    let mut penalty = 0;
    let width = matrix.width();
    let height = matrix.height();
    for y in 0..height.saturating_sub(1) {
        let array_y = matrix.row(y);
        let array_y1 = matrix.row(y + 1);
        for x in 0..width.saturating_sub(1) {
            let value = array_y[x];
            if value == array_y[x + 1] && value == array_y1[x] && value == array_y1[x + 1] {
                penalty += 1;
            }
        }
    }
    N2 * penalty
}

/// Regla 3: tramos 1:1:3:1:1 oscuros con 4 claros delante o detrás
/// (`1011101` junto a `0000`), en filas y en columnas. Un patrón como
/// `000010111010000` cuenta una sola vez.
pub(crate) fn apply_mask_penalty_rule3(matrix: &ByteMatrix) -> i32 {
    let mut num_penalties = 0;
    let width = matrix.width();
    let height = matrix.height();
    let cell = |x: usize, y: usize| matrix.row(y)[x];
    for y in 0..height {
        for x in 0..width {
            let array_y = matrix.row(y);
            let xi = x as isize;
            if x + 6 < width
                && array_y[x] == 1
                && array_y[x + 1] == 0
                && array_y[x + 2] == 1
                && array_y[x + 3] == 1
                && array_y[x + 4] == 1
                && array_y[x + 5] == 0
                && array_y[x + 6] == 1
                && (is_white_horizontal(array_y, xi - 4, xi)
                    || is_white_horizontal(array_y, xi + 7, xi + 11))
            {
                num_penalties += 1;
            }
            let yi = y as isize;
            if y + 6 < height
                && cell(x, y) == 1
                && cell(x, y + 1) == 0
                && cell(x, y + 2) == 1
                && cell(x, y + 3) == 1
                && cell(x, y + 4) == 1
                && cell(x, y + 5) == 0
                && cell(x, y + 6) == 1
                && (is_white_vertical(matrix, x, yi - 4, yi)
                    || is_white_vertical(matrix, x, yi + 7, yi + 11))
            {
                num_penalties += 1;
            }
        }
    }
    num_penalties * N3
}

/// Si `row_array[from..to]` es todo claro; `false` si el tramo se sale.
fn is_white_horizontal(row_array: &[i8], from: isize, to: isize) -> bool {
    if from < 0 || (row_array.len() as isize) < to {
        return false;
    }
    !row_array[from as usize..to as usize].contains(&1)
}

/// Si la columna `col` es toda clara en las filas `from..to`; `false` si el
/// tramo se sale (`array.length`, el alto, como en Java).
fn is_white_vertical(matrix: &ByteMatrix, col: usize, from: isize, to: isize) -> bool {
    if from < 0 || (matrix.height() as isize) < to {
        return false;
    }
    for i in from as usize..to as usize {
        if matrix.row(i)[col] == 1 {
            return false;
        }
    }
    true
}

/// Regla 4: proporción de celdas oscuras; 10 puntos por cada 5 % de
/// distancia al 50 %.
pub(crate) fn apply_mask_penalty_rule4(matrix: &ByteMatrix) -> i32 {
    let mut num_dark_cells: i64 = 0;
    let width = matrix.width();
    let height = matrix.height();
    for y in 0..height {
        let array_y = matrix.row(y);
        for &cell in &array_y[..width] {
            if cell == 1 {
                num_dark_cells += 1;
            }
        }
    }
    let num_total_cells = (matrix.height() * matrix.width()) as i64;
    let five_percent_variances =
        (num_dark_cells * 2 - num_total_cells).abs() * 10 / num_total_cells;
    five_percent_variances as i32 * N4
}

/// Bit de la máscara `mask_pattern` en (`x`, `y`) (JISX0510:2004, 8.8). Java
/// lanza `IllegalArgumentException` con una máscara fuera de 0–7.
pub(crate) fn get_data_mask_bit(mask_pattern: i32, x: usize, y: usize) -> bool {
    let intermediate = match mask_pattern {
        0 => (y + x) & 0x1,
        1 => y & 0x1,
        2 => x % 3,
        3 => (y + x) % 3,
        4 => ((y / 2) + (x / 3)) & 0x1,
        5 => {
            let temp = y * x;
            (temp & 0x1) + (temp % 3)
        }
        6 => {
            let temp = y * x;
            ((temp & 0x1) + (temp % 3)) & 0x1
        }
        7 => {
            let temp = y * x;
            ((temp % 3) + ((y + x) & 0x1)) & 0x1
        }
        _ => panic!("Invalid mask pattern: {mask_pattern}"),
    };
    intermediate == 0
}

/// Regla 1 en una dirección: filas (`is_horizontal`) o columnas.
fn apply_mask_penalty_rule1_internal(matrix: &ByteMatrix, is_horizontal: bool) -> i32 {
    let mut penalty = 0;
    let i_limit = if is_horizontal {
        matrix.height()
    } else {
        matrix.width()
    };
    let j_limit = if is_horizontal {
        matrix.width()
    } else {
        matrix.height()
    };
    for i in 0..i_limit {
        let mut num_same_bit_cells = 0;
        let mut prev_bit: i8 = -1;
        for j in 0..j_limit {
            let bit = if is_horizontal {
                matrix.row(i)[j]
            } else {
                matrix.row(j)[i]
            };
            if bit == prev_bit {
                num_same_bit_cells += 1;
            } else {
                if num_same_bit_cells >= 5 {
                    penalty += N1 + (num_same_bit_cells - 5);
                }
                num_same_bit_cells = 1; // Cuenta la propia celda.
                prev_bit = bit;
            }
        }
        if num_same_bit_cells >= 5 {
            penalty += N1 + (num_same_bit_cells - 5);
        }
    }
    penalty
}

/// Port de `MaskUtilTestCase`.
#[cfg(test)]
mod tests {
    use super::*;

    /// Matriz `width` × `height` con las celdas dadas por filas.
    fn matrix(width: usize, height: usize, cells: &[i8]) -> ByteMatrix {
        let mut m = ByteMatrix::new(width, height);
        for y in 0..height {
            for x in 0..width {
                m.set(x, y, cells[y * width + x]);
            }
        }
        m
    }

    #[test]
    fn apply_mask_penalty_rule1_cases() {
        assert_eq!(0, apply_mask_penalty_rule1(&matrix(4, 1, &[0, 0, 0, 0])));
        // Horizontal.
        let mut m = matrix(6, 1, &[0, 0, 0, 0, 0, 1]);
        assert_eq!(3, apply_mask_penalty_rule1(&m));
        m.set(5, 0, 0);
        assert_eq!(4, apply_mask_penalty_rule1(&m));
        // Vertical.
        let mut m = matrix(1, 6, &[0, 0, 0, 0, 0, 1]);
        assert_eq!(3, apply_mask_penalty_rule1(&m));
        m.set(0, 5, 0);
        assert_eq!(4, apply_mask_penalty_rule1(&m));
    }

    #[test]
    fn apply_mask_penalty_rule2_cases() {
        assert_eq!(0, apply_mask_penalty_rule2(&matrix(1, 1, &[0])));
        assert_eq!(0, apply_mask_penalty_rule2(&matrix(2, 2, &[0, 0, 0, 1])));
        assert_eq!(3, apply_mask_penalty_rule2(&matrix(2, 2, &[0, 0, 0, 0])));
        // Cuatro bloques de 2×2.
        assert_eq!(3 * 4, apply_mask_penalty_rule2(&matrix(3, 3, &[0; 9])));
    }

    #[test]
    fn apply_mask_penalty_rule3_cases() {
        // Horizontal 00001011101.
        let cells = [0, 0, 0, 0, 1, 0, 1, 1, 1, 0, 1];
        assert_eq!(40, apply_mask_penalty_rule3(&matrix(11, 1, &cells)));
        // Horizontal 10111010000.
        let cells = [1, 0, 1, 1, 1, 0, 1, 0, 0, 0, 0];
        assert_eq!(40, apply_mask_penalty_rule3(&matrix(11, 1, &cells)));
        // Horizontal 1011101.
        let cells = [1, 0, 1, 1, 1, 0, 1];
        assert_eq!(0, apply_mask_penalty_rule3(&matrix(7, 1, &cells)));
        // Vertical 00001011101.
        let cells = [0, 0, 0, 0, 1, 0, 1, 1, 1, 0, 1];
        assert_eq!(40, apply_mask_penalty_rule3(&matrix(1, 11, &cells)));
        // Vertical 10111010000 (Java no comprueba este caso; se añade aquí).
        let cells = [1, 0, 1, 1, 1, 0, 1, 0, 0, 0, 0];
        assert_eq!(40, apply_mask_penalty_rule3(&matrix(1, 11, &cells)));
        // Vertical 1011101.
        let cells = [1, 0, 1, 1, 1, 0, 1];
        assert_eq!(0, apply_mask_penalty_rule3(&matrix(1, 7, &cells)));
    }

    #[test]
    fn apply_mask_penalty_rule4_cases() {
        // 0 % de celdas oscuras.
        assert_eq!(100, apply_mask_penalty_rule4(&matrix(1, 1, &[0])));
        // 50 % (el original lo llama «5 %»).
        assert_eq!(0, apply_mask_penalty_rule4(&matrix(2, 1, &[1, 0])));
        // 66,67 %.
        let cells = [0, 1, 1, 1, 1, 0];
        assert_eq!(30, apply_mask_penalty_rule4(&matrix(6, 1, &cells)));
    }

    fn test_get_data_mask_bit_internal(mask_pattern: i32, expected: [[u8; 6]; 6]) -> bool {
        for (y, row) in expected.iter().enumerate() {
            for (x, &cell) in row.iter().enumerate() {
                if (cell == 1) != get_data_mask_bit(mask_pattern, x, y) {
                    return false;
                }
            }
        }
        true
    }

    // Máscaras de la página 43 de JISX0510:2004.
    #[test]
    fn get_data_mask_bit_cases() {
        let mask0 = [
            [1, 0, 1, 0, 1, 0],
            [0, 1, 0, 1, 0, 1],
            [1, 0, 1, 0, 1, 0],
            [0, 1, 0, 1, 0, 1],
            [1, 0, 1, 0, 1, 0],
            [0, 1, 0, 1, 0, 1],
        ];
        assert!(test_get_data_mask_bit_internal(0, mask0));
        let mask1 = [
            [1, 1, 1, 1, 1, 1],
            [0, 0, 0, 0, 0, 0],
            [1, 1, 1, 1, 1, 1],
            [0, 0, 0, 0, 0, 0],
            [1, 1, 1, 1, 1, 1],
            [0, 0, 0, 0, 0, 0],
        ];
        assert!(test_get_data_mask_bit_internal(1, mask1));
        let mask2 = [
            [1, 0, 0, 1, 0, 0],
            [1, 0, 0, 1, 0, 0],
            [1, 0, 0, 1, 0, 0],
            [1, 0, 0, 1, 0, 0],
            [1, 0, 0, 1, 0, 0],
            [1, 0, 0, 1, 0, 0],
        ];
        assert!(test_get_data_mask_bit_internal(2, mask2));
        let mask3 = [
            [1, 0, 0, 1, 0, 0],
            [0, 0, 1, 0, 0, 1],
            [0, 1, 0, 0, 1, 0],
            [1, 0, 0, 1, 0, 0],
            [0, 0, 1, 0, 0, 1],
            [0, 1, 0, 0, 1, 0],
        ];
        assert!(test_get_data_mask_bit_internal(3, mask3));
        let mask4 = [
            [1, 1, 1, 0, 0, 0],
            [1, 1, 1, 0, 0, 0],
            [0, 0, 0, 1, 1, 1],
            [0, 0, 0, 1, 1, 1],
            [1, 1, 1, 0, 0, 0],
            [1, 1, 1, 0, 0, 0],
        ];
        assert!(test_get_data_mask_bit_internal(4, mask4));
        let mask5 = [
            [1, 1, 1, 1, 1, 1],
            [1, 0, 0, 0, 0, 0],
            [1, 0, 0, 1, 0, 0],
            [1, 0, 1, 0, 1, 0],
            [1, 0, 0, 1, 0, 0],
            [1, 0, 0, 0, 0, 0],
        ];
        assert!(test_get_data_mask_bit_internal(5, mask5));
        let mask6 = [
            [1, 1, 1, 1, 1, 1],
            [1, 1, 1, 0, 0, 0],
            [1, 1, 0, 1, 1, 0],
            [1, 0, 1, 0, 1, 0],
            [1, 0, 1, 1, 0, 1],
            [1, 0, 0, 0, 1, 1],
        ];
        assert!(test_get_data_mask_bit_internal(6, mask6));
        let mask7 = [
            [1, 0, 1, 0, 1, 0],
            [0, 0, 0, 1, 1, 1],
            [1, 0, 0, 0, 1, 1],
            [0, 1, 0, 1, 0, 1],
            [1, 1, 1, 0, 0, 0],
            [0, 1, 1, 1, 0, 0],
        ];
        assert!(test_get_data_mask_bit_internal(7, mask7));
    }

    #[test]
    #[should_panic]
    fn invalid_mask_pattern() {
        get_data_mask_bit(8, 0, 0);
    }
}
