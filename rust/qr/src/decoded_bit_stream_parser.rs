// SPDX-License-Identifier: Apache-2.0
// Port de ZXing 3.5.4 (Copyright 2007 ZXing authors, Apache-2.0):
// com/google/zxing/qrcode/decoder/DecodedBitStreamParser.java.
//! Del flujo de bits corregido al texto (`DecodedBitStreamParser`, ISO
//! 18004:2006, 6.4.3 a 6.4.7): segmentos numéricos, alfanuméricos (con
//! FNC1), de bytes, kanji y hanzi, cabeceras ECI y de anexión estructurada.
//!
//! Solo se calcula el texto (`DecoderResult.getText()`); los metadatos
//! (segmentos de bytes, secuencia y paridad, modificador de simbología) no
//! cambian el texto y no se guardan, pero sus bits se leen igual.

use crate::DecodeError;
use crate::bit_source::{BitSource, NotEnoughBits};
use crate::character_set_eci;
use crate::charset::Charset;
use crate::mode::Mode;
use crate::string_utils;
use crate::version::Version;

/// Los 45 caracteres del modo alfanumérico, por su valor.
const ALPHANUMERIC_CHARS: &[u8; 45] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ $%*+-./:";
/// Subconjunto GB2312 del modo hanzi.
const GB2312_SUBSET: i32 = 1;

/// Las `IllegalArgumentException` de `readBits` las convierte Java en
/// `FormatException`.
impl From<NotEnoughBits> for DecodeError {
    fn from(_: NotEnoughBits) -> DecodeError {
        DecodeError::Format
    }
}

/// `decode(bytes, version, ecLevel, hints)` sin pistas: el texto.
pub(crate) fn decode(bytes: &[u8], version: &Version) -> Result<String, DecodeError> {
    let mut bits = BitSource::new(bytes);
    let mut result = String::with_capacity(50);

    let mut current_character_set_eci: Option<Charset> = None;
    let mut fc1_in_effect = false;
    loop {
        // ¿Otro segmento?
        let mode = if bits.available() < 4 {
            // Se da por terminado; en rigor debería haber un TERMINATOR.
            Mode::Terminator
        } else {
            // El modo va en 4 bits; uno desconocido es
            // IllegalArgumentException, es decir, FormatException.
            Mode::for_bits(bits.read_bits(4)?).ok_or(DecodeError::Format)?
        };
        match mode {
            Mode::Terminator => {}
            Mode::Fnc1FirstPosition | Mode::Fnc1SecondPosition => {
                // Poco se hace con FNC1 salvo retocar un poco el resultado,
                // como dice el estándar (y la simbología, que no se guarda).
                fc1_in_effect = true;
            }
            Mode::StructuredAppend => {
                if bits.available() < 16 {
                    return Err(DecodeError::Format);
                }
                // Número de símbolo y paridad: 8 bits cada uno. Son
                // metadatos del resultado, no del texto.
                bits.read_bits(8)?;
                bits.read_bits(8)?;
            }
            Mode::Eci => {
                // El recuento no se aplica a ECI.
                let value = parse_eci_value(&mut bits)?;
                current_character_set_eci = Some(
                    character_set_eci::get_character_set_eci_by_value(value)?
                        .ok_or(DecodeError::Format)?,
                );
            }
            Mode::Hanzi => {
                // Hanzi no empieza por el recuento: primero va el
                // subconjunto.
                let subset = bits.read_bits(4)?;
                let count_hanzi = bits.read_bits(mode.character_count_bits(version))?;
                if subset == GB2312_SUBSET {
                    decode_hanzi_segment(&mut bits, &mut result, count_hanzi)?;
                }
            }
            _ => {
                // Los modos "normales": cuántos caracteres siguen.
                let count = bits.read_bits(mode.character_count_bits(version))?;
                match mode {
                    Mode::Numeric => decode_numeric_segment(&mut bits, &mut result, count)?,
                    Mode::Alphanumeric => {
                        decode_alphanumeric_segment(&mut bits, &mut result, count, fc1_in_effect)?
                    }
                    Mode::Byte => decode_byte_segment(
                        &mut bits,
                        &mut result,
                        count,
                        current_character_set_eci,
                    )?,
                    Mode::Kanji => decode_kanji_segment(&mut bits, &mut result, count)?,
                    _ => return Err(DecodeError::Format),
                }
            }
        }
        if mode == Mode::Terminator {
            break;
        }
    }

    Ok(result)
}

