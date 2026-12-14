// SPDX-License-Identifier: Apache-2.0
// Port de ZXing 3.5.4 (Copyright 2008 ZXing authors, Apache-2.0):
// com/google/zxing/qrcode/encoder/Encoder.java y BlockPair.java.
//! El codificador (`Encoder`), por el camino de `encode(content, ecLevel)`
//! con `hints == null`.
//!
//! Sin pistas: no hay `QR_COMPACT` (`MinimalEncoder`), ni `GS1_FORMAT` (FNC1),
//! ni `CHARACTER_SET` (ECI; la codificación es siempre ISO-8859-1), ni
//! `QR_VERSION`, ni `QR_MASK_PATTERN`. Por eso tampoco está la rama de
//! `chooseMode` que elige KANJI: exige `CHARACTER_SET=Shift_JIS`.

use crate::Error;
use crate::bit_array::BitArray;
use crate::byte_matrix::ByteMatrix;
use crate::ec_level::EcLevel;
use crate::mask_util;
use crate::matrix_util::{self, NUM_MASK_PATTERNS};
use crate::mode::Mode;
use crate::qr_code::QrCode;
use crate::reed_solomon::{GenericGF, ReedSolomonEncoder};
use crate::version::Version;

/// Tabla 5 de JISX0510:2004 (p. 19): código alfanumérico de cada carácter
/// ASCII hasta 0x5f, o -1.
#[rustfmt::skip]
const ALPHANUMERIC_TABLE: [i32; 96] = [
    -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1,  // 0x00-0x0f
    -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1,  // 0x10-0x1f
    36, -1, -1, -1, 37, 38, -1, -1, -1, -1, 39, 40, -1, 41, 42, 43,  // 0x20-0x2f
    0,   1,  2,  3,  4,  5,  6,  7,  8,  9, 44, -1, -1, -1, -1, -1,  // 0x30-0x3f
    -1, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24,  // 0x40-0x4f
    25, 26, 27, 28, 29, 30, 31, 32, 33, 34, 35, -1, -1, -1, -1, -1,  // 0x50-0x5f
];

/// La suma de las cuatro reglas de penalización (tabla 21 de JISX0510:2004,
/// p. 45).
fn calculate_mask_penalty(matrix: &ByteMatrix) -> i32 {
    mask_util::apply_mask_penalty_rule1(matrix)
        + mask_util::apply_mask_penalty_rule2(matrix)
        + mask_util::apply_mask_penalty_rule3(matrix)
        + mask_util::apply_mask_penalty_rule4(matrix)
}

/// `Encoder.encode(content, ecLevel)` (es decir, con `hints == null`).
pub(crate) fn encode(content: &str, ec_level: EcLevel) -> Result<QrCode, Error> {
    // El modo adecuado para el contenido. No mezcla modos ni segmentos
    // aunque saliera más corto.
    let mode = choose_mode(content);

    // La cabecera: modo y longitud (sin pistas no hay segmento ECI ni FNC1).
    let mut header_bits = BitArray::new();

    // El indicador de modo.
    append_mode_info(mode, &mut header_bits);

    // Los datos del segmento, aparte, para poder medirlos.
    let mut data_bits = BitArray::new();
    append_bytes(content, mode, &mut data_bits)?;

    let version = recommend_version(ec_level, mode, &header_bits, &data_bits)?;

    let mut header_and_data_bits = BitArray::new();
    header_and_data_bits.append_bit_array(&header_bits);
    // La longitud del segmento. Fuera del modo de bytes el contenido es ASCII:
    // `content.length()` (unidades UTF-16) es su número de bytes.
    let num_letters = if mode == Mode::Byte {
        data_bits.size_in_bytes()
    } else {
        content.len()
    };
    append_length_info(num_letters, version, mode, &mut header_and_data_bits)?;
    // Y los datos detrás.
    header_and_data_bits.append_bit_array(&data_bits);

    let ec_blocks = version.ec_blocks_for_level(ec_level);
    let num_data_bytes = version.total_codewords() - ec_blocks.total_ec_codewords();

    // Terminador y relleno.
    terminate_bits(num_data_bytes, &mut header_and_data_bits)?;

    // Intercala los datos con la corrección de errores.
    let final_bits = interleave_with_ec_bytes(
        &header_and_data_bits,
        version.total_codewords(),
        num_data_bytes,
        ec_blocks.num_blocks(),
    )?;

    // Elige la máscara.
    let dimension = version.dimension_for_version();
    let mut matrix = ByteMatrix::new(dimension, dimension);
    let mask_pattern = choose_mask_pattern(&final_bits, ec_level, version, &mut matrix)?;

    // Construye la matriz definitiva.
    matrix_util::build_matrix(&final_bits, ec_level, version, mask_pattern, &mut matrix)?;

    Ok(QrCode::new(
        mode,
        ec_level,
        version.version_number() as u8,
        mask_pattern as u8,
        &matrix,
    ))
}

/// La versión más pequeña en la que caben los datos (`recommendVersion`).
fn recommend_version(
    ec_level: EcLevel,
    mode: Mode,
    header_bits: &BitArray,
    data_bits: &BitArray,
) -> Result<&'static Version, Error> {
    // Lo difícil: para saber la versión hay que saber cuántos bits ocupa la
    // longitud, y para eso hay que saber la versión. Primero se supone la
    // mínima, la 1:
    let provisional_bits_needed = calculate_bits_needed(
        mode,
        header_bits,
        data_bits,
        Version::get_version_for_number(1),
    );
    let provisional_version = choose_version(provisional_bits_needed, ec_level)?;

    // Y con esa se calcula la buena. («Aún no estoy seguro de que funcione en
    // el 100 % de los casos», dice el original.)
    let bits_needed = calculate_bits_needed(mode, header_bits, data_bits, provisional_version);
    choose_version(bits_needed, ec_level)
}

