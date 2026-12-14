// SPDX-License-Identifier: Apache-2.0
// Port de ZXing 3.5.4 (Copyright 2007 ZXing authors, Apache-2.0):
// com/google/zxing/qrcode/decoder/Version.java.
//! Versiones 1–40 y sus bloques de corrección (`Version`, `ECBlocks`, `ECB`).
//!
//! Solo lo que usa el codificador. Las posiciones de los patrones de
//! alineación (`alignmentPatternCenters`) son del decodificador: el
//! codificador usa su propia tabla en `matrix_util`.

use crate::ec_level::EcLevel;

/// Una serie de bloques iguales dentro de una versión (`Version.ECB`).
#[derive(Debug)]
pub(crate) struct Ecb {
    count: usize,
    data_codewords: usize,
}

impl Ecb {
    pub(crate) fn count(&self) -> usize {
        self.count
    }
}

/// Bloques de corrección de una versión y un nivel (`Version.ECBlocks`).
/// Todos llevan el mismo número de palabras de corrección.
#[derive(Debug)]
pub(crate) struct EcBlocks {
    ec_codewords_per_block: usize,
    ec_blocks: &'static [Ecb],
}

impl EcBlocks {
    /// `getNumBlocks()`.
    pub(crate) fn num_blocks(&self) -> usize {
        let mut total = 0;
        for ec_block in self.ec_blocks {
            total += ec_block.count();
        }
        total
    }

    /// `getTotalECCodewords()`.
    pub(crate) fn total_ec_codewords(&self) -> usize {
        self.ec_codewords_per_block * self.num_blocks()
    }
}

/// Una versión del símbolo (ISO 18004:2006, anexo D).
#[derive(Debug)]
pub(crate) struct Version {
    version_number: u32,
    /// Por `EcLevel::ordinal()`: L, M, Q, H.
    ec_blocks: [EcBlocks; 4],
    total_codewords: usize,
}

impl Version {
    /// El constructor de Java: el total de palabras sale de los bloques del
    /// primer nivel (L).
    const fn new(version_number: u32, ec_blocks: [EcBlocks; 4]) -> Version {
        let mut total = 0;
        let ec_codewords = ec_blocks[0].ec_codewords_per_block;
        let ecb_array = ec_blocks[0].ec_blocks;
        let mut i = 0;
        while i < ecb_array.len() {
            let ec_block = &ecb_array[i];
            total += ec_block.count * (ec_block.data_codewords + ec_codewords);
            i += 1;
        }
        Version {
            version_number,
            ec_blocks,
            total_codewords: total,
        }
    }

    pub(crate) fn version_number(&self) -> u32 {
        self.version_number
    }

    pub(crate) fn total_codewords(&self) -> usize {
        self.total_codewords
    }

    /// `getDimensionForVersion()`: lado en módulos, sin zona de silencio.
    pub(crate) fn dimension_for_version(&self) -> usize {
        17 + 4 * self.version_number as usize
    }

    /// `getECBlocksForLevel`.
    pub(crate) fn ec_blocks_for_level(&self, ec_level: EcLevel) -> &EcBlocks {
        &self.ec_blocks[ec_level.ordinal()]
    }

    /// `getVersionForNumber`. Java lanza `IllegalArgumentException` fuera de
    /// 1–40; aquí es un pánico (solo lo llama el propio codificador).
    pub(crate) fn get_version_for_number(version_number: u32) -> &'static Version {
        assert!(
            (1..=40).contains(&version_number),
            "versión fuera de 1..=40: {version_number}"
        );
        &VERSIONS[version_number as usize - 1]
    }
}

/// `v!(número, [ec, (cuenta, datos)…] ×4)`: una entrada de `buildVersions()`
/// con los bloques de L, M, Q y H en ese orden.
macro_rules! v {
    ($n:expr, $([$ec:expr, $(($count:expr, $data:expr)),+]),+ $(,)?) => {
        Version::new(
            $n,
            [$(EcBlocks {
                ec_codewords_per_block: $ec,
                ec_blocks: &[$(Ecb { count: $count, data_codewords: $data }),+],
            }),+],
        )
    };
}

