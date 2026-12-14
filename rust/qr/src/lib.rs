// SPDX-License-Identifier: Apache-2.0
// Port de ZXing 3.5.4 (Copyright 2007-2008 ZXing authors, Apache-2.0).
//! Códigos QR: port línea a línea del codificador y del lector de ZXing 3.5.4.
//!
//! # Codificador
//!
//! Para cualquier texto, [`encode`] da la misma matriz de módulos, la misma
//! versión y la misma máscara que
//! `com.google.zxing.qrcode.encoder.Encoder.encode(content, ecLevel)` sin
//! pistas (`hints == null`). Es lo que dibuja hoy la tarjeta de contacto de
//! `apps/mesh` (`Qr.java`, `QRCodeWriter` con `ERROR_CORRECTION=M` y
//! `MARGIN=2`): esas dos pistas no cambian nada en `Encoder`, solo el nivel y
//! el margen que aplica `QRCodeWriter.renderResult`.
//!
//! Solo se porta el camino sin pistas: sin ECI, sin GS1/FNC1, sin versión ni
//! máscara impuestas y sin `MinimalEncoder` (`QR_COMPACT`). El modo KANJI solo
//! se elige con la pista `CHARACTER_SET=Shift_JIS`, así que tampoco está.
//!
//! # Lector
//!
//! [`decode_argb`] y [`decode_luminance`] dan el mismo texto (o el mismo
//! fallo) que el lector de `apps/mesh` (`Qr.java`):
//!
//! ```java
//! hints.put(DecodeHintType.POSSIBLE_FORMATS, List.of(BarcodeFormat.QR_CODE));
//! hints.put(DecodeHintType.TRY_HARDER, Boolean.TRUE);
//! Result r = new MultiFormatReader().decode(new BinaryBitmap(new HybridBinarizer(
//!     new RGBLuminanceSource(w, h, px))), hints);
//! return r.getText();
//! ```
//!
//! Es decir: luminancia `(r + 2g + b) / 4`, `HybridBinarizer` (con
//! `GlobalHistogramBinarizer` en imágenes de menos de 40 píxeles de lado),
//! `Detector` con `TRY_HARDER` (patrones de búsqueda, de alineación,
//! transformación de perspectiva y muestreo), `Decoder` (lectura normal y,
//! si falla, reflejada; formato, máscara, bloques, Reed-Solomon) y
//! `DecodedBitStreamParser` (numérico, alfanumérico con FNC1, bytes, kanji,
//! hanzi, ECI y anexión estructurada). Las cuentas en coma flotante son en
//! `f32` como el `float` de Java, en el mismo orden, con los mismos
//! truncamientos y redondeos, y los recorridos de la imagen son los mismos,
//! así que se detectan las mismas regiones.
//!
//! El texto de los segmentos de bytes se decodifica como
//! `new String(bytes, charset)` de la JVM de referencia (OpenJDK 25): sin
//! ECI, con el juego que adivine `StringUtils.guessCharset` (UTF-16 con BOM,
//! UTF-8, Shift_JIS o ISO-8859-1, y si no, el de la plataforma, UTF-8); con
//! ECI, el de `CharacterSetECI` (todos los que tiene la JVM, también los de
//! dos bytes y GB18030, con tablas sacadas de la JVM en `src/charset/`). Ver
//! [`DecodeError`] y la documentación de [`decode_argb`] para las
//! diferencias conocidas.
//!
//! # Origen
//!
//! Archivos de origen (`com/google/zxing/…`, Apache-2.0); cada módulo cita el
//! suyo y el `NOTICE` del crate los enumera todos:
//!
//! - codificador: `qrcode/encoder/Encoder.java`, `MatrixUtil.java`,
//!   `MaskUtil.java`, `ByteMatrix.java`, `BlockPair.java`, `QRCode.java`,
//!   `qrcode/QRCodeWriter.java` (solo la zona de silencio);
//! - lector: `MultiFormatReader.java`, `BinaryBitmap.java`,
//!   `RGBLuminanceSource.java`, `ResultPoint.java`,
//!   `common/HybridBinarizer.java`, `GlobalHistogramBinarizer.java`,
//!   `BitMatrix.java`, `BitSource.java`, `PerspectiveTransform.java`,
//!   `GridSampler.java`, `DefaultGridSampler.java`, `StringUtils.java`,
//!   `CharacterSetECI.java`, `common/detector/MathUtils.java`,
//!   `qrcode/QRCodeReader.java`, `qrcode/detector/*` y `qrcode/decoder/*`;
//! - comunes: `qrcode/decoder/Version.java`, `Mode.java`,
//!   `ErrorCorrectionLevel.java`, `common/BitArray.java`,
//!   `common/reedsolomon/*`.
//!
//! La paridad se comprueba con las pruebas de ZXing portadas a cada módulo,
//! con `tests/golden.rs` (el archivo `tests/golden/zxing-matrices.txt` lo
//! escribe este crate y lo verifica contra ZXing real en la JVM
//! `apps/mesh/src/test/java/com/neomambi/unbound/mesh/QrGoldenTest.java`) y
//! con `tests/decode_golden.rs` (imágenes de ZXing y sintéticas leídas por
//! ZXing en la JVM con `tools/QrDecodeGolden.java`).

