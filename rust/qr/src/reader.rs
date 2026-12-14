// SPDX-License-Identifier: Apache-2.0
// Port de ZXing 3.5.4 (Copyright 2007-2008 ZXing authors, Apache-2.0):
// com/google/zxing/MultiFormatReader.java, qrcode/QRCodeReader.java y
// BinaryBitmap.java.
//! El lector completo: luminancia, binarización, detección y decodificación.

use crate::DecodeError;
use crate::binarizer::{self, LuminanceSource};
use crate::decoder;
use crate::detector::Detector;

/// `new MultiFormatReader().decode(new BinaryBitmap(new
/// HybridBinarizer(source)), hints)` con `POSSIBLE_FORMATS = [QR_CODE]` y
/// `TRY_HARDER`, con `source` ya en luminancia.
///
/// Con esas pistas, `MultiFormatReader` solo tiene un lector, un
/// `QRCodeReader`, y lo llama una vez (sin `ALSO_INVERTED` no hay segunda
/// pasada con la imagen invertida). `QRCodeReader.decode` sin
/// `PURE_BARCODE`: `Detector(image.getBlackMatrix()).detect(hints)` y
/// `Decoder.decode(bits, hints)`; el texto es `getText()` (corregir los
/// puntos de una lectura reflejada no lo cambia).
///
/// `MultiFormatReader` convierte cualquier `ReaderException` del lector en
/// `NotFoundException`; aquí se conserva el motivo de `QRCodeReader`.
///
/// `luminance` tiene al menos `width * height` bytes. Sin píxeles, Java
/// lanza `IllegalArgumentException` al crear la `BitMatrix` del binarizador
/// (no es una `ReaderException`); aquí es [`DecodeError::NotFound`], igual
/// que una imagen de más de `i32::MAX` píxeles por lado o en total, que en
/// Java no se puede ni crear.
pub(crate) fn decode(width: usize, height: usize, luminance: &[u8]) -> Result<String, DecodeError> {
    let (Ok(w), Ok(h)) = (i32::try_from(width), i32::try_from(height)) else {
        return Err(DecodeError::NotFound);
    };
    if w == 0 || h == 0 || w.checked_mul(h).is_none() {
        return Err(DecodeError::NotFound);
    }
    let source = LuminanceSource::new(luminance, w, h);
    // BinaryBitmap.getBlackMatrix(): la de HybridBinarizer.
    let image = binarizer::hybrid_black_matrix(&source)?;
    // QRCodeReader.decode: detector con TRY_HARDER y decodificador.
    let bits = Detector::new(&image).detect(true)?;
    decoder::decode(bits)
}
