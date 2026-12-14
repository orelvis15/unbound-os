// SPDX-License-Identifier: Apache-2.0
// Port de ZXing 3.5.4 (Copyright 2007 ZXing authors, Apache-2.0):
// com/google/zxing/qrcode/decoder/BitMatrixParser.java.
//! Lectura de versión, formato y palabras de la matriz de módulos
//! (`BitMatrixParser`).

use crate::DecodeError;
use crate::bit_matrix::BitMatrix;
use crate::data_mask;
use crate::format_information::FormatInformation;
use crate::version::Version;

/// `BitMatrixParser`: es dueño de la matriz, que se desenmascara (y se
/// vuelve a enmascarar o se refleja) en su sitio, como en Java.
pub(crate) struct BitMatrixParser {
    bit_matrix: BitMatrix,
    parsed_version: Option<&'static Version>,
    parsed_format_info: Option<FormatInformation>,
    mirror: bool,
}

impl BitMatrixParser {
    /// Falla con `FormatException` si el lado no es de un código QR (al
    /// menos 21 y 1 módulo 4).
    pub(crate) fn new(bit_matrix: BitMatrix) -> Result<BitMatrixParser, DecodeError> {
        let dimension = bit_matrix.height();
        if dimension < 21 || (dimension & 0x03) != 1 {
            return Err(DecodeError::Format);
        }
        Ok(BitMatrixParser {
            bit_matrix,
            parsed_version: None,
            parsed_format_info: None,
            mirror: false,
        })
    }

    /// `readFormatInformation()`: lee las dos copias de la información de
    /// formato (una junto a la esquina superior izquierda y otra repartida
    /// entre las otras dos esquinas).
    pub(crate) fn read_format_information(&mut self) -> Result<FormatInformation, DecodeError> {
        if let Some(info) = self.parsed_format_info {
            return Ok(info);
        }

        // La copia de arriba a la izquierda.
        let mut format_info_bits1 = 0;
        for i in 0..6 {
            format_info_bits1 = self.copy_bit(i, 8, format_info_bits1);
        }
        // ... saltando un bit de la temporización ...
        format_info_bits1 = self.copy_bit(7, 8, format_info_bits1);
        format_info_bits1 = self.copy_bit(8, 8, format_info_bits1);
        format_info_bits1 = self.copy_bit(8, 7, format_info_bits1);
        // ... y otro.
        for j in (0..=5).rev() {
            format_info_bits1 = self.copy_bit(8, j, format_info_bits1);
        }

        // La copia de arriba a la derecha y abajo a la izquierda.
        let dimension = self.bit_matrix.height();
        let mut format_info_bits2 = 0;
        let j_min = dimension - 7;
        for j in (j_min..=dimension - 1).rev() {
            format_info_bits2 = self.copy_bit(8, j, format_info_bits2);
        }
        for i in dimension - 8..dimension {
            format_info_bits2 = self.copy_bit(i, 8, format_info_bits2);
        }

        self.parsed_format_info =
            FormatInformation::decode_format_information(format_info_bits1, format_info_bits2);
        self.parsed_format_info.ok_or(DecodeError::Format)
    }

    /// `readVersion()`: hasta la versión 6 sale del lado; desde la 7 se lee
    /// la información de versión (arriba a la derecha y, si no, abajo a la
    /// izquierda) y ha de coincidir con el lado.
    pub(crate) fn read_version(&mut self) -> Result<&'static Version, DecodeError> {
        if let Some(version) = self.parsed_version {
            return Ok(version);
        }

        let dimension = self.bit_matrix.height();

        let provisional_version = (dimension - 17) / 4;
        if provisional_version <= 6 {
            // Java no guarda esta versión en parsedVersion.
            return Version::version_for_number(provisional_version).ok_or(DecodeError::Format);
        }

        // Arriba a la derecha: 3 de ancho por 6 de alto.
        let mut version_bits = 0;
        let ij_min = dimension - 11;
        for j in (0..=5).rev() {
            for i in (ij_min..=dimension - 9).rev() {
                version_bits = self.copy_bit(i, j, version_bits);
            }
        }

        if let Some(version) = Version::decode_version_information(version_bits)
            && version.dimension_for_version() as i32 == dimension
        {
            self.parsed_version = Some(version);
            return Ok(version);
        }