mod alignment_pattern_finder;
mod binarizer;
mod bit_array;
mod bit_matrix;
mod bit_matrix_parser;
mod bit_source;
mod byte_matrix;
mod character_set_eci;
mod charset;
mod data_block;
mod data_mask;
mod decoded_bit_stream_parser;
mod decoder;
mod detector;
mod ec_level;
mod encoder;
mod finder_pattern_finder;
mod format_information;
mod gb18030;
mod grid_sampler;
mod mask_util;
mod math_utils;
mod matrix_util;
mod mode;
mod perspective_transform;
mod qr_code;
mod reader;
mod reed_solomon;
mod result_point;
mod string_utils;
mod version;

use std::fmt;

pub use ec_level::EcLevel;
pub use mode::Mode;
pub use qr_code::QrCode;

/// Fallo al codificar: la `WriterException` del original.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// El contenido no cabe ni en la versión 40 con ese nivel de corrección
    /// (`WriterException("Data too big")` de `Encoder.chooseVersion`).
    DataTooBig,
    /// Cualquier otra `WriterException` del original, con su mensaje. Son
    /// comprobaciones internas que no se disparan con el camino sin pistas.
    Writer(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::DataTooBig => f.write_str("Data too big"),
            Error::Writer(msg) => f.write_str(msg),
        }
    }
}

impl std::error::Error for Error {}

/// Codifica `content` con el nivel `ec`, como
/// `Encoder.encode(content, ecLevel)` de ZXing 3.5.4 sin pistas.
///
/// El texto va en modo numérico, alfanumérico o de bytes (el primero que
/// admita todos los caracteres, sin mezclar segmentos). En modo de bytes se
/// usa ISO-8859-1 como `String.getBytes(ISO_8859_1)` en la JVM: lo que no
/// cabe en Latin-1 pasa a `?`, uno por carácter Unicode (también los que en
/// UTF-16 ocupan dos unidades, como un emoji).
///
/// Devuelve [`Error::DataTooBig`] si no cabe en ninguna versión.
pub fn encode(content: &str, ec: EcLevel) -> Result<QrCode, Error> {
    encoder::encode(content, ec)
}

