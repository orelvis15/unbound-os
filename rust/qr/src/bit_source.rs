// SPDX-License-Identifier: Apache-2.0
// Port de ZXing 3.5.4 (Copyright 2007 ZXing authors, Apache-2.0):
// com/google/zxing/common/BitSource.java.
//! Lectura de bits de un vector de bytes, del bit alto al bajo
//! (`BitSource`).

/// `BitSource`.
pub(crate) struct BitSource<'a> {
    bytes: &'a [u8],
    byte_offset: usize,
    bit_offset: u32,
}

/// `readBits` con `numBits` fuera de 1–32 o más bits de los que quedan:
/// Java lanza `IllegalArgumentException`, que `DecodedBitStreamParser`
/// convierte en `FormatException`.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct NotEnoughBits;

impl<'a> BitSource<'a> {
    pub(crate) fn new(bytes: &'a [u8]) -> BitSource<'a> {
        BitSource {
            bytes,
            byte_offset: 0,
            bit_offset: 0,
        }
    }

    /// `readBits(numBits)`: los siguientes `num_bits` bits como entero.
    pub(crate) fn read_bits(&mut self, mut num_bits: u32) -> Result<i32, NotEnoughBits> {
        if !(1..=32).contains(&num_bits) || num_bits as usize > self.available() {
            return Err(NotEnoughBits);
        }

        let mut result: i32 = 0;

        // Primero, lo que quede del byte actual.
        if self.bit_offset > 0 {
            let bits_left = 8 - self.bit_offset;
            let to_read = num_bits.min(bits_left);
            let bits_to_not_read = bits_left - to_read;
            let mask = (0xFF >> (8 - to_read)) << bits_to_not_read;
            result = (i32::from(self.bytes[self.byte_offset]) & mask) >> bits_to_not_read;
            num_bits -= to_read;
            self.bit_offset += to_read;
            if self.bit_offset == 8 {
                self.bit_offset = 0;
                self.byte_offset += 1;
            }
        }

        // Después, bytes enteros.
        if num_bits > 0 {
            while num_bits >= 8 {
                result = (result << 8) | i32::from(self.bytes[self.byte_offset]);
                self.byte_offset += 1;
                num_bits -= 8;
            }

            // Y al final, un trozo de byte.
            if num_bits > 0 {
                let bits_to_not_read = 8 - num_bits;
                let mask = (0xFF >> bits_to_not_read) << bits_to_not_read;
                result = (result << num_bits)
                    | ((i32::from(self.bytes[self.byte_offset]) & mask) >> bits_to_not_read);
                self.bit_offset += num_bits;
            }
        }

        Ok(result)
    }

    /// `available()`: bits que quedan.
    pub(crate) fn available(&self) -> usize {
        8 * (self.bytes.len() - self.byte_offset) - self.bit_offset as usize
    }
}

/// Port de `BitSourceTestCase`.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source() {
        let bytes = [1u8, 2, 3, 4, 5];
        let mut source = BitSource::new(&bytes);
        assert_eq!(40, source.available());
        assert_eq!(Ok(0), source.read_bits(1));
        assert_eq!(39, source.available());
        assert_eq!(Ok(0), source.read_bits(6));
        assert_eq!(33, source.available());
        assert_eq!(Ok(1), source.read_bits(1));
        assert_eq!(32, source.available());
        assert_eq!(Ok(2), source.read_bits(8));
        assert_eq!(24, source.available());
        assert_eq!(Ok(12), source.read_bits(10));
        assert_eq!(14, source.available());
        assert_eq!(Ok(16), source.read_bits(8));
        assert_eq!(6, source.available());
        assert_eq!(Ok(5), source.read_bits(6));
        assert_eq!(0, source.available());
        assert_eq!(Err(NotEnoughBits), source.read_bits(1));
    }

    #[test]
    fn bad_counts() {
        let bytes = [0xFFu8; 8];
        let mut source = BitSource::new(&bytes);
        assert_eq!(Err(NotEnoughBits), source.read_bits(0));
        assert_eq!(Err(NotEnoughBits), source.read_bits(33));
        assert_eq!(Ok(-1), source.read_bits(32));
    }
}