/// `decodeHanziSegment`: pares de bytes GB2312 en 13 bits.
fn decode_hanzi_segment(
    bits: &mut BitSource<'_>,
    result: &mut String,
    mut count: i32,
) -> Result<(), DecodeError> {
    // Sin leer más bits de los que hay.
    if count as i64 * 13 > bits.available() as i64 {
        return Err(DecodeError::Format);
    }

    // Cada carácter son 2 bytes, que se decodifican después como GB2312.
    let mut buffer = Vec::with_capacity(2 * count as usize);
    while count > 0 {
        // 13 bits por carácter de 2 bytes.
        let two_bytes = bits.read_bits(13)?;
        let mut assembled_two_bytes = ((two_bytes / 0x060) << 8) | (two_bytes % 0x060);
        if assembled_two_bytes < 0x00A00 {
            // Entre 0xA1A1 y 0xAAFE.
            assembled_two_bytes += 0x0A1A1;
        } else {
            // Entre 0xB0A1 y 0xFAFE.
            assembled_two_bytes += 0x0A6A1;
        }
        buffer.push(((assembled_two_bytes >> 8) & 0xFF) as u8);
        buffer.push((assembled_two_bytes & 0xFF) as u8);
        count -= 1;
    }

    result.push_str(&Charset::GB2312.decode(&buffer));
    Ok(())
}

/// `decodeKanjiSegment`: pares de bytes Shift_JIS en 13 bits.
fn decode_kanji_segment(
    bits: &mut BitSource<'_>,
    result: &mut String,
    mut count: i32,
) -> Result<(), DecodeError> {
    // Sin leer más bits de los que hay.
    if count as i64 * 13 > bits.available() as i64 {
        return Err(DecodeError::Format);
    }

    // Cada carácter son 2 bytes, que se decodifican después como Shift_JIS.
    let mut buffer = Vec::with_capacity(2 * count as usize);
    while count > 0 {
        // 13 bits por carácter de 2 bytes.
        let two_bytes = bits.read_bits(13)?;
        let mut assembled_two_bytes = ((two_bytes / 0x0C0) << 8) | (two_bytes % 0x0C0);
        if assembled_two_bytes < 0x01F00 {
            // Entre 0x8140 y 0x9FFC.
            assembled_two_bytes += 0x08140;
        } else {
            // Entre 0xE040 y 0xEBBF.
            assembled_two_bytes += 0x0C140;
        }
        buffer.push((assembled_two_bytes >> 8) as u8);
        buffer.push(assembled_two_bytes as u8);
        count -= 1;
    }
    result.push_str(&Charset::SHIFT_JIS.decode(&buffer));
    Ok(())
}

/// `decodeByteSegment`: `count` bytes en el juego de caracteres del último
/// ECI o, si no hubo, el que adivine `StringUtils.guessCharset`.
fn decode_byte_segment(
    bits: &mut BitSource<'_>,
    result: &mut String,
    count: i32,
    current_character_set_eci: Option<Charset>,
) -> Result<(), DecodeError> {
    // Sin leer más bits de los que hay.
    if 8 * count as i64 > bits.available() as i64 {
        return Err(DecodeError::Format);
    }

    let mut read_bytes = Vec::with_capacity(count as usize);
    for _ in 0..count {
        read_bytes.push(bits.read_bits(8)? as u8);
    }
    // El estándar (6.4.5) no dice qué juego suponer sin ECI; se han visto
    // ISO-8859-1 y Shift_JIS.
    let encoding = match current_character_set_eci {
        None => string_utils::guess_charset(&read_bytes),
        Some(charset) => charset,
    };
    result.push_str(&encoding.decode(&read_bytes));
    Ok(())
}