fn calculate_bits_needed(
    mode: Mode,
    header_bits: &BitArray,
    data_bits: &BitArray,
    version: &Version,
) -> usize {
    header_bits.size() + mode.character_count_bits(version) as usize + data_bits.size()
}

/// Código de `code` en la tabla alfanumérica, o -1 si no está.
pub(crate) fn get_alphanumeric_code(code: u32) -> i32 {
    if (code as usize) < ALPHANUMERIC_TABLE.len() {
        return ALPHANUMERIC_TABLE[code as usize];
    }
    -1
}

/// `chooseMode(content, encoding)` con `encoding` ISO-8859-1: numérico si
/// solo hay dígitos, alfanumérico si además hay caracteres de la tabla y de
/// bytes en otro caso (también con el texto vacío).
///
/// Java recorre unidades UTF-16; aquí, caracteres. Da igual: cualquier
/// carácter fuera de ASCII (y cualquier sustituto UTF-16) lleva a BYTE.
pub(crate) fn choose_mode(content: &str) -> Mode {
    // La rama de KANJI (`encoding` Shift_JIS y solo kanji de doble byte) no
    // se alcanza sin la pista CHARACTER_SET.
    let mut has_numeric = false;
    let mut has_alphanumeric = false;
    for c in content.chars() {
        if c.is_ascii_digit() {
            has_numeric = true;
        } else if get_alphanumeric_code(c as u32) != -1 {
            has_alphanumeric = true;
        } else {
            return Mode::Byte;
        }
    }
    if has_alphanumeric {
        return Mode::Alphanumeric;
    }
    if has_numeric {
        return Mode::Numeric;
    }
    Mode::Byte
}

/// Prueba las ocho máscaras y se queda con la de menor penalización (la
/// primera si empatan).
fn choose_mask_pattern(
    bits: &BitArray,
    ec_level: EcLevel,
    version: &Version,
    matrix: &mut ByteMatrix,
) -> Result<i32, Error> {
    let mut min_penalty = i32::MAX; // Cuanto menor, mejor.
    let mut best_mask_pattern = -1;
    for mask_pattern in 0..NUM_MASK_PATTERNS {
        matrix_util::build_matrix(bits, ec_level, version, mask_pattern, matrix)?;
        let penalty = calculate_mask_penalty(matrix);
        if penalty < min_penalty {
            min_penalty = penalty;
            best_mask_pattern = mask_pattern;
        }
    }
    Ok(best_mask_pattern)
}

fn choose_version(num_input_bits: usize, ec_level: EcLevel) -> Result<&'static Version, Error> {
    for version_num in 1..=40 {
        let version = Version::get_version_for_number(version_num);
        if will_fit(num_input_bits, version, ec_level) {
            return Ok(version);
        }
    }
    Err(Error::DataTooBig)
}

/// Si `num_input_bits` caben en `version` con `ec_level`.
pub(crate) fn will_fit(num_input_bits: usize, version: &Version, ec_level: EcLevel) -> bool {
    // Los comentarios usan los números de la versión 7-H.
    // num_bytes = 196
    let num_bytes = version.total_codewords();
    // num_ec_bytes = 130
    let ec_blocks = version.ec_blocks_for_level(ec_level);
    let num_ec_bytes = ec_blocks.total_ec_codewords();
    // num_data_bytes = 196 - 130 = 66
    let num_data_bytes = num_bytes - num_ec_bytes;
    let total_input_bytes = num_input_bits.div_ceil(8);
    num_data_bytes >= total_input_bytes
}

/// Terminador y relleno (8.4.8 y 8.4.9 de JISX0510:2004, p. 24).
pub(crate) fn terminate_bits(num_data_bytes: usize, bits: &mut BitArray) -> Result<(), Error> {
    let capacity = num_data_bytes * 8;
    if bits.size() > capacity {
        return Err(Error::Writer(format!(
            "data bits cannot fit in the QR Code{} > {capacity}",
            bits.size()
        )));
    }
    // El terminador (0000), si hay sitio.
    let mut i = 0;
    while i < 4 && bits.size() < capacity {
        bits.append_bit(false);
        i += 1;
    }
    // Ceros hasta completar el último byte (8.4.8 de JISX0510:2004, p. 24).
    let num_bits_in_last_byte = bits.size() & 0x07;
    if num_bits_in_last_byte > 0 {
        for _ in num_bits_in_last_byte..8 {
            bits.append_bit(false);
        }
    }
    // Si sobra sitio, los bytes de relleno de 8.4.9 (p. 24).
    let num_padding_bytes = num_data_bytes.saturating_sub(bits.size_in_bytes());
    for i in 0..num_padding_bytes {
        bits.append_bits(if (i & 0x01) == 0 { 0xEC } else { 0x11 }, 8);
    }
    if bits.size() != capacity {
        return Err(Error::Writer("Bits size does not equal capacity".into()));
    }
    Ok(())
}

