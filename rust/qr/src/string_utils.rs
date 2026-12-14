// SPDX-License-Identifier: Apache-2.0
// Port de ZXing 3.5.4 (Copyright (C) 2010 ZXing authors, Apache-2.0):
// com/google/zxing/common/StringUtils.java.
//! Juego de caracteres de un segmento de bytes sin ECI
//! (`StringUtils.guessCharset`).

use crate::charset::Charset;

/// `guessCharset(bytes, hints)` sin la pista `CHARACTER_SET`.
///
/// Distingue UTF-16 (con BOM), UTF-8, Shift_JIS e ISO-8859-1; si no encaja
/// ninguno, el juego por defecto de la plataforma, que en Android y en la
/// JVM desde Java 18 (JEP 400) es UTF-8. Con ese defecto,
/// `ASSUME_SHIFT_JIS` es falso.
pub(crate) fn guess_charset(bytes: &[u8]) -> Charset {
    // Primero UTF-16: cualquier cosa con su BOM se supone UTF-16.
    if bytes.len() > 2
        && ((bytes[0] == 0xFE && bytes[1] == 0xFF) || (bytes[0] == 0xFF && bytes[1] == 0xFE))
    {
        return Charset::UTF_16;
    }

    // De momento solo distingue ISO-8859-1, UTF-8 y Shift_JIS, que deberían
    // ser con mucho los más comunes.
    let length = bytes.len();
    let mut can_be_iso88591 = true;
    let mut can_be_shift_jis = true;
    let mut can_be_utf8 = true;
    let mut utf8_bytes_left = 0;
    let mut utf2_bytes_chars = 0;
    let mut utf3_bytes_chars = 0;
    let mut utf4_bytes_chars = 0;
    let mut sjis_bytes_left = 0;
    let mut sjis_katakana_chars = 0;
    let mut sjis_cur_katakana_word_length = 0;
    let mut sjis_cur_double_bytes_word_length = 0;
    let mut sjis_max_katakana_word_length = 0;
    let mut sjis_max_double_bytes_word_length = 0;
    let mut iso_high_other = 0usize;

    let utf8bom = bytes.len() > 3 && bytes[0] == 0xEF && bytes[1] == 0xBB && bytes[2] == 0xBF;

    for &value in bytes {
        if !(can_be_iso88591 || can_be_shift_jis || can_be_utf8) {
            break;
        }

        // UTF-8.
        if can_be_utf8 {
            if utf8_bytes_left > 0 {
                if (value & 0x80) == 0 {
                    can_be_utf8 = false;
                } else {
                    utf8_bytes_left -= 1;
                }
            } else if (value & 0x80) != 0 {
                if (value & 0x40) == 0 {
                    can_be_utf8 = false;
                } else {
                    utf8_bytes_left += 1;
                    if (value & 0x20) == 0 {
                        utf2_bytes_chars += 1;
                    } else {
                        utf8_bytes_left += 1;
                        if (value & 0x10) == 0 {
                            utf3_bytes_chars += 1;
                        } else {
                            utf8_bytes_left += 1;
                            if (value & 0x08) == 0 {
                                utf4_bytes_chars += 1;
                            } else {
                                can_be_utf8 = false;
                            }
                        }
                    }
                }
            }
        }

        // ISO-8859-1.
        if can_be_iso88591 {
            if value > 0x7F && value < 0xA0 {
                can_be_iso88591 = false;
            } else if value > 0x9F && (value < 0xC0 || value == 0xD7 || value == 0xF7) {
                iso_high_other += 1;
            }
        }

        // Shift_JIS.
        if can_be_shift_jis {
            if sjis_bytes_left > 0 {
                if value < 0x40 || value == 0x7F || value > 0xFC {
                    can_be_shift_jis = false;
                } else {
                    sjis_bytes_left -= 1;
                }
            } else if value == 0x80 || value == 0xA0 || value > 0xEF {
                can_be_shift_jis = false;
            } else if value > 0xA0 && value < 0xE0 {
                sjis_katakana_chars += 1;
                sjis_cur_double_bytes_word_length = 0;
                sjis_cur_katakana_word_length += 1;
                if sjis_cur_katakana_word_length > sjis_max_katakana_word_length {
                    sjis_max_katakana_word_length = sjis_cur_katakana_word_length;
                }
            } else if value > 0x7F {
                sjis_bytes_left += 1;
                sjis_cur_katakana_word_length = 0;
                sjis_cur_double_bytes_word_length += 1;
                if sjis_cur_double_bytes_word_length > sjis_max_double_bytes_word_length {
                    sjis_max_double_bytes_word_length = sjis_cur_double_bytes_word_length;
                }
            } else {
                sjis_cur_katakana_word_length = 0;
                sjis_cur_double_bytes_word_length = 0;
            }
        }
    }

    if can_be_utf8 && utf8_bytes_left > 0 {
        can_be_utf8 = false;
    }
    if can_be_shift_jis && sjis_bytes_left > 0 {
        can_be_shift_jis = false;
    }

    // Fácil: con BOM o al menos un carácter válido de varios bytes (y nada
    // que lo impida), UTF-8.
    if can_be_utf8 && (utf8bom || utf2_bytes_chars + utf3_bytes_chars + utf4_bytes_chars > 0) {
        return Charset::UTF_8;
    }
    // Fácil: con 3 o más caracteres no ASCII seguidos válidos (y nada que lo
    // impida), Shift_JIS. (`ASSUME_SHIFT_JIS` es falso: ver arriba.)
    if can_be_shift_jis
        && (sjis_max_katakana_word_length >= 3 || sjis_max_double_bytes_word_length >= 3)
    {
        return Charset::SHIFT_JIS;
    }
    // Entre Shift_JIS e ISO-8859-1 en palabras cortas, a ojo: si solo se
    // vieron dos katakana seguidos en todo el texto, o al menos un 10 % de
    // bytes que serían símbolos "altos" de Latin-1, Shift_JIS; si no,
    // ISO-8859-1.
    if can_be_iso88591 && can_be_shift_jis {
        return if (sjis_max_katakana_word_length == 2 && sjis_katakana_chars == 2)
            || iso_high_other * 10 >= length
        {
            Charset::SHIFT_JIS
        } else {
            Charset::ISO_8859_1
        };
    }

    // Si no, por orden: ISO-8859-1, Shift_JIS, UTF-8 y el de la plataforma.
    if can_be_iso88591 {
        return Charset::ISO_8859_1;
    }
    if can_be_shift_jis {
        return Charset::SHIFT_JIS;
    }
    if can_be_utf8 {
        return Charset::UTF_8;
    }
    // A ciegas: el de la plataforma (UTF-8).
    Charset::UTF_8
}

