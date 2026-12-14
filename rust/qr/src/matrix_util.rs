// SPDX-License-Identifier: Apache-2.0
// Port de ZXing 3.5.4 (Copyright 2008 ZXing authors, Apache-2.0):
// com/google/zxing/qrcode/encoder/MatrixUtil.java y la comprobación de máscara
// de QRCode.java.
//! Construcción de la matriz: patrones fijos, formato, versión y datos con su
//! máscara (`MatrixUtil`).

use crate::Error;
use crate::bit_array::BitArray;
use crate::byte_matrix::ByteMatrix;
use crate::ec_level::EcLevel;
use crate::mask_util;
use crate::version::Version;

/// `QRCode.NUM_MASK_PATTERNS`.
pub(crate) const NUM_MASK_PATTERNS: i32 = 8;

/// `QRCode.isValidMaskPattern`.
pub(crate) fn is_valid_mask_pattern(mask_pattern: i32) -> bool {
    (0..NUM_MASK_PATTERNS).contains(&mask_pattern)
}

const POSITION_DETECTION_PATTERN: [[i8; 7]; 7] = [
    [1, 1, 1, 1, 1, 1, 1],
    [1, 0, 0, 0, 0, 0, 1],
    [1, 0, 1, 1, 1, 0, 1],
    [1, 0, 1, 1, 1, 0, 1],
    [1, 0, 1, 1, 1, 0, 1],
    [1, 0, 0, 0, 0, 0, 1],
    [1, 1, 1, 1, 1, 1, 1],
];

const POSITION_ADJUSTMENT_PATTERN: [[i8; 5]; 5] = [
    [1, 1, 1, 1, 1],
    [1, 0, 0, 0, 1],
    [1, 0, 1, 0, 1],
    [1, 0, 0, 0, 1],
    [1, 1, 1, 1, 1],
];

/// Del apéndice E, tabla 1, de JIS0510X:2004 (p. 71). -1: sin patrón.
#[rustfmt::skip]
const POSITION_ADJUSTMENT_PATTERN_COORDINATE_TABLE: [[i32; 7]; 40] = [
    [-1, -1, -1, -1,  -1,  -1,  -1],  // Versión 1
    [ 6, 18, -1, -1,  -1,  -1,  -1],  // Versión 2
    [ 6, 22, -1, -1,  -1,  -1,  -1],  // Versión 3
    [ 6, 26, -1, -1,  -1,  -1,  -1],  // Versión 4
    [ 6, 30, -1, -1,  -1,  -1,  -1],  // Versión 5
    [ 6, 34, -1, -1,  -1,  -1,  -1],  // Versión 6
    [ 6, 22, 38, -1,  -1,  -1,  -1],  // Versión 7
    [ 6, 24, 42, -1,  -1,  -1,  -1],  // Versión 8
    [ 6, 26, 46, -1,  -1,  -1,  -1],  // Versión 9
    [ 6, 28, 50, -1,  -1,  -1,  -1],  // Versión 10
    [ 6, 30, 54, -1,  -1,  -1,  -1],  // Versión 11
    [ 6, 32, 58, -1,  -1,  -1,  -1],  // Versión 12
    [ 6, 34, 62, -1,  -1,  -1,  -1],  // Versión 13
    [ 6, 26, 46, 66,  -1,  -1,  -1],  // Versión 14
    [ 6, 26, 48, 70,  -1,  -1,  -1],  // Versión 15
    [ 6, 26, 50, 74,  -1,  -1,  -1],  // Versión 16
    [ 6, 30, 54, 78,  -1,  -1,  -1],  // Versión 17
    [ 6, 30, 56, 82,  -1,  -1,  -1],  // Versión 18
    [ 6, 30, 58, 86,  -1,  -1,  -1],  // Versión 19
    [ 6, 34, 62, 90,  -1,  -1,  -1],  // Versión 20
    [ 6, 28, 50, 72,  94,  -1,  -1],  // Versión 21
    [ 6, 26, 50, 74,  98,  -1,  -1],  // Versión 22
    [ 6, 30, 54, 78, 102,  -1,  -1],  // Versión 23
    [ 6, 28, 54, 80, 106,  -1,  -1],  // Versión 24
    [ 6, 32, 58, 84, 110,  -1,  -1],  // Versión 25
    [ 6, 30, 58, 86, 114,  -1,  -1],  // Versión 26
    [ 6, 34, 62, 90, 118,  -1,  -1],  // Versión 27
    [ 6, 26, 50, 74,  98, 122,  -1],  // Versión 28
    [ 6, 30, 54, 78, 102, 126,  -1],  // Versión 29
    [ 6, 26, 52, 78, 104, 130,  -1],  // Versión 30
    [ 6, 30, 56, 82, 108, 134,  -1],  // Versión 31
    [ 6, 34, 60, 86, 112, 138,  -1],  // Versión 32
    [ 6, 30, 58, 86, 114, 142,  -1],  // Versión 33
    [ 6, 34, 62, 90, 118, 146,  -1],  // Versión 34
    [ 6, 30, 54, 78, 102, 126, 150],  // Versión 35
    [ 6, 24, 50, 76, 102, 128, 154],  // Versión 36
    [ 6, 28, 54, 80, 106, 132, 158],  // Versión 37
    [ 6, 32, 58, 84, 110, 136, 162],  // Versión 38
    [ 6, 26, 54, 82, 110, 138, 166],  // Versión 39
    [ 6, 30, 58, 86, 114, 142, 170],  // Versión 40
];