/// Palabras de datos y de corrección del bloque `block_id` (tabla 12, 8.5.1
/// de JISX0510:2004, p. 30). Java las deja en dos arrays de un elemento;
/// aquí se devuelven.
pub(crate) fn get_num_data_bytes_and_num_ec_bytes_for_block_id(
    num_total_bytes: usize,
    num_data_bytes: usize,
    num_rs_blocks: usize,
    block_id: usize,
) -> Result<(usize, usize), Error> {
    if block_id >= num_rs_blocks {
        return Err(Error::Writer("Block ID too large".into()));
    }
    // num_rs_blocks_in_group2 = 196 % 5 = 1
    let num_rs_blocks_in_group2 = num_total_bytes % num_rs_blocks;
    // num_rs_blocks_in_group1 = 5 - 1 = 4
    let num_rs_blocks_in_group1 = num_rs_blocks - num_rs_blocks_in_group2;
    // num_total_bytes_in_group1 = 196 / 5 = 39
    let num_total_bytes_in_group1 = num_total_bytes / num_rs_blocks;
    // num_total_bytes_in_group2 = 39 + 1 = 40
    let num_total_bytes_in_group2 = num_total_bytes_in_group1 + 1;
    // num_data_bytes_in_group1 = 66 / 5 = 13
    let num_data_bytes_in_group1 = num_data_bytes / num_rs_blocks;
    // num_data_bytes_in_group2 = 13 + 1 = 14
    let num_data_bytes_in_group2 = num_data_bytes_in_group1 + 1;
    // num_ec_bytes_in_group1 = 39 - 13 = 26
    let num_ec_bytes_in_group1 =
        num_total_bytes_in_group1 as isize - num_data_bytes_in_group1 as isize;
    // num_ec_bytes_in_group2 = 40 - 14 = 26
    let num_ec_bytes_in_group2 =
        num_total_bytes_in_group2 as isize - num_data_bytes_in_group2 as isize;
    // Comprobaciones.
    // 26 = 26
    if num_ec_bytes_in_group1 != num_ec_bytes_in_group2 {
        return Err(Error::Writer("EC bytes mismatch".into()));
    }
    // 5 = 4 + 1.
    if num_rs_blocks != num_rs_blocks_in_group1 + num_rs_blocks_in_group2 {
        return Err(Error::Writer("RS blocks mismatch".into()));
    }
    // 196 = (13 + 26) * 4 + (14 + 26) * 1
    if num_total_bytes as isize
        != ((num_data_bytes_in_group1 as isize + num_ec_bytes_in_group1)
            * num_rs_blocks_in_group1 as isize)
            + ((num_data_bytes_in_group2 as isize + num_ec_bytes_in_group2)
                * num_rs_blocks_in_group2 as isize)
    {
        return Err(Error::Writer("Total bytes mismatch".into()));
    }

    if block_id < num_rs_blocks_in_group1 {
        Ok((num_data_bytes_in_group1, num_ec_bytes_in_group1 as usize))
    } else {
        Ok((num_data_bytes_in_group2, num_ec_bytes_in_group2 as usize))
    }
}

/// Un bloque de datos con su corrección (`BlockPair`).
struct BlockPair {
    data_bytes: Vec<u8>,
    error_correction_bytes: Vec<u8>,
}

/// Intercala `bits` con su corrección de errores (8.6 de JISX0510:2004,
/// p. 37): primero el byte `i` de los datos de cada bloque, después el byte
/// `i` de la corrección de cada bloque.
pub(crate) fn interleave_with_ec_bytes(
    bits: &BitArray,
    num_total_bytes: usize,
    num_data_bytes: usize,
    num_rs_blocks: usize,
) -> Result<BitArray, Error> {
    // `bits` debe tener exactamente `num_data_bytes` bytes.
    if bits.size_in_bytes() != num_data_bytes {
        return Err(Error::Writer(
            "Number of bits and data bytes does not match".into(),
        ));
    }

    // Paso 1: parte los datos en bloques y calcula su corrección.
    let mut data_bytes_offset = 0;
    let mut max_num_data_bytes = 0;
    let mut max_num_ec_bytes = 0;

    let mut blocks: Vec<BlockPair> = Vec::with_capacity(num_rs_blocks);

    for i in 0..num_rs_blocks {
        let (num_data_bytes_in_block, num_ec_bytes_in_block) =
            get_num_data_bytes_and_num_ec_bytes_for_block_id(
                num_total_bytes,
                num_data_bytes,
                num_rs_blocks,
                i,
            )?;

        let size = num_data_bytes_in_block;
        let mut data_bytes = vec![0u8; size];
        bits.to_bytes(8 * data_bytes_offset, &mut data_bytes, 0, size);
        let ec_bytes = generate_ec_bytes(&data_bytes, num_ec_bytes_in_block);
        max_num_data_bytes = max_num_data_bytes.max(size);
        max_num_ec_bytes = max_num_ec_bytes.max(ec_bytes.len());
        blocks.push(BlockPair {
            data_bytes,
            error_correction_bytes: ec_bytes,
        });

        data_bytes_offset += num_data_bytes_in_block;
    }
    if num_data_bytes != data_bytes_offset {
        return Err(Error::Writer("Data bytes does not match offset".into()));
    }

    let mut result = BitArray::new();

    // Primero los datos.
    for i in 0..max_num_data_bytes {
        for block in &blocks {
            if let Some(&byte) = block.data_bytes.get(i) {
                result.append_bits(u32::from(byte), 8);
            }
        }
    }
    // Después la corrección.
    for i in 0..max_num_ec_bytes {
        for block in &blocks {
            if let Some(&byte) = block.error_correction_bytes.get(i) {
                result.append_bits(u32::from(byte), 8);
            }
        }
    }
    if num_total_bytes != result.size_in_bytes() {
        // Deberían coincidir.
        return Err(Error::Writer(format!(
            "Interleaving error: {num_total_bytes} and {} differ.",
            result.size_in_bytes()
        )));
    }

    Ok(result)
}

