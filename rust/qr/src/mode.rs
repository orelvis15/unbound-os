// SPDX-License-Identifier: Apache-2.0
// Port de ZXing 3.5.4 (Copyright 2007 ZXing authors, Apache-2.0):
// com/google/zxing/qrcode/decoder/Mode.java.
//! Modos de datos (`Mode`).

use std::fmt;

use crate::version::Version;

/// Modo de los datos (ISO 18004:2006, 6.4.1, tablas 2 y 3), con las mismas
/// constantes y en el mismo orden que el enum de Java.
///
/// El codificador sin pistas solo elige [`Mode::Numeric`],
/// [`Mode::Alphanumeric`] o [`Mode::Byte`] (KANJI exige la pista
/// `CHARACTER_SET=Shift_JIS`); el resto los lee el decodificador.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mode {
    /// Fin de los datos (no es un modo de verdad).
    Terminator,
    /// Dígitos `0`–`9`, tres por cada 10 bits.
    Numeric,
    /// Dígitos, mayúsculas y ` $%*+-./:`, dos por cada 11 bits.
    Alphanumeric,
    /// Cabecera de anexión estructurada (número de símbolo y paridad).
    StructuredAppend,
    /// Bytes, uno por cada 8 bits.
    Byte,
    /// Cabecera ECI: cambia el juego de caracteres de los bytes que siguen.
    Eci,
    /// Kanji en Shift_JIS, uno por cada 13 bits.
    Kanji,
    /// FNC1 en primera posición (GS1).
    Fnc1FirstPosition,
    /// FNC1 en segunda posición (AIM).
    Fnc1SecondPosition,
    /// Hanzi en GB2312 (GB/T 18284-2000), uno por cada 13 bits.
    Hanzi,
}

impl Mode {
    /// `forBits(bits)`: el modo de un indicador de 4 bits. Java lanza
    /// `IllegalArgumentException` con un indicador desconocido; aquí es
    /// `None`.
    pub(crate) fn for_bits(bits: i32) -> Option<Mode> {
        match bits {
            0x0 => Some(Mode::Terminator),
            0x1 => Some(Mode::Numeric),
            0x2 => Some(Mode::Alphanumeric),
            0x3 => Some(Mode::StructuredAppend),
            0x4 => Some(Mode::Byte),
            0x5 => Some(Mode::Fnc1FirstPosition),
            0x7 => Some(Mode::Eci),
            0x8 => Some(Mode::Kanji),
            0x9 => Some(Mode::Fnc1SecondPosition),
            // 0xD es de GB/T 18284-2000; fuera de China puede no estar.
            0xD => Some(Mode::Hanzi),
            _ => None,
        }
    }

    /// Bits de longitud para las versiones 1–9, 10–26 y 27–40
    /// (`characterCountBitsForVersions`).
    fn character_count_bits_for_versions(self) -> [u32; 3] {
        match self {
            Mode::Numeric => [10, 12, 14],
            Mode::Alphanumeric => [9, 11, 13],
            Mode::Byte => [8, 16, 16],
            Mode::Kanji | Mode::Hanzi => [8, 10, 12],
            Mode::Terminator
            | Mode::StructuredAppend
            | Mode::Eci
            | Mode::Fnc1FirstPosition
            | Mode::Fnc1SecondPosition => [0, 0, 0],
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
            Mode::Terminator => 0x00,
            Mode::Numeric => 0x01,
            Mode::Alphanumeric => 0x02,
            Mode::StructuredAppend => 0x03,
            Mode::Byte => 0x04,
            Mode::Eci => 0x07,
            Mode::Kanji => 0x08,
            Mode::Fnc1FirstPosition => 0x05,
            Mode::Fnc1SecondPosition => 0x09,
            Mode::Hanzi => 0x0D,
        }
    }

    /// Nombre de la constante en Java (`name()`).
    pub fn name(self) -> &'static str {
        match self {
            Mode::Terminator => "TERMINATOR",
            Mode::Numeric => "NUMERIC",
            Mode::Alphanumeric => "ALPHANUMERIC",
            Mode::StructuredAppend => "STRUCTURED_APPEND",
            Mode::Byte => "BYTE",
            Mode::Eci => "ECI",
            Mode::Kanji => "KANJI",
            Mode::Fnc1FirstPosition => "FNC1_FIRST_POSITION",
            Mode::Fnc1SecondPosition => "FNC1_SECOND_POSITION",
            Mode::Hanzi => "HANZI",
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

    const ALL: [Mode; 10] = [
        Mode::Terminator,
        Mode::Numeric,
        Mode::Alphanumeric,
        Mode::StructuredAppend,
        Mode::Byte,
        Mode::Eci,
        Mode::Kanji,
        Mode::Fnc1FirstPosition,
        Mode::Fnc1SecondPosition,
        Mode::Hanzi,
    ];

    // ModeTestCase.testCharacterCount.
    #[test]
    fn character_count() {
        let v = Version::get_version_for_number;
        assert_eq!(10, Mode::Numeric.character_count_bits(v(5)));
        assert_eq!(12, Mode::Numeric.character_count_bits(v(26)));
        assert_eq!(14, Mode::Numeric.character_count_bits(v(40)));
        assert_eq!(9, Mode::Alphanumeric.character_count_bits(v(6)));
        assert_eq!(8, Mode::Byte.character_count_bits(v(7)));
        assert_eq!(8, Mode::Kanji.character_count_bits(v(8)));
    }

    // ModeTestCase.testForBits y testBadMode; además, `forBits(getBits())`
    // devuelve el mismo modo para todos.
    #[test]
    fn for_bits() {
        assert_eq!(Some(Mode::Terminator), Mode::for_bits(0x00));
        assert_eq!(Some(Mode::Numeric), Mode::for_bits(0x01));
        assert_eq!(Some(Mode::Alphanumeric), Mode::for_bits(0x02));
        assert_eq!(Some(Mode::Byte), Mode::for_bits(0x04));
        assert_eq!(Some(Mode::Kanji), Mode::for_bits(0x08));
        assert_eq!(None, Mode::for_bits(0x10));
        for mode in ALL {
            assert_eq!(Some(mode), Mode::for_bits(mode.bits() as i32), "{mode}");
        }
        for bits in [0x6, 0xA, 0xB, 0xC, 0xE, 0xF] {
            assert_eq!(None, Mode::for_bits(bits));
        }
    }

    #[test]
    fn bits() {
        assert_eq!(0x01, Mode::Numeric.bits());
        assert_eq!(0x02, Mode::Alphanumeric.bits());
        assert_eq!(0x04, Mode::Byte.bits());
    }
}