/// Celdas de la información de formato junto a la esquina superior izquierda.
const TYPE_INFO_COORDINATES: [[usize; 2]; 15] = [
    [8, 0],
    [8, 1],
    [8, 2],
    [8, 3],
    [8, 4],
    [8, 5],
    [8, 7],
    [8, 8],
    [7, 8],
    [5, 8],
    [4, 8],
    [3, 8],
    [2, 8],
    [1, 8],
    [0, 8],
];

/// Del apéndice D de JISX0510:2004 (p. 67): 1 1111 0010 0101.
const VERSION_INFO_POLY: u32 = 0x1f25;

// Del apéndice C de JISX0510:2004 (p. 65).
const TYPE_INFO_POLY: u32 = 0x537;
const TYPE_INFO_MASK_PATTERN: u32 = 0x5412;

/// Pone todas las celdas a -1, «vacía».
pub(crate) fn clear_matrix(matrix: &mut ByteMatrix) {
    matrix.clear(-1);
}

/// Construye la matriz con `data_bits`, `ec_level`, `version` y la máscara
/// `mask_pattern`.
pub(crate) fn build_matrix(
    data_bits: &BitArray,
    ec_level: EcLevel,
    version: &Version,
    mask_pattern: i32,
    matrix: &mut ByteMatrix,
) -> Result<(), Error> {
    clear_matrix(matrix);
    embed_basic_patterns(version, matrix)?;
    // La información de formato va en todas las versiones.
    embed_type_info(ec_level, mask_pattern, matrix)?;
    // La de versión, desde la 7.
    maybe_embed_version_info(version, matrix)?;
    // Los datos, al final.
    embed_data_bits(data_bits, mask_pattern, matrix)
}

/// Patrones básicos: de posición con sus separadores, de sincronización, el
/// punto oscuro de abajo a la izquierda y los de alineación si hacen falta.
pub(crate) fn embed_basic_patterns(
    version: &Version,
    matrix: &mut ByteMatrix,
) -> Result<(), Error> {
    // Primero los cuadrados grandes de las esquinas.
    embed_position_detection_patterns_and_separators(matrix)?;
    // Después el punto oscuro de abajo a la izquierda.
    embed_dark_dot_at_left_bottom_corner(matrix)?;

    // Los de alineación aparecen desde la versión 2.
    maybe_embed_position_adjustment_patterns(version, matrix);
    // Los de sincronización, después de los de alineación.
    embed_timing_patterns(matrix);
    Ok(())
}

/// Información de formato: nivel de corrección y máscara.
pub(crate) fn embed_type_info(
    ec_level: EcLevel,
    mask_pattern: i32,
    matrix: &mut ByteMatrix,
) -> Result<(), Error> {
    let mut type_info_bits = BitArray::new();
    make_type_info_bits(ec_level, mask_pattern, &mut type_info_bits)?;

    // Java recorre `typeInfoBits.getSize()` bits: 15, uno por coordenada.
    debug_assert_eq!(type_info_bits.size(), TYPE_INFO_COORDINATES.len());
    for (i, &[x1, y1]) in TYPE_INFO_COORDINATES.iter().enumerate() {
        // Del bit menos significativo al más; el menos significativo es el
        // último de `type_info_bits`.
        let bit = type_info_bits.get(type_info_bits.size() - 1 - i);

        // Junto a la esquina superior izquierda (8.9 de JISX0510:2004, p. 46).
        matrix.set_bool(x1, y1, bit);

        let (x2, y2) = if i < 8 {
            // Esquina superior derecha.
            (matrix.width() - i - 1, 8)
        } else {
            // Esquina inferior izquierda.
            (8, matrix.height() - 7 + (i - 8))
        };
        matrix.set_bool(x2, y2, bit);
    }
    Ok(())
}