/// Las `num_ec_bytes_in_block` palabras Reed-Solomon de `data_bytes`.
pub(crate) fn generate_ec_bytes(data_bytes: &[u8], num_ec_bytes_in_block: usize) -> Vec<u8> {
    let num_data_bytes = data_bytes.len();
    let mut to_encode = vec![0i32; num_data_bytes + num_ec_bytes_in_block];
    for (slot, &byte) in to_encode.iter_mut().zip(data_bytes) {
        *slot = i32::from(byte);
    }
    ReedSolomonEncoder::new(GenericGF::qr_code_field_256())
        .encode(&mut to_encode, num_ec_bytes_in_block);

    let mut ec_bytes = vec![0u8; num_ec_bytes_in_block];
    for (i, byte) in ec_bytes.iter_mut().enumerate() {
        *byte = to_encode[num_data_bytes + i] as u8;
    }
    ec_bytes
}

/// El indicador de modo, 4 bits.
pub(crate) fn append_mode_info(mode: Mode, bits: &mut BitArray) {
    bits.append_bits(mode.bits(), 4);
}

/// La longitud del segmento, con los bits que pide `mode` en `version`.
pub(crate) fn append_length_info(
    num_letters: usize,
    version: &Version,
    mode: Mode,
    bits: &mut BitArray,
) -> Result<(), Error> {
    let num_bits = mode.character_count_bits(version);
    if num_letters >= (1 << num_bits) {
        return Err(Error::Writer(format!(
            "{num_letters} is bigger than {}",
            (1 << num_bits) - 1
        )));
    }
    bits.append_bits(num_letters as u32, num_bits);
    Ok(())
}

/// Los datos de `content` en el modo `mode`.
pub(crate) fn append_bytes(content: &str, mode: Mode, bits: &mut BitArray) -> Result<(), Error> {
    match mode {
        Mode::Numeric => {
            append_numeric_bytes(content, bits);
            Ok(())
        }
        Mode::Alphanumeric => append_alphanumeric_bytes(content, bits),
        Mode::Byte => {
            append_8bit_bytes(content, bits);
            Ok(())
        }
        // KANJI (`appendKanjiBytes`) solo se elige con la pista
        // `CHARACTER_SET=Shift_JIS` y no está portado; el resto es el
        // `default` de Java.
        _ => Err(Error::Writer(format!("Invalid mode: {mode}"))),
    }
}

/// Tres dígitos en 10 bits, dos en 7 y uno en 4. `content` solo tiene
/// dígitos ASCII, así que cada byte es un `char` de Java.
pub(crate) fn append_numeric_bytes(content: &str, bits: &mut BitArray) {
    let content = content.as_bytes();
    let length = content.len();
    let mut i = 0;
    while i < length {
        let num1 = u32::from(content[i].wrapping_sub(b'0'));
        if i + 2 < length {
            // Tres dígitos en diez bits.
            let num2 = u32::from(content[i + 1].wrapping_sub(b'0'));
            let num3 = u32::from(content[i + 2].wrapping_sub(b'0'));
            bits.append_bits(num1 * 100 + num2 * 10 + num3, 10);
            i += 3;
        } else if i + 1 < length {
            // Dos dígitos en siete bits.
            let num2 = u32::from(content[i + 1].wrapping_sub(b'0'));
            bits.append_bits(num1 * 10 + num2, 7);
            i += 2;
        } else {
            // Un dígito en cuatro bits.
            bits.append_bits(num1, 4);
            i += 1;
        }
    }
}

/// Dos caracteres en 11 bits y uno suelto en 6. Un carácter fuera de la tabla
/// es un error, como en Java (un byte UTF-8 ≥ 0x80 tampoco está en ella).
pub(crate) fn append_alphanumeric_bytes(content: &str, bits: &mut BitArray) -> Result<(), Error> {
    let content = content.as_bytes();
    let length = content.len();
    let mut i = 0;
    while i < length {
        let code1 = get_alphanumeric_code(u32::from(content[i]));
        if code1 == -1 {
            return Err(Error::Writer(String::new()));
        }
        if i + 1 < length {
            let code2 = get_alphanumeric_code(u32::from(content[i + 1]));
            if code2 == -1 {
                return Err(Error::Writer(String::new()));
            }
            // Dos caracteres en once bits.
            bits.append_bits((code1 * 45 + code2) as u32, 11);
            i += 2;
        } else {
            // Uno en seis bits.
            bits.append_bits(code1 as u32, 6);
            i += 1;
        }
    }
    Ok(())
}

/// Los bytes ISO-8859-1 de `content`, uno tras otro.
pub(crate) fn append_8bit_bytes(content: &str, bits: &mut BitArray) {
    for b in encode_latin1(content) {
        bits.append_bits(u32::from(b), 8);
    }
}

/// `content.getBytes(StandardCharsets.ISO_8859_1)` tal como lo hace la JVM
/// (OpenJDK 21, comprobado): U+0000–U+00FF van tal cual y cualquier otro
/// carácter pasa a `?` (0x3F), uno por carácter aunque en UTF-16 ocupe dos
/// unidades (un emoji da un solo `?`).
///
/// Ojo: Android (ART, `libcore.util.CharsetUtils.toIsoLatin1Bytes`) cambia
/// cada unidad UTF-16 por separado, así que allí un emoji da `??`. Las pruebas
/// comparan con ZXing en la JVM; el texto de la tarjeta de contacto es ASCII
/// (el apodo va codificado con `%`), donde no hay diferencia.
pub(crate) fn encode_latin1(content: &str) -> Vec<u8> {
    content
        .chars()
        .map(|c| u8::try_from(u32::from(c)).unwrap_or(b'?'))
        .collect()
}

/// Port de `EncoderTestCase` (sin lo que depende de pistas, KANJI o
/// `MinimalEncoder`).
#[cfg(test)]
mod tests {
    use super::*;

