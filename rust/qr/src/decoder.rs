// SPDX-License-Identifier: Apache-2.0
// Port de ZXing 3.5.4 (Copyright 2007 ZXing authors, Apache-2.0):
// com/google/zxing/qrcode/decoder/Decoder.java.
//! De la matriz de módulos al texto (`Decoder`): formato, versión, palabras,
//! corrección de errores y flujo de bits; si falla, otra vez con la matriz
//! reflejada.

use crate::DecodeError;
use crate::bit_matrix::BitMatrix;
use crate::bit_matrix_parser::BitMatrixParser;
use crate::data_block;
use crate::decoded_bit_stream_parser;
use crate::reed_solomon::{GenericGF, ReedSolomonDecoder};

/// `Decoder.decode(bits, hints)`: el texto del símbolo. Sin la pista
/// `CHARACTER_SET` (el lector no la pone), que es la única que mira.
///
/// Si la lectura normal falla, prueba la reflejada (versión y formato
/// leídos traspuestos y matriz reflejada); si esa también falla, devuelve el
/// error de la normal (el `FormatException` si lo hubo, y si no el
/// `ChecksumException`).
pub(crate) fn decode(bits: BitMatrix) -> Result<String, DecodeError> {
    // Lector de versión y nivel de corrección.
    let mut parser = BitMatrixParser::new(bits)?;
    let first_error = match decode_parser(&mut parser) {
        Ok(text) => return Ok(text),
        Err(e) => e,
    };

    let mirrored = (|| {
        // Se deshace el desenmascarado.
        parser.remask();

        // Versión y formato reflejados.
        parser.set_mirror(true);

        // Se leen ya la versión…
        parser.read_version()?;

        // … y la información de formato.
        parser.read_format_information()?;

        // Se prepara la lectura reflejada. (Java, desde la 3.3, la marca con
        // QRCodeDecoderMetaData para corregir los puntos; no cambia el texto.)
        parser.mirror();

        decode_parser(&mut parser)
    })();

    // Si la reflejada falla, el error de la lectura normal.
    mirrored.map_err(|_| first_error)
}

/// `decode(BitMatrixParser, hints)`.
fn decode_parser(parser: &mut BitMatrixParser) -> Result<String, DecodeError> {
    let version = parser.read_version()?;
    let ec_level = parser.read_format_information()?.error_correction_level();

    // Las palabras.
    let codewords = parser.read_codewords()?;
    // Separadas en bloques.
    let mut data_blocks = data_block::get_data_blocks(&codewords, version, ec_level);

    // Total de bytes de datos.
    let total_bytes: usize = data_blocks.iter().map(|b| b.num_data_codewords).sum();
    let mut result_bytes = Vec::with_capacity(total_bytes);

    // Se corrige cada bloque y se juntan sus datos.
    let rs_decoder = ReedSolomonDecoder::new(GenericGF::qr_code_field_256());
    for data_block in &mut data_blocks {
        let num_data_codewords = data_block.num_data_codewords;
        correct_errors(&rs_decoder, &mut data_block.codewords, num_data_codewords)?;
        result_bytes.extend_from_slice(&data_block.codewords[..num_data_codewords]);
    }

    // El flujo de bits.
    decoded_bit_stream_parser::decode(&result_bytes, version)
}

/// `correctErrors`: corrige un bloque con Reed-Solomon (solo hacen falta los
/// datos corregidos). Devuelve los errores corregidos.
fn correct_errors(
    rs_decoder: &ReedSolomonDecoder<'_>,
    codeword_bytes: &mut [u8],
    num_data_codewords: usize,
) -> Result<usize, DecodeError> {
    let num_codewords = codeword_bytes.len();
    let mut codewords_ints: Vec<i32> = codeword_bytes.iter().map(|&b| i32::from(b)).collect();
    let errors_corrected = rs_decoder
        .decode_with_ec_count(&mut codewords_ints, num_codewords - num_data_codewords)
        .map_err(|_| DecodeError::Checksum)?;
    // Solo importan los datos; los errores de la corrección dan igual.
    for i in 0..num_data_codewords {
        codeword_bytes[i] = codewords_ints[i] as u8;
    }
    Ok(errors_corrected)
}