/// Información de versión, desde la versión 7 (8.10 de JISX0510:2004, p. 47).
pub(crate) fn maybe_embed_version_info(
    version: &Version,
    matrix: &mut ByteMatrix,
) -> Result<(), Error> {
    if version.version_number() < 7 {
        // Solo hace falta desde la versión 7.
        return Ok(());
    }
    let mut version_info_bits = BitArray::new();
    make_version_info_bits(version, &mut version_info_bits)?;

    let mut bit_index = 6 * 3 - 1; // Baja de 17 a 0.
    for i in 0..6 {
        for j in 0..3 {
            // Del bit menos significativo al más.
            let bit = version_info_bits.get(bit_index);
            bit_index = bit_index.wrapping_sub(1);
            // Esquina inferior izquierda.
            matrix.set_bool(i, matrix.height() - 11 + j, bit);
            // Esquina superior derecha (Java usa el alto también aquí).
            matrix.set_bool(matrix.height() - 11 + j, i, bit);
        }
    }
    Ok(())
}

/// Coloca `data_bits` con la máscara `mask_pattern` (8.7 de JISX0510:2004,
/// p. 38). Con `mask_pattern == -1` no aplica máscara (para pruebas).
pub(crate) fn embed_data_bits(
    data_bits: &BitArray,
    mask_pattern: i32,
    matrix: &mut ByteMatrix,
) -> Result<(), Error> {
    let mut bit_index = 0;
    let mut direction: isize = -1;
    // Desde la celda de abajo a la derecha.
    let mut x = matrix.width() as isize - 1;
    let mut y = matrix.height() as isize - 1;
    while x > 0 {
        // Salta el patrón de sincronización vertical.
        if x == 6 {
            x -= 1;
        }
        while y >= 0 && y < matrix.height() as isize {
            for i in 0..2 {
                let xx = (x - i) as usize;
                let yy = y as usize;
                // Salta las celdas ya ocupadas.
                if !is_empty(matrix.get(xx, yy)) {
                    continue;
                }
                let mut bit;
                if bit_index < data_bits.size() {
                    bit = data_bits.get(bit_index);
                    bit_index += 1;
                } else {
                    // Relleno: si no quedan bits, las celdas restantes van a 0
                    // (8.4.9 de JISX0510:2004, p. 24).
                    bit = false;
                }

                // Sin máscara si mask_pattern es -1.
                if mask_pattern != -1 && mask_util::get_data_mask_bit(mask_pattern, xx, yy) {
                    bit = !bit;
                }
                matrix.set_bool(xx, yy, bit);
            }
            y += direction;
        }
        direction = -direction; // Cambia de sentido.
        y += direction;
        x -= 2; // Una columna doble a la izquierda.
    }
    // Hay que haber usado todos los bits.
    if bit_index != data_bits.size() {
        return Err(Error::Writer(format!(
            "Not all bits consumed: {bit_index}/{}",
            data_bits.size()
        )));
    }
    Ok(())
}

/// Posición del bit a 1 más significativo de `value`, de 1 a 32; 0 si no
/// hay ninguno. `find_msb_set(255) == 8`.
pub(crate) fn find_msb_set(value: u32) -> u32 {
    32 - value.leading_zeros()
}

/// Código BCH de `value` con el polinomio `poly`, para la información de
/// formato y de versión. Ejemplo con la versión 7:
///
/// - f(x) = x^2 + x + 1 (7 = 000111 en 6 bits);
/// - g(x) = x^12 + x^11 + x^10 + x^9 + x^8 + x^5 + x^2 + 1 (norma, p. 67);
/// - f'(x) = f(x) · x^(18 - 6) = x^14 + x^13 + x^12;
/// - el resto de f'(x) / g(x) es x^11 + x^10 + x^7 + x^4 + x^2, en binario
///   110010010100: devuelve 0xc94.
///
/// Los coeficientes son 0 o 1, así que la división se hace con XOR. Java
/// lanza `IllegalArgumentException` con `poly == 0`.
pub(crate) fn calculate_bch_code(value: u32, poly: u32) -> u32 {
    assert!(poly != 0, "0 polynomial");
    // Con el polinomio de versión ("1 1111 0010 0101") msb_set_in_poly es 13;
    // se desplaza 12.
    let msb_set_in_poly = find_msb_set(poly);
    let mut value = value << (msb_set_in_poly - 1);
    // La división, a base de XOR.
    while find_msb_set(value) >= msb_set_in_poly {
        value ^= poly << (find_msb_set(value) - msb_set_in_poly);
    }
    // `value` es ahora el resto, el código BCH.
    value
}