    /// `QRCode.toString()` de Java.
    fn to_zxing_string(qr_code: &QrCode) -> String {
        let mut result = String::from("<<\n");
        result.push_str(&format!(" mode: {}\n", qr_code.mode()));
        result.push_str(&format!(" ecLevel: {}\n", qr_code.ec_level()));
        result.push_str(&format!(" version: {}\n", qr_code.version()));
        result.push_str(&format!(" maskPattern: {}\n", qr_code.mask()));
        result.push_str(" matrix:\n");
        for y in 0..qr_code.size() {
            for x in 0..qr_code.size() {
                result.push_str(if qr_code.dark(x, y) { " 1" } else { " 0" });
            }
            result.push('\n');
        }
        result.push_str(">>\n");
        result
    }

    #[test]
    fn alphanumeric_code() {
        // Los diez primeros son los dígitos.
        for i in 0..10 {
            assert_eq!(i, get_alphanumeric_code('0' as u32 + i as u32));
        }

        // Los 26 siguientes, las mayúsculas.
        for i in 10..36 {
            assert_eq!(i, get_alphanumeric_code('A' as u32 + i as u32 - 10));
        }

        // Después, los símbolos.
        assert_eq!(36, get_alphanumeric_code(' ' as u32));
        assert_eq!(37, get_alphanumeric_code('$' as u32));
        assert_eq!(38, get_alphanumeric_code('%' as u32));
        assert_eq!(39, get_alphanumeric_code('*' as u32));
        assert_eq!(40, get_alphanumeric_code('+' as u32));
        assert_eq!(41, get_alphanumeric_code('-' as u32));
        assert_eq!(42, get_alphanumeric_code('.' as u32));
        assert_eq!(43, get_alphanumeric_code('/' as u32));
        assert_eq!(44, get_alphanumeric_code(':' as u32));

        // -1 para el resto.
        assert_eq!(-1, get_alphanumeric_code('a' as u32));
        assert_eq!(-1, get_alphanumeric_code('#' as u32));
        assert_eq!(-1, get_alphanumeric_code('\0' as u32));
    }

    #[test]
    fn choose_mode_cases() {
        // Numérico.
        assert_eq!(Mode::Numeric, choose_mode("0"));
        assert_eq!(Mode::Numeric, choose_mode("0123456789"));
        // Alfanumérico.
        assert_eq!(Mode::Alphanumeric, choose_mode("A"));
        assert_eq!(
            Mode::Alphanumeric,
            choose_mode("0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ $%*+-./:")
        );
        // Bytes.
        assert_eq!(Mode::Byte, choose_mode("a"));
        assert_eq!(Mode::Byte, choose_mode("#"));
        assert_eq!(Mode::Byte, choose_mode(""));
        // Los textos Shift_JIS de la prueba original, decodificados con la
        // JVM: también van en modo de bytes.
        assert_eq!(
            Mode::Byte,
            choose_mode("\u{8}\n\u{8}\n\u{8}\n\u{8}\u{ff66}")
        );
        assert_eq!(Mode::Byte, choose_mode("\t\u{f}\t{"));
        assert_eq!(Mode::Byte, choose_mode("\u{e}\u{4}\t\u{5}\ta"));
        // Fuera de ASCII.
        assert_eq!(Mode::Byte, choose_mode("12\u{e9}"));
        assert_eq!(Mode::Byte, choose_mode("A\u{1F600}"));
    }

    const ABCDEF_H: &str = concat!(
        "<<\n",
        " mode: ALPHANUMERIC\n",
        " ecLevel: H\n",
        " version: 1\n",
        " maskPattern: 0\n",
        " matrix:\n",
        " 1 1 1 1 1 1 1 0 1 1 1 1 0 0 1 1 1 1 1 1 1\n",
        " 1 0 0 0 0 0 1 0 0 1 1 1 0 0 1 0 0 0 0 0 1\n",
        " 1 0 1 1 1 0 1 0 0 1 0 1 1 0 1 0 1 1 1 0 1\n",
        " 1 0 1 1 1 0 1 0 1 1 1 0 1 0 1 0 1 1 1 0 1\n",
        " 1 0 1 1 1 0 1 0 0 1 1 1 0 0 1 0 1 1 1 0 1\n",
        " 1 0 0 0 0 0 1 0 0 1 0 0 0 0 1 0 0 0 0 0 1\n",
        " 1 1 1 1 1 1 1 0 1 0 1 0 1 0 1 1 1 1 1 1 1\n",
        " 0 0 0 0 0 0 0 0 0 0 1 0 1 0 0 0 0 0 0 0 0\n",
        " 0 0 1 0 1 1 1 0 1 1 0 0 1 1 0 0 0 1 0 0 1\n",
        " 1 0 1 1 1 0 0 1 0 0 0 1 0 1 0 0 0 0 0 0 0\n",
        " 0 0 1 1 0 0 1 0 1 0 0 0 1 0 1 0 1 0 1 1 0\n",
        " 1 1 0 1 0 1 0 1 1 1 0 1 0 1 0 0 0 0 0 1 0\n",
        " 0 0 1 1 0 1 1 1 1 0 0 0 1 0 1 0 1 1 1 1 0\n",
        " 0 0 0 0 0 0 0 0 1 0 0 1 1 1 0 1 0 1 0 0 0\n",
        " 1 1 1 1 1 1 1 0 0 0 1 0 1 0 1 1 0 0 0 0 1\n",
        " 1 0 0 0 0 0 1 0 1 1 1 1 0 1 0 1 1 1 1 0 1\n",
        " 1 0 1 1 1 0 1 0 1 0 1 1 0 1 0 1 0 0 0 0 1\n",
        " 1 0 1 1 1 0 1 0 0 1 1 0 1 1 1 1 0 1 0 1 0\n",
        " 1 0 1 1 1 0 1 0 1 0 0 0 1 0 1 0 1 1 1 0 1\n",
        " 1 0 0 0 0 0 1 0 0 1 1 0 1 1 0 1 0 0 0 1 1\n",
        " 1 1 1 1 1 1 1 0 0 0 0 0 0 0 0 0 1 0 1 0 1\n",
        ">>\n",
    );