/// `toAlphaNumericChar`.
fn to_alpha_numeric_char(value: i32) -> Result<char, DecodeError> {
    usize::try_from(value)
        .ok()
        .and_then(|i| ALPHANUMERIC_CHARS.get(i))
        .map(|&c| char::from(c))
        .ok_or(DecodeError::Format)
}

/// `decodeAlphanumericSegment`: dos caracteres por cada 11 bits; con FNC1,
/// `%` es el separador 0x1D y `%%` es `%`.
fn decode_alphanumeric_segment(
    bits: &mut BitSource<'_>,
    result: &mut String,
    mut count: i32,
    fc1_in_effect: bool,
) -> Result<(), DecodeError> {
    // De dos en dos.
    let start = result.len();
    while count > 1 {
        if bits.available() < 11 {
            return Err(DecodeError::Format);
        }
        let next_two_chars_bits = bits.read_bits(11)?;
        result.push(to_alpha_numeric_char(next_two_chars_bits / 45)?);
        result.push(to_alpha_numeric_char(next_two_chars_bits % 45)?);
        count -= 2;
    }
    if count == 1 {
        // Queda uno.
        if bits.available() < 6 {
            return Err(DecodeError::Format);
        }
        result.push(to_alpha_numeric_char(bits.read_bits(6)?)?);
    }
    // Secciones 6.4.8.1 y 6.4.8.2.
    if fc1_in_effect {
        // En un modo FNC1 hay que retocar el resultado. Lo añadido por este
        // segmento es ASCII: los índices de byte son los de carácter.
        let mut segment = result.split_off(start).into_bytes();
        let mut i = 0;
        while i < segment.len() {
            if segment[i] == b'%' {
                if i < segment.len() - 1 && segment[i + 1] == b'%' {
                    // %% se escribe %.
                    segment.remove(i + 1);
                } else {
                    // En alfanumérico, % es el separador FNC1, 0x1D.
                    segment[i] = 0x1D;
                }
            }
            i += 1;
        }
        result.push_str(std::str::from_utf8(&segment).expect("ASCII"));
    }
    Ok(())
}

/// `decodeNumericSegment`: tres dígitos por cada 10 bits, dos en 7 y uno en
/// 4.
fn decode_numeric_segment(
    bits: &mut BitSource<'_>,
    result: &mut String,
    mut count: i32,
) -> Result<(), DecodeError> {
    // De tres en tres.
    while count >= 3 {
        // 10 bits por tres dígitos.
        if bits.available() < 10 {
            return Err(DecodeError::Format);
        }
        let three_digits_bits = bits.read_bits(10)?;
        if three_digits_bits >= 1000 {
            return Err(DecodeError::Format);
        }
        result.push(to_alpha_numeric_char(three_digits_bits / 100)?);
        result.push(to_alpha_numeric_char((three_digits_bits / 10) % 10)?);
        result.push(to_alpha_numeric_char(three_digits_bits % 10)?);
        count -= 3;
    }
    if count == 2 {
        // Quedan dos dígitos, en 7 bits.
        if bits.available() < 7 {
            return Err(DecodeError::Format);
        }
        let two_digits_bits = bits.read_bits(7)?;
        if two_digits_bits >= 100 {
            return Err(DecodeError::Format);
        }
        result.push(to_alpha_numeric_char(two_digits_bits / 10)?);
        result.push(to_alpha_numeric_char(two_digits_bits % 10)?);
    } else if count == 1 {
        // Queda uno.
        if bits.available() < 4 {
            return Err(DecodeError::Format);
        }
        let digit_bits = bits.read_bits(4)?;
        if digit_bits >= 10 {
            return Err(DecodeError::Format);
        }
        result.push(to_alpha_numeric_char(digit_bits)?);
    }
    Ok(())
}

/// `parseECIValue`: el valor ECI en 1, 2 o 3 bytes.
fn parse_eci_value(bits: &mut BitSource<'_>) -> Result<i32, DecodeError> {
    let first_byte = bits.read_bits(8)?;
    if (first_byte & 0x80) == 0 {
        // Un byte.
        return Ok(first_byte & 0x7F);
    }
    if (first_byte & 0xC0) == 0x80 {
        // Dos bytes.
        let second_byte = bits.read_bits(8)?;
        return Ok(((first_byte & 0x3F) << 8) | second_byte);
    }
    if (first_byte & 0xE0) == 0xC0 {
        // Tres bytes.
        let second_third_bytes = bits.read_bits(16)?;
        return Ok(((first_byte & 0x1F) << 16) | second_third_bytes);
    }
    Err(DecodeError::Format)
}

