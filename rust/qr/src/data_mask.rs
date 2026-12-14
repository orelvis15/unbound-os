// SPDX-License-Identifier: Apache-2.0
// Port de ZXing 3.5.4 (Copyright 2007 ZXing authors, Apache-2.0):
// com/google/zxing/qrcode/decoder/DataMask.java.
//! Las ocho máscaras de datos (`DataMask`, ISO 18004:2006, 6.8.1).

use crate::bit_matrix::BitMatrix;

/// `DataMask.values()[reference].isMasked(i, j)`: si la máscara `reference`
/// invierte el módulo de la fila `i` y la columna `j`. Las operaciones son
/// las de Java, tal cual (con `i` y `j` no negativos coinciden con las del
/// estándar).
pub(crate) fn is_masked(reference: u8, i: i32, j: i32) -> bool {
    match reference {
        0 => ((i + j) & 0x01) == 0,
        1 => (i & 0x01) == 0,
        2 => j % 3 == 0,
        3 => (i + j) % 3 == 0,
        4 => (((i / 2) + (j / 3)) & 0x01) == 0,
        5 => (i * j) % 6 == 0,
        6 => ((i * j) % 6) < 3,
        7 => ((i + j + ((i * j) % 3)) & 0x01) == 0,
        _ => unreachable!("máscara fuera de 0..8: {reference}"),
    }
}

/// `unmaskBitMatrix(bits, dimension)`: invierte los módulos enmascarados.
/// Aplicarlo dos veces deja la matriz como estaba.
pub(crate) fn unmask_bit_matrix(reference: u8, bits: &mut BitMatrix, dimension: i32) {
    for i in 0..dimension {
        for j in 0..dimension {
            if is_masked(reference, i, j) {
                bits.flip(j, i);
            }
        }
    }
}

/// Port de `DataMaskTestCase`: cada máscara con su condición del estándar,
/// en todas las dimensiones.
#[cfg(test)]
mod tests {
    use super::*;

    fn test_mask_across_dimensions(reference: u8, condition: impl Fn(i32, i32) -> bool) {
        for version in 1..=40 {
            let dimension = 17 + 4 * version;
            let mut bits = BitMatrix::square(dimension);
            unmask_bit_matrix(reference, &mut bits, dimension);
            for i in 0..dimension {
                for j in 0..dimension {
                    assert_eq!(condition(i, j), bits.get(j, i), "({i},{j})");
                }
            }
        }
    }

    #[test]
    fn mask0() {
        test_mask_across_dimensions(0, |i, j| (i + j) % 2 == 0);
    }

    #[test]
    fn mask1() {
        test_mask_across_dimensions(1, |i, _| i % 2 == 0);
    }

    #[test]
    fn mask2() {
        test_mask_across_dimensions(2, |_, j| j % 3 == 0);
    }

    #[test]
    fn mask3() {
        test_mask_across_dimensions(3, |i, j| (i + j) % 3 == 0);
    }

    #[test]
    fn mask4() {
        test_mask_across_dimensions(4, |i, j| (i / 2 + j / 3) % 2 == 0);
    }

    #[test]
    fn mask5() {
        test_mask_across_dimensions(5, |i, j| (i * j) % 2 + (i * j) % 3 == 0);
    }

    #[test]
    fn mask6() {
        test_mask_across_dimensions(6, |i, j| ((i * j) % 2 + (i * j) % 3) % 2 == 0);
    }

    #[test]
    fn mask7() {
        test_mask_across_dimensions(7, |i, j| ((i + j) % 2 + (i * j) % 3) % 2 == 0);
    }

    /// Las mismas máscaras que usa el codificador (`MaskUtil.getDataMaskBit`,
    /// que recibe columna y fila).
    #[test]
    fn same_as_encoder() {
        for reference in 0..8u8 {
            for i in 0..60 {
                for j in 0..60 {
                    assert_eq!(
                        crate::mask_util::get_data_mask_bit(
                            reference as i32,
                            j as usize,
                            i as usize
                        ),
                        is_masked(reference, i, j),
                        "máscara {reference} ({i},{j})"
                    );
                }
            }
        }
    }
}
