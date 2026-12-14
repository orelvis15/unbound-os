// SPDX-License-Identifier: Apache-2.0
// Port de ZXing 3.5.4 (Copyright 2007 ZXing authors, Apache-2.0):
// com/google/zxing/qrcode/decoder/DataBlock.java.
//! Separación de las palabras leídas en bloques de datos y corrección
//! (`DataBlock`): deshace el entrelazado del codificador.

use crate::ec_level::EcLevel;
use crate::version::Version;

/// Un bloque: sus palabras de datos y de corrección, y cuántas son de datos.
pub(crate) struct DataBlock {
    pub(crate) num_data_codewords: usize,
    pub(crate) codewords: Vec<u8>,
}

/// `getDataBlocks(rawCodewords, version, ecLevel)`. Java lanza
/// `IllegalArgumentException` si el número de palabras no es el de la
/// versión; aquí es un pánico (`BitMatrixParser` ya lo garantiza).
pub(crate) fn get_data_blocks(
    raw_codewords: &[u8],
    version: &Version,
    ec_level: EcLevel,
) -> Vec<DataBlock> {
    assert_eq!(
        raw_codewords.len(),
        version.total_codewords(),
        "palabras de otra versión"
    );

    // Número y tamaño de los bloques de esta versión y nivel.
    let ec_blocks = version.ec_blocks_for_level(ec_level);

    // Bloques del tamaño y número de palabras de datos que tocan.
    let mut result: Vec<DataBlock> = Vec::with_capacity(ec_blocks.num_blocks());
    for ec_block in ec_blocks.ec_blocks() {
        for _ in 0..ec_block.count() {
            let num_data_codewords = ec_block.data_codewords();
            let num_block_codewords = ec_blocks.ec_codewords_per_block() + num_data_codewords;
            result.push(DataBlock {
                num_data_codewords,
                codewords: vec![0; num_block_codewords],
            });
        }
    }
    let num_result_blocks = result.len();

    // Todos los bloques tienen los mismos datos salvo los n últimos (n puede
    // ser 0), que llevan uno más. Dónde empiezan.
    let shorter_blocks_total_codewords = result[0].codewords.len();
    let mut longer_blocks_start_at = result.len() as isize - 1;
    while longer_blocks_start_at >= 0 {
        let num_codewords = result[longer_blocks_start_at as usize].codewords.len();
        if num_codewords == shorter_blocks_total_codewords {
            break;
        }
        longer_blocks_start_at -= 1;
    }
    let longer_blocks_start_at = (longer_blocks_start_at + 1) as usize;

    let shorter_blocks_num_data_codewords =
        shorter_blocks_total_codewords - ec_blocks.ec_codewords_per_block();
    // Primero lo que tienen todos.
    let mut raw_codewords_offset = 0;
    for i in 0..shorter_blocks_num_data_codewords {
        for block in result.iter_mut() {
            block.codewords[i] = raw_codewords[raw_codewords_offset];
            raw_codewords_offset += 1;
        }
    }
    // El dato de más de los bloques largos.
    for block in &mut result[longer_blocks_start_at..num_result_blocks] {
        block.codewords[shorter_blocks_num_data_codewords] = raw_codewords[raw_codewords_offset];
        raw_codewords_offset += 1;
    }
    // Y las palabras de corrección.
    let max = result[0].codewords.len();
    for i in shorter_blocks_num_data_codewords..max {
        for (j, block) in result.iter_mut().enumerate() {
            let i_offset = if j < longer_blocks_start_at { i } else { i + 1 };
            block.codewords[i_offset] = raw_codewords[raw_codewords_offset];
            raw_codewords_offset += 1;
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::encoder;

    /// Deshace exactamente el entrelazado de `Encoder.interleaveWithECBytes`
    /// en todas las versiones y niveles: los bloques salen con sus datos en
    /// orden y su corrección detrás.
    #[test]
    fn inverse_of_encoder_interleave() {
        use crate::bit_array::BitArray;
        for number in 1..=40 {
            let version = Version::get_version_for_number(number);
            for level in EcLevel::ALL {
                let ec_blocks = version.ec_blocks_for_level(level);
                let num_data_bytes = version.total_codewords() - ec_blocks.total_ec_codewords();
                let mut bits = BitArray::new();
                for k in 0..num_data_bytes {
                    bits.append_bits((k * 7 + number as usize) as u32 & 0xff, 8);
                }
                let interleaved = encoder::interleave_with_ec_bytes(
                    &bits,
                    version.total_codewords(),
                    num_data_bytes,
                    ec_blocks.num_blocks(),
                )
                .unwrap();
                let mut raw = vec![0u8; version.total_codewords()];
                interleaved.to_bytes(0, &mut raw, 0, version.total_codewords());
                let blocks = get_data_blocks(&raw, version, level);
                let mut data = Vec::new();
                for block in &blocks {
                    let ec = encoder::generate_ec_bytes(
                        &block.codewords[..block.num_data_codewords],
                        block.codewords.len() - block.num_data_codewords,
                    );
                    assert_eq!(ec, &block.codewords[block.num_data_codewords..]);
                    data.extend_from_slice(&block.codewords[..block.num_data_codewords]);
                }
                let expected: Vec<u8> = (0..num_data_bytes)
                    .map(|k| ((k * 7 + number as usize) & 0xff) as u8)
                    .collect();
                assert_eq!(expected, data, "versión {number} {level}");
            }
        }
    }
}
