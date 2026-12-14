// SPDX-License-Identifier: Apache-2.0
// Port de ZXing 3.5.4 (Copyright 2007 ZXing authors, Apache-2.0):
// com/google/zxing/qrcode/decoder/FormatInformation.java.
//! Información de formato: nivel de corrección y máscara
//! (`FormatInformation`, ISO 18004:2006, 6.9 y anexo C).

use crate::ec_level::EcLevel;

/// La máscara con la que se escribe la información de formato.
const FORMAT_INFO_MASK_QR: i32 = 0x5412;

/// `FORMAT_INFO_DECODE_LOOKUP`: los 32 valores de 15 bits ya enmascarados y
/// los 5 bits de datos de cada uno (ISO 18004:2006, anexo C, tabla C.1).
const FORMAT_INFO_DECODE_LOOKUP: [[i32; 2]; 32] = [
    [0x5412, 0x00],
    [0x5125, 0x01],
    [0x5E7C, 0x02],
    [0x5B4B, 0x03],
    [0x45F9, 0x04],
    [0x40CE, 0x05],
    [0x4F97, 0x06],
    [0x4AA0, 0x07],
    [0x77C4, 0x08],
    [0x72F3, 0x09],
    [0x7DAA, 0x0A],
    [0x789D, 0x0B],
    [0x662F, 0x0C],
    [0x6318, 0x0D],
    [0x6C41, 0x0E],
    [0x6976, 0x0F],
    [0x1689, 0x10],
    [0x13BE, 0x11],
    [0x1CE7, 0x12],
    [0x19D0, 0x13],
    [0x0762, 0x14],
    [0x0255, 0x15],
    [0x0D0C, 0x16],
    [0x083B, 0x17],
    [0x355F, 0x18],
    [0x3068, 0x19],
    [0x3F31, 0x1A],
    [0x3A06, 0x1B],
    [0x24B4, 0x1C],
    [0x2183, 0x1D],
    [0x2EDA, 0x1E],
    [0x2BED, 0x1F],
];

/// Nivel de corrección y máscara leídos de un símbolo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FormatInformation {
    error_correction_level: EcLevel,
    data_mask: u8,
}

/// `numBitsDiffering(a, b)`: cuántos bits difieren.
pub(crate) fn num_bits_differing(a: i32, b: i32) -> i32 {
    (a ^ b).count_ones() as i32
}

impl FormatInformation {
    fn new(format_info: i32) -> FormatInformation {
        FormatInformation {
            // Bits 3 y 4.
            error_correction_level: EcLevel::for_bits((format_info >> 3) & 0x03).expect("dos bits"),
            // Los 3 bits bajos.
            data_mask: (format_info & 0x07) as u8,
        }
    }

    /// `decodeFormatInformation(maskedFormatInfo1, maskedFormatInfo2)`: las
    /// dos copias leídas del símbolo. Si ninguna se parece a un valor
    /// válido, se prueba sin la máscara (hay códigos que no la aplican).
    pub(crate) fn decode_format_information(
        masked_format_info1: i32,
        masked_format_info2: i32,
    ) -> Option<FormatInformation> {
        FormatInformation::do_decode_format_information(masked_format_info1, masked_format_info2)
            .or_else(|| {
                FormatInformation::do_decode_format_information(
                    masked_format_info1 ^ FORMAT_INFO_MASK_QR,
                    masked_format_info2 ^ FORMAT_INFO_MASK_QR,
                )
            })
    }