/// Fallo al leer un código QR: la `ReaderException` de `QRCodeReader`.
///
/// En `apps/mesh` el lector es `MultiFormatReader`, que convierte cualquier
/// `ReaderException` en `NotFoundException`: para reproducir solo si hubo
/// texto o no, basta con `is_err()`. Aquí se conserva el motivo original.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DecodeError {
    /// `NotFoundException`: no hay tres patrones de búsqueda que encajen, la
    /// geometría no da un símbolo o el muestreo se sale de la imagen.
    NotFound,
    /// `ChecksumException`: hay más errores de los que corrige Reed-Solomon.
    Checksum,
    /// `FormatException`: formato o versión ilegibles, dimensión imposible o
    /// flujo de bits mal formado (modo desconocido, faltan bits, ECI sin
    /// juego de caracteres…).
    Format,
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            DecodeError::NotFound => "NotFoundException",
            DecodeError::Checksum => "ChecksumException",
            DecodeError::Format => "FormatException",
        })
    }
}

impl std::error::Error for DecodeError {}

/// Lee un código QR de una imagen ARGB, como el lector de `apps/mesh`:
/// `MultiFormatReader` con `POSSIBLE_FORMATS = [QR_CODE]` y `TRY_HARDER`
/// sobre `HybridBinarizer(RGBLuminanceSource(width, height, argb))`.
///
/// `argb` son los píxeles por filas como los da `Bitmap.getPixels` de
/// Android o `BufferedImage.getRGB` (`0xAARRGGBB`); la luminancia es
/// `(r + 2g + b) / 4` y el alfa no cuenta. Devuelve `Result.getText()`.
///
/// # Pánicos
///
/// Si `argb` tiene menos de `width * height` píxeles (en Java,
/// `ArrayIndexOutOfBoundsException`).
///
/// # Diferencias conocidas
///
/// - Una imagen sin píxeles es [`DecodeError::NotFound`]; en Java es una
///   `IllegalArgumentException` que `Qr.java` también trata como "sin
///   resultado".
/// - El texto de los segmentos de bytes es el de OpenJDK 25. En Android,
///   `new String(bytes, charset)` lo hace ICU: puede variar en las
///   secuencias UTF-8 mal formadas (cuántos U+FFFD salen), en algunos
///   caracteres de Shift_JIS, Big5, EUC-KR y GB18030 (ICU usa otras tablas)
///   y en los ECI 12 (ISO-8859-10) y 16 (ISO-8859-14), que Android admite y
///   OpenJDK no (aquí son [`DecodeError::Format`], como en OpenJDK).
pub fn decode_argb(width: usize, height: usize, argb: &[u32]) -> Result<String, DecodeError> {
    let pixels = width.saturating_mul(height);
    assert!(argb.len() >= pixels, "faltan píxeles");
    let luminance = binarizer::argb_to_luminance(&argb[..pixels]);
    reader::decode(width, height, &luminance)
}

/// Como [`decode_argb`], con cada píxel en 4 bytes little-endian: lo que
/// llega de `Bitmap.getPixels` por JNI sin pasar por un `Vec<u32>`, para no
/// duplicar la imagen en memoria.
///
/// # Pánicos
///
/// Si `argb` tiene menos de `4 * width * height` bytes.
pub fn decode_argb_le(width: usize, height: usize, argb: &[u8]) -> Result<String, DecodeError> {
    let bytes = width.saturating_mul(height).saturating_mul(4);
    assert!(argb.len() >= bytes, "faltan píxeles");
    let luminance = binarizer::argb_le_to_luminance(&argb[..bytes]);
    reader::decode(width, height, &luminance)
}

/// Como [`decode_argb`], con la luminancia ya calculada (un byte por píxel,
/// por filas; lo que da `RGBLuminanceSource` o un `PlanarYUVLuminanceSource`
/// sin recorte).
///
/// # Pánicos
///
/// Si `luminance` tiene menos de `width * height` bytes.
pub fn decode_luminance(
    width: usize,
    height: usize,
    luminance: &[u8],
) -> Result<String, DecodeError> {
    assert!(
        luminance.len() >= width.saturating_mul(height),
        "faltan píxeles"
    );
    reader::decode(width, height, luminance)
}