/// Port de `DecodedBitStreamParserTestCase`, con más casos.
#[cfg(test)]
mod tests {
    use super::*;

    /// `BitSourceBuilder`: escribe bits del alto al bajo y rellena con ceros
    /// el último byte.
    struct BitSourceBuilder {
        output: Vec<u8>,
        next_byte: i32,
        bits_left_in_next_byte: i32,
    }

    impl BitSourceBuilder {
        fn new() -> BitSourceBuilder {
            BitSourceBuilder {
                output: Vec::new(),
                next_byte: 0,
                bits_left_in_next_byte: 8,
            }
        }

        fn write(&mut self, value: i32, num_bits: i32) -> &mut Self {
            if num_bits <= self.bits_left_in_next_byte {
                self.next_byte <<= num_bits;
                self.next_byte |= value;
                self.bits_left_in_next_byte -= num_bits;
                if self.bits_left_in_next_byte == 0 {
                    self.output.push(self.next_byte as u8);
                    self.next_byte = 0;
                    self.bits_left_in_next_byte = 8;
                }
            } else {
                let bits_to_write_now = self.bits_left_in_next_byte;
                let num_rest_of_bits = num_bits - bits_to_write_now;
                let mask = 0xFF >> (8 - bits_to_write_now);
                let value_to_write_now = ((value as u32) >> num_rest_of_bits) as i32 & mask;
                self.write(value_to_write_now, bits_to_write_now);
                self.write(value & ((1 << num_rest_of_bits) - 1), num_rest_of_bits);
            }
            self
        }

        fn finish(&mut self) -> Vec<u8> {
            if self.bits_left_in_next_byte < 8 {
                let left = self.bits_left_in_next_byte;
                self.write(0, left);
            }
            self.output.clone()
        }
    }

    fn decode_v1(builder: &mut BitSourceBuilder) -> Result<String, DecodeError> {
        decode(&builder.finish(), Version::get_version_for_number(1))
    }

    #[test]
    fn simple_byte_mode() {
        let mut builder = BitSourceBuilder::new();
        builder.write(0x04, 4); // Modo byte
        builder.write(0x03, 8); // 3 bytes
        builder.write(0xF1, 8);
        builder.write(0xF2, 8);
        builder.write(0xF3, 8);
        assert_eq!(
            Ok("\u{f1}\u{f2}\u{f3}".to_string()),
            decode_v1(&mut builder)
        );
    }

    #[test]
    fn simple_sjis() {
        let mut builder = BitSourceBuilder::new();
        builder.write(0x04, 4); // Modo byte
        builder.write(0x04, 8); // 4 bytes
        builder.write(0xA1, 8);
        builder.write(0xA2, 8);
        builder.write(0xA3, 8);
        builder.write(0xD0, 8);
        assert_eq!(
            Ok("\u{ff61}\u{ff62}\u{ff63}\u{ff90}".to_string()),
            decode_v1(&mut builder)
        );
    }

    #[test]
    fn eci() {
        let mut builder = BitSourceBuilder::new();
        builder.write(0x07, 4); // Modo ECI
        builder.write(0x02, 8); // ECI 2 = CP437
        builder.write(0x04, 4); // Modo byte
        builder.write(0x03, 8); // 3 bytes
        builder.write(0xA1, 8);
        builder.write(0xA2, 8);
        builder.write(0xA3, 8);
        assert_eq!(
            Ok("\u{ed}\u{f3}\u{fa}".to_string()),
            decode_v1(&mut builder)
        );
    }

    #[test]
    fn hanzi() {
        let mut builder = BitSourceBuilder::new();
        builder.write(0x0D, 4); // Modo hanzi
        builder.write(0x01, 4); // Subconjunto 1 = GB2312
        builder.write(0x01, 8); // 1 carácter
        builder.write(0x03C1, 13);
        assert_eq!(Ok("\u{963f}".to_string()), decode_v1(&mut builder));
    }