    // testEncode y testDoesNotEncodeGS1When…ExplicitlyFalse (mismo resultado).
    #[test]
    fn encode_abcdef_h() {
        let qr_code = encode("ABCDEF", EcLevel::H).unwrap();
        assert_eq!(ABCDEF_H, to_zxing_string(&qr_code));
    }

    // testEncodeShiftjisNumeric: con la pista Shift_JIS, "0123" va en modo
    // numérico sin ECI (el ECI solo se añade en modo de bytes), así que es lo
    // mismo que sin pistas.
    #[test]
    fn encode_numeric_0123_m() {
        let qr_code = encode("0123", EcLevel::M).unwrap();
        let expected = concat!(
            "<<\n",
            " mode: NUMERIC\n",
            " ecLevel: M\n",
            " version: 1\n",
            " maskPattern: 0\n",
            " matrix:\n",
            " 1 1 1 1 1 1 1 0 0 0 0 0 1 0 1 1 1 1 1 1 1\n",
            " 1 0 0 0 0 0 1 0 1 1 0 1 0 0 1 0 0 0 0 0 1\n",
            " 1 0 1 1 1 0 1 0 0 1 1 0 0 0 1 0 1 1 1 0 1\n",
            " 1 0 1 1 1 0 1 0 0 0 1 0 0 0 1 0 1 1 1 0 1\n",
            " 1 0 1 1 1 0 1 0 1 0 1 1 1 0 1 0 1 1 1 0 1\n",
            " 1 0 0 0 0 0 1 0 0 1 0 1 0 0 1 0 0 0 0 0 1\n",
            " 1 1 1 1 1 1 1 0 1 0 1 0 1 0 1 1 1 1 1 1 1\n",
            " 0 0 0 0 0 0 0 0 0 1 1 0 0 0 0 0 0 0 0 0 0\n",
            " 1 0 1 0 1 0 1 0 0 0 0 0 1 0 0 0 1 0 0 1 0\n",
            " 0 0 0 0 0 0 0 1 1 0 1 1 0 1 0 1 0 1 0 1 0\n",
            " 0 1 0 1 0 1 1 1 1 0 0 1 0 1 1 1 0 1 0 1 0\n",
            " 0 1 1 1 0 0 0 0 0 0 1 1 1 1 0 1 1 1 0 1 0\n",
            " 0 0 0 1 1 1 1 1 1 1 1 1 0 1 1 1 0 0 1 0 1\n",
            " 0 0 0 0 0 0 0 0 1 1 0 0 0 0 1 0 0 0 1 1 0\n",
            " 1 1 1 1 1 1 1 0 0 1 0 0 1 0 0 0 1 0 0 0 1\n",
            " 1 0 0 0 0 0 1 0 0 1 0 0 0 0 1 0 0 0 1 0 0\n",
            " 1 0 1 1 1 0 1 0 1 1 0 0 1 0 1 0 1 0 1 0 1\n",
            " 1 0 1 1 1 0 1 0 0 1 1 1 0 1 0 1 0 1 0 1 0\n",
            " 1 0 1 1 1 0 1 0 1 0 1 1 0 1 1 1 0 1 1 0 1\n",
            " 1 0 0 0 0 0 1 0 0 0 1 1 1 1 0 1 1 1 0 0 0\n",
            " 1 1 1 1 1 1 1 0 1 0 1 1 0 1 1 1 0 1 1 0 1\n",
            ">>\n",
        );
        assert_eq!(expected, to_zxing_string(&qr_code));
    }

    #[test]
    fn append_mode_info_numeric() {
        let mut bits = BitArray::new();
        append_mode_info(Mode::Numeric, &mut bits);
        assert_eq!(" ...X", bits.to_string());
    }

    // testAppendLengthInfo, sin el caso de KANJI.
    #[test]
    fn append_length_info_cases() {
        let v = Version::get_version_for_number;
        let mut bits = BitArray::new();
        append_length_info(1, v(1), Mode::Numeric, &mut bits).unwrap(); // 1 letra (1/1).
        assert_eq!(" ........ .X", bits.to_string()); // 10 bits.
        let mut bits = BitArray::new();
        append_length_info(2, v(10), Mode::Alphanumeric, &mut bits).unwrap(); // 2 letras (2/1).
        assert_eq!(" ........ .X.", bits.to_string()); // 11 bits.
        let mut bits = BitArray::new();
        append_length_info(255, v(27), Mode::Byte, &mut bits).unwrap(); // 255 letras (255/1).
        assert_eq!(" ........ XXXXXXXX", bits.to_string()); // 16 bits.
        // Y el error cuando no cabe.
        let mut bits = BitArray::new();
        assert_eq!(
            Err(Error::Writer("256 is bigger than 255".into())),
            append_length_info(256, v(1), Mode::Byte, &mut bits)
        );
    }

    // testAppendBytes, sin el caso de KANJI.
    #[test]
    fn append_bytes_cases() {
        // Modo numérico: 1 = 01 = 0001 en 4 bits.
        let mut bits = BitArray::new();
        append_bytes("1", Mode::Numeric, &mut bits).unwrap();
        assert_eq!(" ...X", bits.to_string());
        // Alfanumérico: A = 10 = 0xa = 001010 en 6 bits.
        let mut bits = BitArray::new();
        append_bytes("A", Mode::Alphanumeric, &mut bits).unwrap();
        assert_eq!(" ..X.X.", bits.to_string());
        // Las minúsculas no caben en el modo alfanumérico.
        assert!(append_bytes("a", Mode::Alphanumeric, &mut bits).is_err());
        // Bytes: 0x61, 0x62, 0x63.
        let mut bits = BitArray::new();
        append_bytes("abc", Mode::Byte, &mut bits).unwrap();
        assert_eq!(" .XX....X .XX...X. .XX...XX", bits.to_string());
        // En modo de bytes cabe cualquier cosa.
        append_bytes("\0", Mode::Byte, &mut bits).unwrap();
    }