/// Bits de la información de formato: nivel y máscara, con su BCH y la
/// máscara de formato (8.9 de JISX0510:2004, p. 45).
pub(crate) fn make_type_info_bits(
    ec_level: EcLevel,
    mask_pattern: i32,
    bits: &mut BitArray,
) -> Result<(), Error> {
    if !is_valid_mask_pattern(mask_pattern) {
        return Err(Error::Writer("Invalid mask pattern".into()));
    }
    let type_info = (ec_level.bits() << 3) | mask_pattern as u32;
    bits.append_bits(type_info, 5);

    let bch_code = calculate_bch_code(type_info, TYPE_INFO_POLY);
    bits.append_bits(bch_code, 10);

    let mut mask_bits = BitArray::new();
    mask_bits.append_bits(TYPE_INFO_MASK_PATTERN, 15);
    bits.xor(&mask_bits);

    if bits.size() != 15 {
        // Por si acaso.
        return Err(Error::Writer(format!(
            "should not happen but we got: {}",
            bits.size()
        )));
    }
    Ok(())
}

/// Bits de la información de versión (8.10 de JISX0510:2004, p. 45).
pub(crate) fn make_version_info_bits(version: &Version, bits: &mut BitArray) -> Result<(), Error> {
    bits.append_bits(version.version_number(), 6);
    let bch_code = calculate_bch_code(version.version_number(), VERSION_INFO_POLY);
    bits.append_bits(bch_code, 12);

    if bits.size() != 18 {
        // Por si acaso.
        return Err(Error::Writer(format!(
            "should not happen but we got: {}",
            bits.size()
        )));
    }
    Ok(())
}

/// Si la celda está vacía (-1).
fn is_empty(value: i8) -> bool {
    value == -1
}

fn embed_timing_patterns(matrix: &mut ByteMatrix) {
    // El 8 salta los patrones de posición (7) y su separador (1).
    for i in 8..matrix.width().saturating_sub(8) {
        let bit = ((i + 1) % 2) as i8;
        // Línea horizontal.
        if is_empty(matrix.get(i, 6)) {
            matrix.set(i, 6, bit);
        }
        // Línea vertical.
        if is_empty(matrix.get(6, i)) {
            matrix.set(6, i, bit);
        }
    }
}

/// El punto oscuro solitario de abajo a la izquierda (JISX0510:2004, p. 46).
fn embed_dark_dot_at_left_bottom_corner(matrix: &mut ByteMatrix) -> Result<(), Error> {
    if matrix.get(8, matrix.height() - 8) == 0 {
        return Err(Error::Writer("dark dot cell already set".into()));
    }
    matrix.set(8, matrix.height() - 8, 1);
    Ok(())
}

fn embed_horizontal_separation_pattern(
    x_start: usize,
    y_start: usize,
    matrix: &mut ByteMatrix,
) -> Result<(), Error> {
    for x in 0..8 {
        if !is_empty(matrix.get(x_start + x, y_start)) {
            return Err(Error::Writer("separator cell already set".into()));
        }
        matrix.set(x_start + x, y_start, 0);
    }
    Ok(())
}

fn embed_vertical_separation_pattern(
    x_start: usize,
    y_start: usize,
    matrix: &mut ByteMatrix,
) -> Result<(), Error> {
    for y in 0..7 {
        if !is_empty(matrix.get(x_start, y_start + y)) {
            return Err(Error::Writer("separator cell already set".into()));
        }
        matrix.set(x_start, y_start + y, 0);
    }
    Ok(())
}

fn embed_position_adjustment_pattern(x_start: usize, y_start: usize, matrix: &mut ByteMatrix) {
    for (y, pattern_y) in POSITION_ADJUSTMENT_PATTERN.iter().enumerate() {
        for (x, &cell) in pattern_y.iter().enumerate() {
            matrix.set(x_start + x, y_start + y, cell);
        }
    }
}

fn embed_position_detection_pattern(x_start: usize, y_start: usize, matrix: &mut ByteMatrix) {
    for (y, pattern_y) in POSITION_DETECTION_PATTERN.iter().enumerate() {
        for (x, &cell) in pattern_y.iter().enumerate() {
            matrix.set(x_start + x, y_start + y, cell);
        }
    }
}

