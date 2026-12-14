// SPDX-License-Identifier: Apache-2.0
// Port de ZXing 3.5.4 (Copyright 2007-2008 ZXing authors, Apache-2.0).
//! Codificador de códigos QR: port línea a línea del de ZXing 3.5.4.
//!
//! Para cualquier texto, [`encode`] da la misma matriz de módulos, la misma
//! versión y la misma máscara que
//! `com.google.zxing.qrcode.encoder.Encoder.encode(content, ecLevel)` sin
//! pistas (`hints == null`). Es lo que dibuja hoy la tarjeta de contacto de
//! `apps/mesh` (`Qr.java`, `QRCodeWriter` con `ERROR_CORRECTION=M` y
//! `MARGIN=2`): esas dos pistas no cambian nada en `Encoder`, solo el nivel y
//! el margen que aplica `QRCodeWriter.renderResult`.
//!
//! Archivos de origen (`com/google/zxing/…`, Apache-2.0), cada módulo cita el
//! suyo:
//!
//! - `qrcode/encoder/Encoder.java`, `MatrixUtil.java`, `MaskUtil.java`,
//!   `ByteMatrix.java`, `BlockPair.java`, `QRCode.java`;
//! - `qrcode/decoder/Version.java`, `Mode.java`, `ErrorCorrectionLevel.java`;
//! - `common/BitArray.java`;
//! - `common/reedsolomon/GenericGF.java`, `GenericGFPoly.java`,
//!   `ReedSolomonEncoder.java`;
//! - `qrcode/QRCodeWriter.java` (solo la zona de silencio).
//!
//! Solo se porta el camino sin pistas: sin ECI, sin GS1/FNC1, sin versión ni
//! máscara impuestas y sin `MinimalEncoder` (`QR_COMPACT`). El modo KANJI solo
//! se elige con la pista `CHARACTER_SET=Shift_JIS`, así que tampoco está.
//!
//! La paridad se comprueba con las pruebas de ZXing portadas a cada módulo y
//! con `tests/golden.rs`: el archivo `tests/golden/zxing-matrices.txt` lo
//! escribe este crate y lo verifica contra ZXing real en la JVM
//! `apps/mesh/src/test/java/com/neomambi/unbound/mesh/QrGoldenTest.java`.

mod bit_array;
mod byte_matrix;
mod ec_level;
mod encoder;
mod mask_util;
mod matrix_util;
mod mode;
mod qr_code;
mod reed_solomon;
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
