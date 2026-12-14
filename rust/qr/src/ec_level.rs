// SPDX-License-Identifier: Apache-2.0
// Port de ZXing 3.5.4 (Copyright 2007 ZXing authors, Apache-2.0):
// com/google/zxing/qrcode/decoder/ErrorCorrectionLevel.java.
//! Niveles de corrección de errores (`ErrorCorrectionLevel`).

use std::fmt;

/// Nivel de corrección de errores (ISO 18004:2006, 6.5.1). El orden de las
/// variantes es el `ordinal()` del enum de Java, que indexa los bloques de
/// corrección de cada versión.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EcLevel {
    /// L, ~7 % de corrección.
    L,
    /// M, ~15 % de corrección.
    M,
    /// Q, ~25 % de corrección.
    Q,
    /// H, ~30 % de corrección.
    H,
}

impl EcLevel {
    /// Los cuatro niveles en el orden de Java (`values()`).
    pub const ALL: [EcLevel; 4] = [EcLevel::L, EcLevel::M, EcLevel::Q, EcLevel::H];

    /// Los dos bits del nivel en la información de formato (`getBits()`).
    pub fn bits(self) -> u32 {
        match self {
            EcLevel::L => 0x01,
            EcLevel::M => 0x00,
            EcLevel::Q => 0x03,
            EcLevel::H => 0x02,
        }
    }

    /// `forBits(bits)`: el nivel que indican los dos bits de la información
    /// de formato (`FOR_BITS = {M, L, H, Q}`). Java lanza
    /// `IllegalArgumentException` fuera de 0–3; aquí es `None`.
    pub(crate) fn for_bits(bits: i32) -> Option<EcLevel> {
        const FOR_BITS: [EcLevel; 4] = [EcLevel::M, EcLevel::L, EcLevel::H, EcLevel::Q];
        usize::try_from(bits)
            .ok()
            .and_then(|i| FOR_BITS.get(i).copied())
    }

    /// `ordinal()` del enum de Java.
    pub(crate) fn ordinal(self) -> usize {
        match self {
            EcLevel::L => 0,
            EcLevel::M => 1,
            EcLevel::Q => 2,
            EcLevel::H => 3,
        }
    }

    /// Nombre de la constante en Java (`name()`): `"L"`, `"M"`, `"Q"` o `"H"`.
    pub fn name(self) -> &'static str {
        match self {
            EcLevel::L => "L",
            EcLevel::M => "M",
            EcLevel::Q => "Q",
            EcLevel::H => "H",
        }
    }
}

impl fmt::Display for EcLevel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bits_and_ordinal() {
        // FOR_BITS = {M, L, H, Q} en ErrorCorrectionLevel.java.
        let for_bits = [EcLevel::M, EcLevel::L, EcLevel::H, EcLevel::Q];
        for (bits, level) in for_bits.iter().enumerate() {
            assert_eq!(level.bits() as usize, bits);
        }
        for (i, level) in EcLevel::ALL.iter().enumerate() {
            assert_eq!(level.ordinal(), i);
        }
    }

    // ErrorCorrectionLevelTestCase.testForBits y testBadECLevel.
    #[test]
    fn for_bits() {
        assert_eq!(Some(EcLevel::M), EcLevel::for_bits(0));
        assert_eq!(Some(EcLevel::L), EcLevel::for_bits(1));
        assert_eq!(Some(EcLevel::H), EcLevel::for_bits(2));
        assert_eq!(Some(EcLevel::Q), EcLevel::for_bits(3));
        assert_eq!(None, EcLevel::for_bits(4));
        assert_eq!(None, EcLevel::for_bits(-1));
        for level in EcLevel::ALL {
            assert_eq!(Some(level), EcLevel::for_bits(level.bits() as i32));
        }
    }
}