    #[test]
    fn terminate_bits_cases() {
        let mut v = BitArray::new();
        terminate_bits(0, &mut v).unwrap();
        assert_eq!("", v.to_string());
        let mut v = BitArray::new();
        terminate_bits(1, &mut v).unwrap();
        assert_eq!(" ........", v.to_string());
        let mut v = BitArray::new();
        v.append_bits(0, 3); // 000
        terminate_bits(1, &mut v).unwrap();
        assert_eq!(" ........", v.to_string());
        let mut v = BitArray::new();
        v.append_bits(0, 5); // 00000
        terminate_bits(1, &mut v).unwrap();
        assert_eq!(" ........", v.to_string());
        let mut v = BitArray::new();
        v.append_bits(0, 8); // 00000000
        terminate_bits(1, &mut v).unwrap();
        assert_eq!(" ........", v.to_string());
        let mut v = BitArray::new();
        terminate_bits(2, &mut v).unwrap();
        assert_eq!(" ........ XXX.XX..", v.to_string());
        let mut v = BitArray::new();
        v.append_bits(0, 1); // 0
        terminate_bits(3, &mut v).unwrap();
        assert_eq!(" ........ XXX.XX.. ...X...X", v.to_string());
        // Y el error cuando no cabe.
        let mut v = BitArray::new();
        v.append_bits(0, 9);
        assert!(terminate_bits(1, &mut v).is_err());
    }

    #[test]
    fn num_data_bytes_and_num_ec_bytes_for_block_id() {
        let f = get_num_data_bytes_and_num_ec_bytes_for_block_id;
        // Versión 1-H.
        assert_eq!(Ok((9, 17)), f(26, 9, 1, 0));
        // Versión 3-H: 2 bloques.
        assert_eq!(Ok((13, 22)), f(70, 26, 2, 0));
        assert_eq!(Ok((13, 22)), f(70, 26, 2, 1));
        // Versión 7-H: (4 + 1) bloques.
        assert_eq!(Ok((13, 26)), f(196, 66, 5, 0));
        assert_eq!(Ok((14, 26)), f(196, 66, 5, 4));
        // Versión 40-H: (20 + 61) bloques.
        assert_eq!(Ok((15, 30)), f(3706, 1276, 81, 0));
        assert_eq!(Ok((16, 30)), f(3706, 1276, 81, 20));
        assert_eq!(Ok((16, 30)), f(3706, 1276, 81, 80));
        // Bloque fuera de rango.
        assert!(f(26, 9, 1, 1).is_err());
    }

    fn bits_of(bytes: &[u8]) -> BitArray {
        let mut bits = BitArray::new();
        for &byte in bytes {
            bits.append_bits(u32::from(byte), 8);
        }
        bits
    }

    fn bytes_of(bits: &BitArray, len: usize) -> Vec<u8> {
        assert_eq!(len, bits.size_in_bytes());
        let mut out = vec![0u8; len];
        bits.to_bytes(0, &mut out, 0, len);
        out
    }

    #[test]
    fn interleave_with_ec_bytes_cases() {
        let data_bytes = [32, 65, 205, 69, 41, 220, 46, 128, 236];
        let out = interleave_with_ec_bytes(&bits_of(&data_bytes), 26, 9, 1).unwrap();
        let expected: [u8; 26] = [
            // Datos.
            32, 65, 205, 69, 41, 220, 46, 128, 236, //
            // Corrección.
            42, 159, 74, 221, 244, 169, 239, 150, 138, 70, 237, 85, 224, 96, 74, 219, 61,
        ];
        assert_eq!(expected.to_vec(), bytes_of(&out, expected.len()));
        // De http://www.swetake.com/qr/qr8.html
        let data_bytes = [
            67, 70, 22, 38, 54, 70, 86, 102, 118, 134, 150, 166, 182, 198, 214, 230, 247, 7, 23,
            39, 55, 71, 87, 103, 119, 135, 151, 166, 22, 38, 54, 70, 86, 102, 118, 134, 150, 166,
            182, 198, 214, 230, 247, 7, 23, 39, 55, 71, 87, 103, 119, 135, 151, 160, 236, 17, 236,
            17, 236, 17, 236, 17,
        ];
        let out = interleave_with_ec_bytes(&bits_of(&data_bytes), 134, 62, 4).unwrap();
        let expected: [u8; 134] = [
            // Datos.
            67, 230, 54, 55, 70, 247, 70, 71, 22, 7, 86, 87, 38, 23, 102, 103, 54, 39, 118, 119, 70,
            55, 134, 135, 86, 71, 150, 151, 102, 87, 166, 160, 118, 103, 182, 236, 134, 119, 198,
            17, 150, 135, 214, 236, 166, 151, 230, 17, 182, 166, 247, 236, 198, 22, 7, 17, 214, 38,
            23, 236, 39, 17, //
            // Corrección.
            175, 155, 245, 236, 80, 146, 56, 74, 155, 165, 133, 142, 64, 183, 132, 13, 178, 54, 132,
            108, 45, 113, 53, 50, 214, 98, 193, 152, 233, 147, 50, 71, 65, 190, 82, 51, 209, 199,
            171, 54, 12, 112, 57, 113, 155, 117, 211, 164, 117, 30, 158, 225, 31, 190, 242, 38,
            140, 61, 179, 154, 214, 138, 147, 87, 27, 96, 77, 47, 187, 49, 156, 214,
        ];
        assert_eq!(expected.to_vec(), bytes_of(&out, expected.len()));
    }