    /// `doDecodeFormatInformation`: el valor de la tabla con menos bits
    /// distintos de cualquiera de las dos copias, si son 3 o menos.
    fn do_decode_format_information(
        masked_format_info1: i32,
        masked_format_info2: i32,
    ) -> Option<FormatInformation> {
        let mut best_difference = i32::MAX;
        let mut best_format_info = 0;
        for &[target_info, info] in &FORMAT_INFO_DECODE_LOOKUP {
            if target_info == masked_format_info1 || target_info == masked_format_info2 {
                // Coincidencia exacta.
                return Some(FormatInformation::new(info));
            }
            let mut bits_difference = num_bits_differing(masked_format_info1, target_info);
            if bits_difference < best_difference {
                best_format_info = info;
                best_difference = bits_difference;
            }
            if masked_format_info1 != masked_format_info2 {
                // También la otra copia.
                bits_difference = num_bits_differing(masked_format_info2, target_info);
                if bits_difference < best_difference {
                    best_format_info = info;
                    best_difference = bits_difference;
                }
            }
        }
        // La distancia de Hamming entre los 32 códigos es 7: con 3 bits o
        // menos de diferencia hay coincidencia.
        if best_difference <= 3 {
            return Some(FormatInformation::new(best_format_info));
        }
        None
    }

    pub(crate) fn error_correction_level(&self) -> EcLevel {
        self.error_correction_level
    }

    pub(crate) fn data_mask(&self) -> u8 {
        self.data_mask
    }
}

/// Port de `FormatInformationTestCase`.
#[cfg(test)]
mod tests {
    use super::*;

    const MASKED_TEST_FORMAT_INFO: i32 = 0x2BED;
    const UNMASKED_TEST_FORMAT_INFO: i32 = MASKED_TEST_FORMAT_INFO ^ 0x5412;

    #[test]
    fn bits_differing() {
        assert_eq!(0, num_bits_differing(1, 1));
        assert_eq!(1, num_bits_differing(0, 2));
        assert_eq!(2, num_bits_differing(1, 2));
        assert_eq!(32, num_bits_differing(-1, 0));
    }

    #[test]
    fn decode() {
        // Caso normal.
        let expected = FormatInformation::decode_format_information(
            MASKED_TEST_FORMAT_INFO,
            MASKED_TEST_FORMAT_INFO,
        )
        .unwrap();
        assert_eq!(0x07, expected.data_mask());
        assert_eq!(EcLevel::Q, expected.error_correction_level());
        // Un código que olvidó la máscara.
        assert_eq!(
            Some(expected),
            FormatInformation::decode_format_information(
                UNMASKED_TEST_FORMAT_INFO,
                MASKED_TEST_FORMAT_INFO
            )
        );
    }

    #[test]
    fn decode_with_bit_difference() {
        let expected = FormatInformation::decode_format_information(
            MASKED_TEST_FORMAT_INFO,
            MASKED_TEST_FORMAT_INFO,
        );
        // 1, 2, 3 y 4 bits de diferencia.
        for (flip, ok) in [(0x01, true), (0x03, true), (0x07, true), (0x0F, false)] {
            let got = FormatInformation::decode_format_information(
                MASKED_TEST_FORMAT_INFO ^ flip,
                MASKED_TEST_FORMAT_INFO ^ flip,
            );
            if ok {
                assert_eq!(expected, got);
            } else {
                assert_eq!(None, got);
            }
        }
    }

    #[test]
    fn decode_with_misread() {
        let expected = FormatInformation::decode_format_information(
            MASKED_TEST_FORMAT_INFO,
            MASKED_TEST_FORMAT_INFO,
        );
        assert_eq!(
            expected,
            FormatInformation::decode_format_information(
                MASKED_TEST_FORMAT_INFO ^ 0x03,
                MASKED_TEST_FORMAT_INFO ^ 0x0F
            )
        );
    }

    /// La tabla coincide con lo que escribe el codificador
    /// (`MatrixUtil.makeTypeInfoBits`) para cada nivel y máscara.
    #[test]
    fn table_matches_encoder() {
        use crate::bit_array::BitArray;
        use crate::matrix_util;
        for level in EcLevel::ALL {
            for mask in 0..8 {
                let mut bits = BitArray::new();
                matrix_util::make_type_info_bits(level, mask, &mut bits).unwrap();
                let mut value = 0;
                for i in 0..bits.size() {
                    value = (value << 1) | i32::from(bits.get(i));
                }
                let info = FormatInformation::decode_format_information(value, value).unwrap();
                assert_eq!(level, info.error_correction_level());
                assert_eq!(mask as u8, info.data_mask());
            }
        }
    }
}
