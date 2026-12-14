// SPDX-License-Identifier: Apache-2.0
// Port de ZXing 3.5.4 (Copyright 2007 ZXing authors, Apache-2.0):
// com/google/zxing/common/BitArray.java.
//! Vector de bits ampliable (`BitArray`), con lo que usa el codificador QR.

use std::fmt;

/// `BitArray`: el bit `i` es el bit `i & 31` de la palabra `i / 32`.
///
/// Java reserva con un factor de carga de 0,75; aquí se reserva lo justo.
/// No cambia nada observable: los bits por encima de `size` valen siempre 0.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct BitArray {
    bits: Vec<u32>,
    size: usize,
}

impl BitArray {
    pub(crate) fn new() -> BitArray {
        BitArray::default()
    }

    pub(crate) fn size(&self) -> usize {
        self.size
    }

    /// `getSizeInBytes()`: `(size + 7) / 8`.
    pub(crate) fn size_in_bytes(&self) -> usize {
        self.size.div_ceil(8)
    }

    fn ensure_capacity(&mut self, new_size: usize) {
        let words = new_size.div_ceil(32);
        if words > self.bits.len() {
            self.bits.resize(words, 0);
        }
    }

    /// `get(i)`: si el bit `i` está a 1.
    pub(crate) fn get(&self, i: usize) -> bool {
        (self.bits[i / 32] & (1 << (i & 0x1F))) != 0
    }

    pub(crate) fn append_bit(&mut self, bit: bool) {
        self.ensure_capacity(self.size + 1);
        if bit {
            self.bits[self.size / 32] |= 1 << (self.size & 0x1F);
        }
        self.size += 1;
    }

    /// `appendBits(value, numBits)`: añade los `num_bits` bits bajos de
    /// `value`, del más significativo al menos. Añadir 6 bits de `0x1E` añade
    /// 0, 1, 1, 1, 1, 0.
    pub(crate) fn append_bits(&mut self, value: u32, num_bits: u32) {
        assert!(num_bits <= 32, "Num bits must be between 0 and 32");
        let mut next_size = self.size;
        self.ensure_capacity(next_size + num_bits as usize);
        for num_bits_left in (0..num_bits).rev() {
            if (value & (1 << num_bits_left)) != 0 {
                self.bits[next_size / 32] |= 1 << (next_size & 0x1F);
            }
            next_size += 1;
        }
        self.size = next_size;
    }

    pub(crate) fn append_bit_array(&mut self, other: &BitArray) {
        let other_size = other.size;
        self.ensure_capacity(self.size + other_size);
        for i in 0..other_size {
            self.append_bit(other.get(i));
        }
    }

    /// `xor(other)`. Java lanza `IllegalArgumentException` si los tamaños no
    /// coinciden; aquí es un pánico.
    pub(crate) fn xor(&mut self, other: &BitArray) {
        assert_eq!(self.size, other.size, "Sizes don't match");
        for (word, other_word) in self.bits.iter_mut().zip(&other.bits) {
            // La última palabra puede estar incompleta: 0 XOR 0 == 0.
            *word ^= other_word;
        }
    }

    /// `toBytes(bitOffset, array, offset, numBytes)`: escribe `num_bytes`
    /// bytes desde el bit `bit_offset`, el primer bit en el bit alto.
    pub(crate) fn to_bytes(
        &self,
        mut bit_offset: usize,
        array: &mut [u8],
        offset: usize,
        num_bytes: usize,
    ) {
        for i in 0..num_bytes {
            let mut the_byte = 0u8;
            for j in 0..8 {
                if self.get(bit_offset) {
                    the_byte |= 1 << (7 - j);
                }
                bit_offset += 1;
            }
            array[offset + i] = the_byte;
        }
    }
}

/// `toString()`: un espacio cada 8 bits, `X` para 1 y `.` para 0.
impl fmt::Display for BitArray {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut result = String::with_capacity(self.size + (self.size / 8) + 1);
        for i in 0..self.size {
            if (i & 0x07) == 0 {
                result.push(' ');
            }
            result.push(if self.get(i) { 'X' } else { '.' });
        }
        f.write_str(&result)
    }
}

/// Port de `BitVectorTestCase` (qrcode/encoder), que prueba `BitArray`.
#[cfg(test)]
mod tests {
    use super::*;