/// Los patrones de posición y sus separadores horizontales y verticales.
fn embed_position_detection_patterns_and_separators(matrix: &mut ByteMatrix) -> Result<(), Error> {
    // Los tres cuadrados grandes de las esquinas.
    let pdp_width = POSITION_DETECTION_PATTERN[0].len();
    // Arriba a la izquierda.
    embed_position_detection_pattern(0, 0, matrix);
    // Arriba a la derecha.
    embed_position_detection_pattern(matrix.width() - pdp_width, 0, matrix);
    // Abajo a la izquierda (Java usa el ancho también aquí).
    embed_position_detection_pattern(0, matrix.width() - pdp_width, matrix);

    // Separadores horizontales.
    let hsp_width = 8;
    // Arriba a la izquierda.
    embed_horizontal_separation_pattern(0, hsp_width - 1, matrix)?;
    // Arriba a la derecha.
    embed_horizontal_separation_pattern(matrix.width() - hsp_width, hsp_width - 1, matrix)?;
    // Abajo a la izquierda.
    embed_horizontal_separation_pattern(0, matrix.width() - hsp_width, matrix)?;

    // Separadores verticales.
    let vsp_size = 7;
    // Arriba a la izquierda.
    embed_vertical_separation_pattern(vsp_size, 0, matrix)?;
    // Arriba a la derecha.
    embed_vertical_separation_pattern(matrix.height() - vsp_size - 1, 0, matrix)?;
    // Abajo a la izquierda.
    embed_vertical_separation_pattern(vsp_size, matrix.height() - vsp_size, matrix)?;
    Ok(())
}

/// Patrones de alineación, desde la versión 2.
fn maybe_embed_position_adjustment_patterns(version: &Version, matrix: &mut ByteMatrix) {
    if version.version_number() < 2 {
        // Aparecen desde la versión 2.
        return;
    }
    let index = version.version_number() as usize - 1;
    let coordinates = &POSITION_ADJUSTMENT_PATTERN_COORDINATE_TABLE[index];
    for &y in coordinates {
        if y >= 0 {
            for &x in coordinates {
                if x >= 0 && is_empty(matrix.get(x as usize, y as usize)) {
                    // Si la celda está libre, el patrón va aquí. El -2 es
                    // porque las coordenadas son del centro del patrón, no de
                    // su esquina superior izquierda.
                    embed_position_adjustment_pattern(x as usize - 2, y as usize - 2, matrix);
                }
            }
        }
    }
}