/// Port de `StringUtilsTestCase`.
#[cfg(test)]
mod tests {
    use super::*;

    /// `java.util.Random(seed).nextBytes`.
    fn java_random_bytes(seed: i64, len: usize) -> Vec<u8> {
        let mut state = (seed as u64 ^ 0x5DEECE66D) & ((1 << 48) - 1);
        let mut next_int = || {
            state = (state.wrapping_mul(0x5DEECE66D).wrapping_add(0xB)) & ((1 << 48) - 1);
            (state >> 16) as i32
        };
        let mut bytes = Vec::with_capacity(len);
        while bytes.len() < len {
            let mut rnd = next_int();
            let n = (len - bytes.len()).min(4);
            for _ in 0..n {
                bytes.push(rnd as u8);
                rnd >>= 8;
            }
        }
        bytes
    }

    #[test]
    fn random() {
        let bytes = java_random_bytes(1234, 1000);
        // El de la plataforma.
        assert_eq!(Charset::UTF_8, guess_charset(&bytes));
    }

    #[test]
    fn short_shift_jis1() {
        // 金魚
        assert_eq!(Charset::SHIFT_JIS, guess_charset(&[0x8b, 0xe0, 0x8b, 0x9b]));
    }

    #[test]
    fn short_iso885911() {
        // båd
        assert_eq!(Charset::ISO_8859_1, guess_charset(&[0x62, 0xe5, 0x64]));
    }

    #[test]
    fn short_utf81() {
        // Español
        assert_eq!(
            Charset::UTF_8,
            guess_charset(&[0x45, 0x73, 0x70, 0x61, 0xc3, 0xb1, 0x6f, 0x6c])
        );
    }

    #[test]
    fn mixed_shift_jis1() {
        // Hello 金!
        assert_eq!(
            Charset::SHIFT_JIS,
            guess_charset(&[0x48, 0x65, 0x6c, 0x6c, 0x6f, 0x20, 0x8b, 0xe0, 0x21])
        );
    }

    #[test]
    fn utf16_be() {
        // 调压柜
        assert_eq!(
            Charset::UTF_16,
            guess_charset(&[0xFE, 0xFF, 0x8c, 0x03, 0x53, 0x8b, 0x67, 0xdc])
        );
    }

    #[test]
    fn utf16_le() {
        // 调压柜
        assert_eq!(
            Charset::UTF_16,
            guess_charset(&[0xFF, 0xFE, 0x03, 0x8c, 0x8b, 0x53, 0xdc, 0x67])
        );
    }

    #[test]
    fn ascii_and_latin1() {
        // Vacío: 0 bytes altos * 10 >= 0 bytes, así que Shift_JIS.
        assert_eq!(Charset::SHIFT_JIS, guess_charset(b""));
        assert_eq!(
            Charset::ISO_8859_1,
            guess_charset(b"neomambi://contact?p=1")
        );
        // Un 10 % de símbolos altos de Latin-1: Shift_JIS.
        assert_eq!(Charset::SHIFT_JIS, guess_charset(&[0x41, 0xA9]));
    }
}