    fn get_unsigned_int(v: &BitArray) -> u64 {
        let mut result = 0u64;
        let offset = 0;
        for i in 0..32 {
            if offset + i < v.bits.len() * 32 && v.get(offset + i) {
                result |= 1u64 << (31 - i);
            }
        }
        result
    }

    #[test]
    fn append_bit() {
        let mut v = BitArray::new();
        assert_eq!(0, v.size_in_bytes());
        let steps: [(bool, u64); 10] = [
            (true, 0x80000000),
            (false, 0x80000000),
            (true, 0xa0000000),
            (false, 0xa0000000),
            (true, 0xa8000000),
            (false, 0xa8000000),
            (true, 0xaa000000),
            (false, 0xaa000000),
            (true, 0xaa800000),
            (false, 0xaa800000),
        ];
        for (i, (bit, expected)) in steps.into_iter().enumerate() {
            v.append_bit(bit);
            assert_eq!(i + 1, v.size());
            assert_eq!(expected, get_unsigned_int(&v));
        }
    }

    #[test]
    fn append_bits() {
        let mut v = BitArray::new();
        v.append_bits(0x1, 1);
        assert_eq!(1, v.size());
        assert_eq!(0x80000000, get_unsigned_int(&v));
        let mut v = BitArray::new();
        v.append_bits(0xff, 8);
        assert_eq!(8, v.size());
        assert_eq!(0xff000000, get_unsigned_int(&v));
        let mut v = BitArray::new();
        v.append_bits(0xff7, 12);
        assert_eq!(12, v.size());
        assert_eq!(0xff700000, get_unsigned_int(&v));
    }

    #[test]
    fn num_bytes() {
        let mut v = BitArray::new();
        assert_eq!(0, v.size_in_bytes());
        v.append_bit(false);
        // Con 1 bit ya se ocupa 1 byte.
        assert_eq!(1, v.size_in_bytes());
        v.append_bits(0, 7);
        assert_eq!(1, v.size_in_bytes());
        v.append_bits(0, 8);
        assert_eq!(2, v.size_in_bytes());
        v.append_bits(0, 1);
        // 17 bits: 3 bytes.
        assert_eq!(3, v.size_in_bytes());
    }

    #[test]
    fn append_bit_vector() {
        let mut v1 = BitArray::new();
        v1.append_bits(0xbe, 8);
        let mut v2 = BitArray::new();
        v2.append_bits(0xef, 8);
        v1.append_bit_array(&v2);
        // beef = 1011 1110 1110 1111
        assert_eq!(" X.XXXXX. XXX.XXXX", v1.to_string());
    }

    #[test]
    fn xor() {
        let mut v1 = BitArray::new();
        v1.append_bits(0x5555aaaa, 32);
        let mut v2 = BitArray::new();
        v2.append_bits(0xaaaa5555, 32);
        v1.xor(&v2);
        assert_eq!(0xffffffff, get_unsigned_int(&v1));
    }

    #[test]
    fn xor2() {
        let mut v1 = BitArray::new();
        v1.append_bits(0x2a, 7); // 010 1010
        let mut v2 = BitArray::new();
        v2.append_bits(0x55, 7); // 101 0101
        v1.xor(&v2);
        assert_eq!(0xfe000000, get_unsigned_int(&v1)); // 1111 1110
    }

    #[test]
    fn at() {
        let mut v = BitArray::new();
        v.append_bits(0xdead, 16); // 1101 1110 1010 1101
        let expected = [
            true, true, false, true, true, true, true, false, true, false, true, false, true, true,
            false, true,
        ];
        for (i, bit) in expected.into_iter().enumerate() {
            assert_eq!(bit, v.get(i), "bit {i}");
        }
    }

    #[test]
    fn to_string() {
        let mut v = BitArray::new();
        v.append_bits(0xdead, 16); // 1101 1110 1010 1101
        assert_eq!(" XX.XXXX. X.X.XX.X", v.to_string());
    }

    #[test]
    fn to_bytes() {
        let mut v = BitArray::new();
        v.append_bits(0xdead, 16);
        v.append_bits(0b101, 3);
        let mut out = [0u8; 4];
        v.to_bytes(0, &mut out, 1, 3);
        assert_eq!([0, 0xde, 0xad, 0xa0], out);
    }
}