/// Port de `MatrixUtilTestCase` y de `QRCodeTestCase.testIsValidMaskPattern`.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn to_string() {
        let mut array = ByteMatrix::new(3, 3);
        array.set(0, 0, 0);
        array.set(1, 0, 1);
        array.set(2, 0, 0);
        array.set(0, 1, 1);
        array.set(1, 1, 0);
        array.set(2, 1, 1);
        array.set(0, 2, -1);
        array.set(1, 2, -1);
        array.set(2, 2, -1);
        let expected = " 0 1 0\n 1 0 1\n      \n";
        assert_eq!(expected, array.to_string());
    }

    #[test]
    fn clear() {
        let mut matrix = ByteMatrix::new(2, 2);
        clear_matrix(&mut matrix);
        assert_eq!(-1, matrix.get(0, 0));
        assert_eq!(-1, matrix.get(1, 0));
        assert_eq!(-1, matrix.get(0, 1));
        assert_eq!(-1, matrix.get(1, 1));
    }

    #[test]
    fn embed_basic_patterns1() {
        // Versión 1.
        let mut matrix = ByteMatrix::new(21, 21);
        clear_matrix(&mut matrix);
        embed_basic_patterns(Version::get_version_for_number(1), &mut matrix).unwrap();
        let expected = concat!(
            " 1 1 1 1 1 1 1 0           0 1 1 1 1 1 1 1\n",
            " 1 0 0 0 0 0 1 0           0 1 0 0 0 0 0 1\n",
            " 1 0 1 1 1 0 1 0           0 1 0 1 1 1 0 1\n",
            " 1 0 1 1 1 0 1 0           0 1 0 1 1 1 0 1\n",
            " 1 0 1 1 1 0 1 0           0 1 0 1 1 1 0 1\n",
            " 1 0 0 0 0 0 1 0           0 1 0 0 0 0 0 1\n",
            " 1 1 1 1 1 1 1 0 1 0 1 0 1 0 1 1 1 1 1 1 1\n",
            " 0 0 0 0 0 0 0 0           0 0 0 0 0 0 0 0\n",
            "             1                            \n",
            "             0                            \n",
            "             1                            \n",
            "             0                            \n",
            "             1                            \n",
            " 0 0 0 0 0 0 0 0 1                        \n",
            " 1 1 1 1 1 1 1 0                          \n",
            " 1 0 0 0 0 0 1 0                          \n",
            " 1 0 1 1 1 0 1 0                          \n",
            " 1 0 1 1 1 0 1 0                          \n",
            " 1 0 1 1 1 0 1 0                          \n",
            " 1 0 0 0 0 0 1 0                          \n",
            " 1 1 1 1 1 1 1 0                          \n",
        );
        assert_eq!(expected, matrix.to_string());
    }

    #[test]
    fn embed_basic_patterns2() {
        // Versión 2: el patrón de alineación aparece abajo a la derecha.
        let mut matrix = ByteMatrix::new(25, 25);
        clear_matrix(&mut matrix);
        embed_basic_patterns(Version::get_version_for_number(2), &mut matrix).unwrap();
        let expected = concat!(
            " 1 1 1 1 1 1 1 0                   0 1 1 1 1 1 1 1\n",
            " 1 0 0 0 0 0 1 0                   0 1 0 0 0 0 0 1\n",
            " 1 0 1 1 1 0 1 0                   0 1 0 1 1 1 0 1\n",
            " 1 0 1 1 1 0 1 0                   0 1 0 1 1 1 0 1\n",
            " 1 0 1 1 1 0 1 0                   0 1 0 1 1 1 0 1\n",
            " 1 0 0 0 0 0 1 0                   0 1 0 0 0 0 0 1\n",
            " 1 1 1 1 1 1 1 0 1 0 1 0 1 0 1 0 1 0 1 1 1 1 1 1 1\n",
            " 0 0 0 0 0 0 0 0                   0 0 0 0 0 0 0 0\n",
            "             1                                    \n",
            "             0                                    \n",
            "             1                                    \n",
            "             0                                    \n",
            "             1                                    \n",
            "             0                                    \n",
            "             1                                    \n",
            "             0                                    \n",
            "             1                   1 1 1 1 1        \n",
            " 0 0 0 0 0 0 0 0 1               1 0 0 0 1        \n",
            " 1 1 1 1 1 1 1 0                 1 0 1 0 1        \n",
            " 1 0 0 0 0 0 1 0                 1 0 0 0 1        \n",
            " 1 0 1 1 1 0 1 0                 1 1 1 1 1        \n",
            " 1 0 1 1 1 0 1 0                                  \n",
            " 1 0 1 1 1 0 1 0                                  \n",
            " 1 0 0 0 0 0 1 0                                  \n",
            " 1 1 1 1 1 1 1 0                                  \n",
        );
        assert_eq!(expected, matrix.to_string());
    }

    #[test]
    fn embed_type_info_m5() {
        // Bits de formato = 100000011001110.
        let mut matrix = ByteMatrix::new(21, 21);
        clear_matrix(&mut matrix);
        embed_type_info(EcLevel::M, 5, &mut matrix).unwrap();
        let expected = concat!(
            "                 0                        \n",
            "                 1                        \n",
            "                 1                        \n",
            "                 1                        \n",
            "                 0                        \n",
            "                 0                        \n",
            "                                          \n",
            "                 1                        \n",
            " 1 0 0 0 0 0   0 1         1 1 0 0 1 1 1 0\n",
            "                                          \n",
            "                                          \n",
            "                                          \n",
            "                                          \n",
            "                                          \n",
            "                 0                        \n",
            "                 0                        \n",
            "                 0                        \n",
            "                 0                        \n",
            "                 0                        \n",
            "                 0                        \n",
            "                 1                        \n",
        );
        assert_eq!(expected, matrix.to_string());
    }

    #[test]
    fn embed_version_info() {
        // Bits de versión = 000111 110010 010100. La versión 7 mide 45×45,
        // pero se usa una matriz de 21×21 para poder dibujarla.
        let mut matrix = ByteMatrix::new(21, 21);
        clear_matrix(&mut matrix);
        maybe_embed_version_info(Version::get_version_for_number(7), &mut matrix).unwrap();
        let expected = concat!(
            "                     0 0 1                \n",
            "                     0 1 0                \n",
            "                     0 1 0                \n",
            "                     0 1 1                \n",
            "                     1 1 1                \n",
            "                     0 0 0                \n",
            "                                          \n",
            "                                          \n",
            "                                          \n",
            "                                          \n",
            " 0 0 0 0 1 0                              \n",
            " 0 1 1 1 1 0                              \n",
            " 1 0 0 1 1 0                              \n",
            "                                          \n",
            "                                          \n",
            "                                          \n",
            "                                          \n",
            "                                          \n",
            "                                          \n",
            "                                          \n",
            "                                          \n",
        );
        assert_eq!(expected, matrix.to_string());
    }

    #[test]
    fn embed_data_bits_without_mask() {
        // Lo que no son patrones básicos se llena de ceros.
        let mut matrix = ByteMatrix::new(21, 21);
        clear_matrix(&mut matrix);
        embed_basic_patterns(Version::get_version_for_number(1), &mut matrix).unwrap();
        let bits = BitArray::new();
        embed_data_bits(&bits, -1, &mut matrix).unwrap();
        let expected = concat!(
            " 1 1 1 1 1 1 1 0 0 0 0 0 0 0 1 1 1 1 1 1 1\n",
            " 1 0 0 0 0 0 1 0 0 0 0 0 0 0 1 0 0 0 0 0 1\n",
            " 1 0 1 1 1 0 1 0 0 0 0 0 0 0 1 0 1 1 1 0 1\n",
            " 1 0 1 1 1 0 1 0 0 0 0 0 0 0 1 0 1 1 1 0 1\n",
            " 1 0 1 1 1 0 1 0 0 0 0 0 0 0 1 0 1 1 1 0 1\n",
            " 1 0 0 0 0 0 1 0 0 0 0 0 0 0 1 0 0 0 0 0 1\n",
            " 1 1 1 1 1 1 1 0 1 0 1 0 1 0 1 1 1 1 1 1 1\n",
            " 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0\n",
            " 0 0 0 0 0 0 1 0 0 0 0 0 0 0 0 0 0 0 0 0 0\n",
            " 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0\n",
            " 0 0 0 0 0 0 1 0 0 0 0 0 0 0 0 0 0 0 0 0 0\n",
            " 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0\n",
            " 0 0 0 0 0 0 1 0 0 0 0 0 0 0 0 0 0 0 0 0 0\n",
            " 0 0 0 0 0 0 0 0 1 0 0 0 0 0 0 0 0 0 0 0 0\n",
            " 1 1 1 1 1 1 1 0 0 0 0 0 0 0 0 0 0 0 0 0 0\n",
            " 1 0 0 0 0 0 1 0 0 0 0 0 0 0 0 0 0 0 0 0 0\n",
            " 1 0 1 1 1 0 1 0 0 0 0 0 0 0 0 0 0 0 0 0 0\n",
            " 1 0 1 1 1 0 1 0 0 0 0 0 0 0 0 0 0 0 0 0 0\n",
            " 1 0 1 1 1 0 1 0 0 0 0 0 0 0 0 0 0 0 0 0 0\n",
            " 1 0 0 0 0 0 1 0 0 0 0 0 0 0 0 0 0 0 0 0 0\n",
            " 1 1 1 1 1 1 1 0 0 0 0 0 0 0 0 0 0 0 0 0 0\n",
        );
        assert_eq!(expected, matrix.to_string());
    }

    #[test]
    fn build_matrix_v1_h_mask3() {
        // De http://www.swetake.com/qr/qr7.html
        let bytes: [u32; 26] = [
            32, 65, 205, 69, 41, 220, 46, 128, 236, 42, 159, 74, 221, 244, 169, 239, 150, 138, 70,
            237, 85, 224, 96, 74, 219, 61,
        ];
        let mut bits = BitArray::new();
        for c in bytes {
            bits.append_bits(c, 8);
        }
        let mut matrix = ByteMatrix::new(21, 21);
        build_matrix(
            &bits,
            EcLevel::H,
            Version::get_version_for_number(1), // Versión 1
            3,                                  // Máscara 3
            &mut matrix,
        )
        .unwrap();
        let expected = concat!(
            " 1 1 1 1 1 1 1 0 0 1 1 0 0 0 1 1 1 1 1 1 1\n",
            " 1 0 0 0 0 0 1 0 0 0 0 0 0 0 1 0 0 0 0 0 1\n",
            " 1 0 1 1 1 0 1 0 0 0 0 1 0 0 1 0 1 1 1 0 1\n",
            " 1 0 1 1 1 0 1 0 0 1 1 0 0 0 1 0 1 1 1 0 1\n",
            " 1 0 1 1 1 0 1 0 1 1 0 0 1 0 1 0 1 1 1 0 1\n",
            " 1 0 0 0 0 0 1 0 0 0 1 1 1 0 1 0 0 0 0 0 1\n",
            " 1 1 1 1 1 1 1 0 1 0 1 0 1 0 1 1 1 1 1 1 1\n",
            " 0 0 0 0 0 0 0 0 1 1 0 1 1 0 0 0 0 0 0 0 0\n",
            " 0 0 1 1 0 0 1 1 1 0 0 1 1 1 1 0 1 0 0 0 0\n",
            " 1 0 1 0 1 0 0 0 0 0 1 1 1 0 0 1 0 1 1 1 0\n",
            " 1 1 1 1 0 1 1 0 1 0 1 1 1 0 0 1 1 1 0 1 0\n",
            " 1 0 1 0 1 1 0 1 1 1 0 0 1 1 1 0 0 1 0 1 0\n",
            " 0 0 1 0 0 1 1 1 0 0 0 0 0 0 1 0 1 1 1 1 1\n",
            " 0 0 0 0 0 0 0 0 1 1 0 1 0 0 0 0 0 1 0 1 1\n",
            " 1 1 1 1 1 1 1 0 1 1 1 1 0 0 0 0 1 0 1 1 0\n",
            " 1 0 0 0 0 0 1 0 0 0 0 1 0 1 1 1 0 0 0 0 0\n",
            " 1 0 1 1 1 0 1 0 0 1 0 0 1 1 0 0 1 0 0 1 1\n",
            " 1 0 1 1 1 0 1 0 1 1 0 1 0 0 0 0 0 1 1 1 0\n",
            " 1 0 1 1 1 0 1 0 1 1 1 1 0 0 0 0 1 1 1 0 0\n",
            " 1 0 0 0 0 0 1 0 0 0 0 0 0 0 0 0 1 0 1 0 0\n",
            " 1 1 1 1 1 1 1 0 0 0 1 1 1 1 1 0 1 0 0 1 0\n",
        );
        assert_eq!(expected, matrix.to_string());
    }

    #[test]
    fn find_msb_set_cases() {
        assert_eq!(0, find_msb_set(0));
        assert_eq!(1, find_msb_set(1));
        assert_eq!(8, find_msb_set(0x80));
        assert_eq!(32, find_msb_set(0x80000000));
    }

    #[test]
    fn calculate_bch_code_cases() {
        // Información de formato, apéndice C de JISX0510:2004 (p. 65).
        assert_eq!(0xdc, calculate_bch_code(5, 0x537));
        // De http://www.swetake.com/qr/qr6.html
        assert_eq!(0x1c2, calculate_bch_code(0x13, 0x537));
        // De http://www.swetake.com/qr/qr11.html
        assert_eq!(0x214, calculate_bch_code(0x1b, 0x537));

        // Información de versión, apéndice D de JISX0510:2004 (p. 68).
        assert_eq!(0xc94, calculate_bch_code(7, 0x1f25));
        assert_eq!(0x5bc, calculate_bch_code(8, 0x1f25));
        assert_eq!(0xa99, calculate_bch_code(9, 0x1f25));
        assert_eq!(0x4d3, calculate_bch_code(10, 0x1f25));
        assert_eq!(0x9a6, calculate_bch_code(20, 0x1f25));
        assert_eq!(0xd75, calculate_bch_code(30, 0x1f25));
        assert_eq!(0xc69, calculate_bch_code(40, 0x1f25));
    }

    #[test]
    fn make_version_info_bits_v7() {
        // Apéndice D de JISX0510:2004 (p. 68).
        let mut bits = BitArray::new();
        make_version_info_bits(Version::get_version_for_number(7), &mut bits).unwrap();
        assert_eq!(" ...XXXXX ..X..X.X ..", bits.to_string());
    }

    #[test]
    fn make_type_info_bits_m5() {
        // Apéndice C de JISX0510:2004 (p. 65).
        let mut bits = BitArray::new();
        make_type_info_bits(EcLevel::M, 5, &mut bits).unwrap();
        assert_eq!(" X......X X..XXX.", bits.to_string());
    }

    #[test]
    fn valid_mask_pattern() {
        assert!(!is_valid_mask_pattern(-1));
        assert!(is_valid_mask_pattern(0));
        assert!(is_valid_mask_pattern(7));
        assert!(!is_valid_mask_pattern(8));
    }
}