/// `buildVersions()` (ISO 18004:2006, 6.5.1, tabla 9), generada desde
/// Version.java.
#[rustfmt::skip]
static VERSIONS: [Version; 40] = [
    v!(1, [7, (1, 19)], [10, (1, 16)], [13, (1, 13)], [17, (1, 9)]),
    v!(2, [10, (1, 34)], [16, (1, 28)], [22, (1, 22)], [28, (1, 16)]),
    v!(3, [15, (1, 55)], [26, (1, 44)], [18, (2, 17)], [22, (2, 13)]),
    v!(4, [20, (1, 80)], [18, (2, 32)], [26, (2, 24)], [16, (4, 9)]),
    v!(5, [26, (1, 108)], [24, (2, 43)], [18, (2, 15), (2, 16)], [22, (2, 11), (2, 12)]),
    v!(6, [18, (2, 68)], [16, (4, 27)], [24, (4, 19)], [28, (4, 15)]),
    v!(7, [20, (2, 78)], [18, (4, 31)], [18, (2, 14), (4, 15)], [26, (4, 13), (1, 14)]),
    v!(8, [24, (2, 97)], [22, (2, 38), (2, 39)], [22, (4, 18), (2, 19)], [26, (4, 14), (2, 15)]),
    v!(9, [30, (2, 116)], [22, (3, 36), (2, 37)], [20, (4, 16), (4, 17)], [24, (4, 12), (4, 13)]),
    v!(10, [18, (2, 68), (2, 69)], [26, (4, 43), (1, 44)], [24, (6, 19), (2, 20)], [28, (6, 15), (2, 16)]),
    v!(11, [20, (4, 81)], [30, (1, 50), (4, 51)], [28, (4, 22), (4, 23)], [24, (3, 12), (8, 13)]),
    v!(12, [24, (2, 92), (2, 93)], [22, (6, 36), (2, 37)], [26, (4, 20), (6, 21)], [28, (7, 14), (4, 15)]),
    v!(13, [26, (4, 107)], [22, (8, 37), (1, 38)], [24, (8, 20), (4, 21)], [22, (12, 11), (4, 12)]),
    v!(14, [30, (3, 115), (1, 116)], [24, (4, 40), (5, 41)], [20, (11, 16), (5, 17)], [24, (11, 12), (5, 13)]),
    v!(15, [22, (5, 87), (1, 88)], [24, (5, 41), (5, 42)], [30, (5, 24), (7, 25)], [24, (11, 12), (7, 13)]),
    v!(16, [24, (5, 98), (1, 99)], [28, (7, 45), (3, 46)], [24, (15, 19), (2, 20)], [30, (3, 15), (13, 16)]),
    v!(17, [28, (1, 107), (5, 108)], [28, (10, 46), (1, 47)], [28, (1, 22), (15, 23)], [28, (2, 14), (17, 15)]),
    v!(18, [30, (5, 120), (1, 121)], [26, (9, 43), (4, 44)], [28, (17, 22), (1, 23)], [28, (2, 14), (19, 15)]),
    v!(19, [28, (3, 113), (4, 114)], [26, (3, 44), (11, 45)], [26, (17, 21), (4, 22)], [26, (9, 13), (16, 14)]),
    v!(20, [28, (3, 107), (5, 108)], [26, (3, 41), (13, 42)], [30, (15, 24), (5, 25)], [28, (15, 15), (10, 16)]),
    v!(21, [28, (4, 116), (4, 117)], [26, (17, 42)], [28, (17, 22), (6, 23)], [30, (19, 16), (6, 17)]),
    v!(22, [28, (2, 111), (7, 112)], [28, (17, 46)], [30, (7, 24), (16, 25)], [24, (34, 13)]),
    v!(23, [30, (4, 121), (5, 122)], [28, (4, 47), (14, 48)], [30, (11, 24), (14, 25)], [30, (16, 15), (14, 16)]),
    v!(24, [30, (6, 117), (4, 118)], [28, (6, 45), (14, 46)], [30, (11, 24), (16, 25)], [30, (30, 16), (2, 17)]),
    v!(25, [26, (8, 106), (4, 107)], [28, (8, 47), (13, 48)], [30, (7, 24), (22, 25)], [30, (22, 15), (13, 16)]),
    v!(26, [28, (10, 114), (2, 115)], [28, (19, 46), (4, 47)], [28, (28, 22), (6, 23)], [30, (33, 16), (4, 17)]),
    v!(27, [30, (8, 122), (4, 123)], [28, (22, 45), (3, 46)], [30, (8, 23), (26, 24)], [30, (12, 15), (28, 16)]),
    v!(28, [30, (3, 117), (10, 118)], [28, (3, 45), (23, 46)], [30, (4, 24), (31, 25)], [30, (11, 15), (31, 16)]),
    v!(29, [30, (7, 116), (7, 117)], [28, (21, 45), (7, 46)], [30, (1, 23), (37, 24)], [30, (19, 15), (26, 16)]),
    v!(30, [30, (5, 115), (10, 116)], [28, (19, 47), (10, 48)], [30, (15, 24), (25, 25)], [30, (23, 15), (25, 16)]),
    v!(31, [30, (13, 115), (3, 116)], [28, (2, 46), (29, 47)], [30, (42, 24), (1, 25)], [30, (23, 15), (28, 16)]),
    v!(32, [30, (17, 115)], [28, (10, 46), (23, 47)], [30, (10, 24), (35, 25)], [30, (19, 15), (35, 16)]),
    v!(33, [30, (17, 115), (1, 116)], [28, (14, 46), (21, 47)], [30, (29, 24), (19, 25)], [30, (11, 15), (46, 16)]),
    v!(34, [30, (13, 115), (6, 116)], [28, (14, 46), (23, 47)], [30, (44, 24), (7, 25)], [30, (59, 16), (1, 17)]),
    v!(35, [30, (12, 121), (7, 122)], [28, (12, 47), (26, 48)], [30, (39, 24), (14, 25)], [30, (22, 15), (41, 16)]),
    v!(36, [30, (6, 121), (14, 122)], [28, (6, 47), (34, 48)], [30, (46, 24), (10, 25)], [30, (2, 15), (64, 16)]),
    v!(37, [30, (17, 122), (4, 123)], [28, (29, 46), (14, 47)], [30, (49, 24), (10, 25)], [30, (24, 15), (46, 16)]),
    v!(38, [30, (4, 122), (18, 123)], [28, (13, 46), (32, 47)], [30, (48, 24), (14, 25)], [30, (42, 15), (32, 16)]),
    v!(39, [30, (20, 117), (4, 118)], [28, (40, 47), (7, 48)], [30, (43, 24), (22, 25)], [30, (10, 15), (67, 16)]),
    v!(40, [30, (19, 118), (6, 119)], [28, (18, 47), (31, 48)], [30, (34, 24), (34, 25)], [30, (20, 15), (61, 16)]),
];

