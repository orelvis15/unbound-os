// SPDX-License-Identifier: Apache-2.0
// Port de ZXing 3.5.4 (Copyright 2008 ZXing authors, Apache-2.0):
// com/google/zxing/qrcode/encoder/QRCode.java y la zona de silencio de
// com/google/zxing/qrcode/QRCodeWriter.java.
//! El código ya construido (`QRCode`).

use crate::byte_matrix::ByteMatrix;
use crate::ec_level::EcLevel;
use crate::mode::Mode;

/// Un código QR codificado: versión, máscara, nivel, modo y la matriz de
/// módulos, sin zona de silencio.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct QrCode {
    version: u8,
    mask: u8,
    ec: EcLevel,
    mode: Mode,
    size: usize,
    /// Por filas: `modules[y * size + x]`, `true` si es oscuro.
    modules: Vec<bool>,
}

impl QrCode {
    /// A partir de la matriz final de `MatrixUtil.buildMatrix`, donde ya no
    /// quedan celdas vacías. Oscuro es la celda a 1, como en
    /// `QRCodeWriter.renderResult` (`input.get(x, y) == 1`).
    pub(crate) fn new(
        mode: Mode,
        ec: EcLevel,
        version: u8,
        mask: u8,
        matrix: &ByteMatrix,
    ) -> QrCode {
        let size = matrix.width();
        debug_assert_eq!(size, matrix.height());
        let mut modules = Vec::with_capacity(size * size);
        for y in 0..size {
            modules.extend(matrix.row(y).iter().map(|&cell| cell == 1));
        }
        QrCode {
            version,
            mask,
            ec,
            mode,
            size,
            modules,
        }
    }

    /// Versión, de 1 a 40.
    pub fn version(&self) -> u8 {
        self.version
    }

    /// Máscara elegida, de 0 a 7 (`getMaskPattern()`).
    pub fn mask(&self) -> u8 {
        self.mask
    }

    /// Nivel de corrección de errores.
    pub fn ec_level(&self) -> EcLevel {
        self.ec
    }

    /// Modo con el que se codificaron los datos.
    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// Lado en módulos, sin zona de silencio: `17 + 4 * version`.
    pub fn size(&self) -> usize {
        self.size
    }

    /// Si el módulo de la columna `x` y la fila `y` es oscuro. Fuera de la
    /// matriz no hay módulos: devuelve `false` (claro).
    pub fn dark(&self, x: usize, y: usize) -> bool {
        x < self.size && y < self.size && self.modules[y * self.size + x]
    }

    /// Lado con una zona de silencio de `margin` módulos por cada lado: el
    /// `qrWidth = inputWidth + quietZone * 2` de `QRCodeWriter.renderResult`
    /// (`MARGIN` es `quietZone`; por defecto, 4).
    ///
    /// `renderResult` solo usa este lado para elegir el factor de escala
    /// (`min(outputWidth / qrWidth, outputHeight / qrHeight)`); después centra
    /// la matriz sin margen en la salida, con
    /// `(outputWidth - inputWidth * multiple) / 2` píxeles a la izquierda.
    /// Escalar y centrar es cosa de quien dibuja.
    pub fn size_with_margin(&self, margin: usize) -> usize {
        self.size + 2 * margin
    }

    /// Como [`QrCode::dark`] con una zona de silencio de `margin` módulos
    /// alrededor: (`x`, `y`) van de 0 a `size_with_margin(margin)` y la zona
    /// de silencio (y lo que queda fuera) es clara.
    pub fn dark_with_margin(&self, margin: usize, x: usize, y: usize) -> bool {
        match (x.checked_sub(margin), y.checked_sub(margin)) {
            (Some(x), Some(y)) => self.dark(x, y),
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{EcLevel, encode};

    #[test]
    fn margin() {
        let qr_code = encode("ABCDEF", EcLevel::H).unwrap();
        assert_eq!(21, qr_code.size());
        assert_eq!(25, qr_code.size_with_margin(2));
        assert_eq!(29, qr_code.size_with_margin(4));
        // Esquina del patrón de posición superior izquierdo.
        assert!(qr_code.dark(0, 0));
        assert!(!qr_code.dark_with_margin(2, 0, 0));
        assert!(!qr_code.dark_with_margin(2, 1, 2));
        assert!(qr_code.dark_with_margin(2, 2, 2));
        for y in 0..qr_code.size() {
            for x in 0..qr_code.size() {
                assert_eq!(
                    qr_code.dark(x, y),
                    qr_code.dark_with_margin(2, x + 2, y + 2)
                );
                assert_eq!(qr_code.dark(x, y), qr_code.dark_with_margin(0, x, y));
            }
        }
        // Zona de silencio de abajo a la derecha y fuera de todo.
        assert!(!qr_code.dark_with_margin(2, 23, 23));
        assert!(!qr_code.dark_with_margin(2, 24, 2));
        assert!(!qr_code.dark_with_margin(2, 100, 100));
        assert!(!qr_code.dark(21, 0));
        assert!(!qr_code.dark(0, 21));
    }
}
