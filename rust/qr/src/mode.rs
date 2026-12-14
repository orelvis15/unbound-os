// SPDX-License-Identifier: Apache-2.0
// Port de ZXing 3.5.4 (Copyright 2007 ZXing authors, Apache-2.0):
// com/google/zxing/qrcode/decoder/Mode.java.
//! Modos de datos (`Mode`), solo los que elige el codificador sin pistas.

use std::fmt;

use crate::version::Version;

/// Modo de los datos (ISO 18004:2006, 6.4.1, tablas 2 y 3).
///
/// De los modos de Java solo están los tres que puede elegir
/// `Encoder.chooseMode` sin pistas: KANJI exige la pista
/// `CHARACTER_SET=Shift_JIS`, ECI y FNC1 son cabeceras que solo añaden otras
/// pistas, y TERMINATOR, STRUCTURED_APPEND y HANZI no los usa el codificador.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mode {
    /// Dígitos `0`–`9`, tres por cada 10 bits.
    Numeric,
    /// Dígitos, mayúsculas y ` $%*+-./:`, dos por cada 11 bits.
    Alphanumeric,
    /// Bytes ISO-8859-1, uno por cada 8 bits.
    Byte,
}

impl Mode {
    /// Bits de longitud para las versiones 1–9, 10–26 y 27–40
    /// (`characterCountBitsForVersions`).
    fn character_count_bits_for_versions(self) -> [u32; 3] {
        match self {
            Mode::Numeric => [10, 12, 14],
            Mode::Alphanumeric => [9, 11, 13],
            Mode::Byte => [8, 16, 16],
        }
    }

    /// Bits con los que se escribe, en `version`, el número de caracteres que
    /// siguen en este modo (`getCharacterCountBits`).
    pub(crate) fn character_count_bits(self, version: &Version) -> u32 {
        let number = version.version_number();
        let offset = if number <= 9 {
            0
        } else if number <= 26 {
            1
        } else {
            2
        };
        self.character_count_bits_for_versions()[offset]
    }

    /// Los cuatro bits del indicador de modo (`getBits()`).
    pub(crate) fn bits(self) -> u32 {
        match self {
            Mode::Numeric => 0x01,
            Mode::Alphanumeric => 0x02,
            Mode::Byte => 0x04,
        }
    }

    /// Nombre de la constante en Java (`name()`).
    pub fn name(self) -> &'static str {
        match self {
            Mode::Numeric => "NUMERIC",
            Mode::Alphanumeric => "ALPHANUMERIC",
            Mode::Byte => "BYTE",
        }
    }
}

impl fmt::Display for Mode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // ModeTestCase.testCharacterCount, sin la línea de KANJI.
    #[test]
    fn character_count() {
        let v = Version::get_version_for_number;
        assert_eq!(10, Mode::Numeric.character_count_bits(v(5)));
        assert_eq!(12, Mode::Numeric.character_count_bits(v(26)));
        assert_eq!(14, Mode::Numeric.character_count_bits(v(40)));
        assert_eq!(9, Mode::Alphanumeric.character_count_bits(v(6)));
        assert_eq!(8, Mode::Byte.character_count_bits(v(7)));
    }

    // ModeTestCase.testForBits: los bits de cada modo portado.
    #[test]
    fn bits() {
        assert_eq!(0x01, Mode::Numeric.bits());
        assert_eq!(0x02, Mode::Alphanumeric.bits());
        assert_eq!(0x04, Mode::Byte.bits());
    }
}