#[cfg(test)]
mod tests {
    use super::*;

    // VersionTestCase.testVersionForNumber (número y dimensión).
    #[test]
    fn version_for_number() {
        for i in 1..=40u32 {
            let version = Version::get_version_for_number(i);
            assert_eq!(i, version.version_number());
            assert_eq!(4 * i as usize + 17, version.dimension_for_version());
        }
    }

    // VersionTestCase.testBadVersion.
    #[test]
    #[should_panic]
    fn bad_version() {
        Version::get_version_for_number(0);
    }

    /// Total de palabras por versión (ISO 18004:2006, tabla 9). Además, los
    /// bloques de los cuatro niveles suman ese mismo total: detecta cualquier
    /// error al copiar la tabla.
    #[test]
    fn table_is_consistent() {
        const TOTAL: [usize; 40] = [
            26, 44, 70, 100, 134, 172, 196, 242, 292, 346, 404, 466, 532, 581, 655, 733, 815, 901,
            991, 1085, 1156, 1258, 1364, 1474, 1588, 1706, 1828, 1921, 2051, 2185, 2323, 2465,
            2611, 2761, 2876, 3034, 3196, 3362, 3532, 3706,
        ];
        for (i, &total) in TOTAL.iter().enumerate() {
            let version = Version::get_version_for_number(i as u32 + 1);
            assert_eq!(total, version.total_codewords(), "versión {}", i + 1);
            for level in EcLevel::ALL {
                let blocks = version.ec_blocks_for_level(level);
                let sum: usize = blocks
                    .ec_blocks
                    .iter()
                    .map(|b| b.count * (b.data_codewords + blocks.ec_codewords_per_block))
                    .sum();
                assert_eq!(total, sum, "versión {} nivel {level}", i + 1);
            }
        }
    }
}