    #[test]
    fn append_numeric_bytes_cases() {
        let case = |content: &str| {
            let mut bits = BitArray::new();
            append_numeric_bytes(content, &mut bits);
            bits.to_string()
        };
        // 1 = 01 = 0001 en 4 bits.
        assert_eq!(" ...X", case("1"));
        // 12 = 0xc = 0001100 en 7 bits.
        assert_eq!(" ...XX..", case("12"));
        // 123 = 0x7b = 0001111011 en 10 bits.
        assert_eq!(" ...XXXX. XX", case("123"));
        // 1234 = "123" + "4" = 0001111011 + 0100.
        assert_eq!(" ...XXXX. XX.X..", case("1234"));
        // Vacío.
        assert_eq!("", case(""));
    }

    #[test]
    fn append_alphanumeric_bytes_cases() {
        let case = |content: &str| {
            let mut bits = BitArray::new();
            append_alphanumeric_bytes(content, &mut bits).map(|()| bits.to_string())
        };
        // A = 10 = 0xa = 001010 en 6 bits.
        assert_eq!(Ok(" ..X.X.".to_string()), case("A"));
        // AB = 10 * 45 + 11 = 461 = 0x1cd = 00111001101 en 11 bits.
        assert_eq!(Ok(" ..XXX..X X.X".to_string()), case("AB"));
        // ABC = "AB" + "C" = 00111001101 + 001100.
        assert_eq!(Ok(" ..XXX..X X.X..XX. .".to_string()), case("ABC"));
        // Vacío.
        assert_eq!(Ok(String::new()), case(""));
        // Datos no válidos.
        assert!(case("abc").is_err());
    }

    #[test]
    fn append_8bit_bytes_cases() {
        // 0x61, 0x62, 0x63.
        let mut bits = BitArray::new();
        append_8bit_bytes("abc", &mut bits);
        assert_eq!(" .XX....X .XX...X. .XX...XX", bits.to_string());
        // Vacío.
        let mut bits = BitArray::new();
        append_8bit_bytes("", &mut bits);
        assert_eq!("", bits.to_string());
    }

    // Vectores de http://www.swetake.com/qr/qr3.html y qr9.html.
    #[test]
    fn generate_ec_bytes_cases() {
        let data_bytes = [32, 65, 205, 69, 41, 220, 46, 128, 236];
        let expected = [
            42, 159, 74, 221, 244, 169, 239, 150, 138, 70, 237, 85, 224, 96, 74, 219, 61,
        ];
        assert_eq!(expected.to_vec(), generate_ec_bytes(&data_bytes, 17));
        let data_bytes = [
            67, 70, 22, 38, 54, 70, 86, 102, 118, 134, 150, 166, 182, 198, 214,
        ];
        let expected = [
            175, 80, 155, 64, 178, 45, 214, 233, 65, 209, 12, 155, 117, 31, 140, 214, 27, 187,
        ];
        assert_eq!(expected.to_vec(), generate_ec_bytes(&data_bytes, 18));
        // Con coeficiente alto a cero.
        let data_bytes = [32, 49, 205, 69, 42, 20, 0, 236, 17];
        let expected = [
            0, 3, 130, 179, 194, 0, 55, 211, 110, 79, 98, 72, 170, 96, 211, 137, 213,
        ];
        assert_eq!(expected.to_vec(), generate_ec_bytes(&data_bytes, 17));
    }

    // testBugInBitVectorNumBytes: 3518 ceros en modo numérico necesitan
    // 11727 + 4 + 14 bits; con el antiguo fallo de `sizeInBytes` se elegía
    // una versión en la que no cabían.
    #[test]
    fn bug_in_bit_vector_num_bytes() {
        let content = "0".repeat(3518);
        let qr_code = encode(&content, EcLevel::L).unwrap();
        assert_eq!(Mode::Numeric, qr_code.mode());
    }

    #[test]
    fn latin1_like_the_jvm() {
        assert_eq!(
            b"Jos\xe9 Mart\xed \xf1".to_vec(),
            encode_latin1("José Martí ñ")
        );
        assert_eq!(b"??".to_vec(), encode_latin1("日本"));
        assert_eq!(b"?".to_vec(), encode_latin1("\u{1F600}"));
        assert_eq!(b"a?b".to_vec(), encode_latin1("a\u{1F600}b"));
        assert_eq!(b"\xff?".to_vec(), encode_latin1("\u{ff}\u{100}"));
    }

    #[test]
    fn data_too_big() {
        // Capacidad de la versión 40 en bytes: 2953 (L) y 1273 (H).
        assert!(encode(&"a".repeat(2953), EcLevel::L).is_ok());
        assert_eq!(
            Error::DataTooBig,
            encode(&"a".repeat(2954), EcLevel::L).unwrap_err()
        );
        assert!(encode(&"a".repeat(1273), EcLevel::H).is_ok());
        assert_eq!(
            Error::DataTooBig,
            encode(&"a".repeat(1274), EcLevel::H).unwrap_err()
        );
        // Numérico: 7089 dígitos en 40-L.
        assert!(encode(&"7".repeat(7089), EcLevel::L).is_ok());
        assert_eq!(
            Error::DataTooBig,
            encode(&"7".repeat(7090), EcLevel::L).unwrap_err()
        );
    }

    #[test]
    fn empty_content() {
        let qr_code = encode("", EcLevel::M).unwrap();
        assert_eq!(Mode::Byte, qr_code.mode());
        assert_eq!(1, qr_code.version());
        assert_eq!(21, qr_code.size());
    }
}