        // No ha salido: abajo a la izquierda, 6 de ancho por 3 de alto.
        version_bits = 0;
        for i in (0..=5).rev() {
            for j in (ij_min..=dimension - 9).rev() {
                version_bits = self.copy_bit(i, j, version_bits);
            }
        }

        if let Some(version) = Version::decode_version_information(version_bits)
            && version.dimension_for_version() as i32 == dimension
        {
            self.parsed_version = Some(version);
            return Ok(version);
        }
        Err(DecodeError::Format)
    }

    /// `copyBit(i, j, versionBits)`: añade el módulo (`i`, `j`) (o (`j`,
    /// `i`) si se lee reflejado) a la derecha de `version_bits`.
    fn copy_bit(&self, i: i32, j: i32, version_bits: i32) -> i32 {
        let bit = if self.mirror {
            self.bit_matrix.get(j, i)
        } else {
            self.bit_matrix.get(i, j)
        };
        if bit {
            (version_bits << 1) | 0x1
        } else {
            version_bits << 1
        }
    }

    /// `readCodewords()`: quita la máscara (en la propia matriz) y lee las
    /// palabras en zigzag, por parejas de columnas de derecha a izquierda,
    /// saltando los módulos fijos.
    pub(crate) fn read_codewords(&mut self) -> Result<Vec<u8>, DecodeError> {
        let format_info = self.read_format_information()?;
        let version = self.read_version()?;

        // La máscara de este símbolo.
        let dimension = self.bit_matrix.height();
        data_mask::unmask_bit_matrix(format_info.data_mask(), &mut self.bit_matrix, dimension);

        let function_pattern = version.build_function_pattern();

        let mut reading_up = true;
        let total_codewords = version.total_codewords();
        let mut result = vec![0u8; total_codewords];
        let mut result_offset = 0;
        let mut current_byte = 0i32;
        let mut bits_read = 0;
        // Columnas por parejas, de derecha a izquierda.
        let mut j = dimension - 1;
        while j > 0 {
            if j == 6 {
                // Se salta la columna entera del patrón de temporización
                // vertical; así el resto queda más limpio.
                j -= 1;
            }
            // Alternando de abajo arriba y de arriba abajo.
            for count in 0..dimension {
                let i = if reading_up {
                    dimension - 1 - count
                } else {
                    count
                };
                for col in 0..2 {
                    // Fuera los módulos fijos.
                    if !function_pattern.get(j - col, i) {
                        // Un bit.
                        bits_read += 1;
                        current_byte <<= 1;
                        if self.bit_matrix.get(j - col, i) {
                            current_byte |= 1;
                        }
                        // Con un byte entero, se guarda.
                        if bits_read == 8 {
                            // Java: result[resultOffset++], que lanzaría
                            // ArrayIndexOutOfBounds si sobraran módulos;
                            // con las versiones válidas nunca pasa.
                            result[result_offset] = current_byte as u8;
                            result_offset += 1;
                            bits_read = 0;
                            current_byte = 0;
                        }
                    }
                }
            }
            reading_up = !reading_up; // cambia de sentido
            j -= 2;
        }
        if result_offset != total_codewords {
            return Err(DecodeError::Format);
        }
        Ok(result)
    }

    /// `remask()`: vuelve a aplicar la máscara para dejar la matriz como
    /// estaba. Sin información de formato no hay máscara que aplicar.
    pub(crate) fn remask(&mut self) {
        let Some(format_info) = self.parsed_format_info else {
            return;
        };
        let dimension = self.bit_matrix.height();
        data_mask::unmask_bit_matrix(format_info.data_mask(), &mut self.bit_matrix, dimension);
    }

    /// `setMirror(mirror)`: lee versión y formato de la matriz reflejada
    /// (olvida los ya leídos).
    pub(crate) fn set_mirror(&mut self, mirror: bool) {
        self.parsed_version = None;
        self.parsed_format_info = None;
        self.mirror = mirror;
    }

    /// `mirror()`: refleja la matriz sobre la diagonal principal.
    pub(crate) fn mirror(&mut self) {
        let width = self.bit_matrix.width();
        let height = self.bit_matrix.height();
        for x in 0..width {
            for y in x + 1..height {
                if self.bit_matrix.get(x, y) != self.bit_matrix.get(y, x) {
                    self.bit_matrix.flip(y, x);
                    self.bit_matrix.flip(x, y);
                }
            }
        }
    }
}