    #[test]
    fn hanzi_level1() {
        let mut builder = BitSourceBuilder::new();
        builder.write(0x0D, 4); // Modo hanzi
        builder.write(0x01, 4); // Subconjunto 1 = GB2312
        builder.write(0x01, 8); // 1 carácter
        // A5A2 (U+30A2) => A5A2 - A1A1 = 401, 4*60 + 01 = 0181
        builder.write(0x0181, 13);
        assert_eq!(Ok("\u{30a2}".to_string()), decode_v1(&mut builder));
    }

    #[test]
    fn numeric_alphanumeric_and_terminator() {
        let mut builder = BitSourceBuilder::new();
        builder.write(0x01, 4); // Numérico
        builder.write(8, 10); // 8 dígitos
        builder.write(12, 10); // 012
        builder.write(345, 10); // 345
        builder.write(67, 7); // 67
        builder.write(0x02, 4); // Alfanumérico
        builder.write(3, 9); // 3 caracteres
        builder.write(10 * 45 + 36, 11); // "A "
        builder.write(44, 6); // ":"
        builder.write(0x00, 4); // Fin
        builder.write(0xEC, 8); // relleno
        assert_eq!(Ok("01234567A :".to_string()), decode_v1(&mut builder));
    }

    #[test]
    fn fnc1_alphanumeric() {
        let mut builder = BitSourceBuilder::new();
        builder.write(0x05, 4); // FNC1 en primera posición
        builder.write(0x02, 4); // Alfanumérico
        builder.write(5, 9); // "A%%%B": % es 38
        builder.write(10 * 45 + 38, 11);
        builder.write(38 * 45 + 38, 11);
        builder.write(11, 6);
        assert_eq!(Ok("A%\u{1d}B".to_string()), decode_v1(&mut builder));
    }

    #[test]
    fn format_errors() {
        // Modo desconocido.
        let mut builder = BitSourceBuilder::new();
        builder.write(0x06, 4);
        assert_eq!(Err(DecodeError::Format), decode_v1(&mut builder));
        // Más bytes de los que hay.
        let mut builder = BitSourceBuilder::new();
        builder.write(0x04, 4);
        builder.write(10, 8);
        builder.write(0x41, 8);
        assert_eq!(Err(DecodeError::Format), decode_v1(&mut builder));
        // Tres dígitos >= 1000.
        let mut builder = BitSourceBuilder::new();
        builder.write(0x01, 4);
        builder.write(3, 10);
        builder.write(1000, 10);
        assert_eq!(Err(DecodeError::Format), decode_v1(&mut builder));
        // ECI 14 no existe.
        let mut builder = BitSourceBuilder::new();
        builder.write(0x07, 4);
        builder.write(14, 8);
        assert_eq!(Err(DecodeError::Format), decode_v1(&mut builder));
        // Alfanumérico con valor 45.
        let mut builder = BitSourceBuilder::new();
        builder.write(0x02, 4);
        builder.write(1, 9);
        builder.write(45, 6);
        assert_eq!(Err(DecodeError::Format), decode_v1(&mut builder));
    }

    #[test]
    fn eci_utf8_then_guess() {
        let mut builder = BitSourceBuilder::new();
        builder.write(0x07, 4); // ECI
        builder.write(26, 8); // UTF-8
        builder.write(0x04, 4);
        builder.write(2, 8);
        builder.write(0xC3, 8);
        builder.write(0xB1, 8);
        assert_eq!(Ok("ñ".to_string()), decode_v1(&mut builder));
    }

    #[test]
    fn kanji() {
        let mut builder = BitSourceBuilder::new();
        builder.write(0x08, 4); // Kanji
        builder.write(1, 8); // 1 carácter
        // 点 es 0x935F en Shift_JIS: 0x935F - 0x8140 = 0x121F,
        // 0x12 * 0xC0 + 0x1F = 0xD9F.
        builder.write(0xD9F, 13);
        assert_eq!(Ok("\u{70b9}".to_string()), decode_v1(&mut builder));
    }
}
