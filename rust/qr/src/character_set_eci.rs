// SPDX-License-Identifier: Apache-2.0
// Port de ZXing 3.5.4 (Copyright 2008 ZXing authors, Apache-2.0):
// com/google/zxing/common/CharacterSetECI.java.
//! Del valor ECI (ISO 18004:2006, 6.4.2.1) al juego de caracteres.

use crate::DecodeError;
use crate::charset::{Charset, DoubleByte, SingleByte};

/// `CharacterSetECI.getCharacterSetECIByValue(value).getCharset()`.
///
/// Un valor negativo o de 900 en adelante es `FormatException`. Un valor
/// sin juego registrado da `None` (en ZXing, `null`). ZXing solo registra
/// los juegos que la JVM admite: OpenJDK no tiene `ISO8859_10` (ECI 12) ni
/// `ISO8859_14` (ECI 16), así que esos dos valores también dan `None`.
pub(crate) fn get_character_set_eci_by_value(value: i32) -> Result<Option<Charset>, DecodeError> {
    if !(0..900).contains(&value) {
        return Err(DecodeError::Format);
    }
    Ok(Some(match value {
        0 | 2 => Charset::SingleByte(SingleByte::Cp437),
        1 | 3 => Charset::Iso8859_1,
        4 => Charset::SingleByte(SingleByte::Iso8859_2),
        5 => Charset::SingleByte(SingleByte::Iso8859_3),
        6 => Charset::SingleByte(SingleByte::Iso8859_4),
        7 => Charset::SingleByte(SingleByte::Iso8859_5),
        8 => Charset::SingleByte(SingleByte::Iso8859_6),
        9 => Charset::SingleByte(SingleByte::Iso8859_7),
        10 => Charset::SingleByte(SingleByte::Iso8859_8),
        11 => Charset::SingleByte(SingleByte::Iso8859_9),
        // 12: ISO8859_10, no está en la JVM.
        13 => Charset::SingleByte(SingleByte::Iso8859_11),
        15 => Charset::SingleByte(SingleByte::Iso8859_13),
        // 16: ISO8859_14, no está en la JVM.
        17 => Charset::SingleByte(SingleByte::Iso8859_15),
        18 => Charset::SingleByte(SingleByte::Iso8859_16),
        20 => Charset::SHIFT_JIS,
        21 => Charset::SingleByte(SingleByte::Cp1250),
        22 => Charset::SingleByte(SingleByte::Cp1251),
        23 => Charset::SingleByte(SingleByte::Cp1252),
        24 => Charset::SingleByte(SingleByte::Cp1256),
        25 => Charset::Utf16Be,
        26 => Charset::UTF_8,
        27 | 170 => Charset::UsAscii,
        28 => Charset::DoubleByte(DoubleByte::Big5),
        29 => Charset::Gb18030,
        30 => Charset::DoubleByte(DoubleByte::EucKr),
        _ => return Ok(None),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values() {
        assert_eq!(Err(DecodeError::Format), get_character_set_eci_by_value(-1));
        assert_eq!(
            Err(DecodeError::Format),
            get_character_set_eci_by_value(900)
        );
        assert_eq!(Ok(None), get_character_set_eci_by_value(899));
        assert_eq!(Ok(None), get_character_set_eci_by_value(12));
        assert_eq!(Ok(None), get_character_set_eci_by_value(14));
        assert_eq!(Ok(None), get_character_set_eci_by_value(16));
        assert_eq!(Ok(None), get_character_set_eci_by_value(19));
        assert_eq!(Ok(Some(Charset::UTF_8)), get_character_set_eci_by_value(26));
        assert_eq!(
            Ok(Some(Charset::UsAscii)),
            get_character_set_eci_by_value(170)
        );
        assert_eq!(
            Ok(Some(Charset::Iso8859_1)),
            get_character_set_eci_by_value(3)
        );
        assert_eq!(
            Ok(Some(Charset::SingleByte(SingleByte::Cp437))),
            get_character_set_eci_by_value(0)
        );
    }
}
