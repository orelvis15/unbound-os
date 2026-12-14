// SPDX-License-Identifier: Apache-2.0
// Port de ZXing 3.5.4 (Copyright 2007-2008 ZXing authors, Apache-2.0):
// com/google/zxing/common/reedsolomon/GenericGF.java, GenericGFPoly.java y
// ReedSolomonEncoder.java.
//! Codificación Reed-Solomon sobre GF(256), solo la parte del codificador.
//!
//! Java comprueba en cada operación de polinomios que los dos sean del mismo
//! cuerpo; aquí solo existe `QR_CODE_FIELD_256` y la comprobación sobra.

use std::sync::OnceLock;

/// Un cuerpo de Galois GF(size) con un polinomio primitivo (`GenericGF`).
#[derive(Debug)]
pub(crate) struct GenericGF {
    exp_table: Vec<i32>,
    log_table: Vec<i32>,
    size: i32,
    generator_base: i32,
}

impl GenericGF {
    /// `primitive`: polinomio irreducible, el bit bajo es el término
    /// constante. `b`: base del generador, `(x + a^b)(x + a^(b+1))…`; en QR es 0.
    pub(crate) fn new(primitive: i32, size: i32, b: i32) -> GenericGF {
        let mut exp_table = vec![0; size as usize];
        let mut log_table = vec![0; size as usize];
        let mut x = 1;
        for entry in exp_table.iter_mut() {
            *entry = x;
            x *= 2; // 2 (el polinomio x) es un elemento primitivo
            if x >= size {
                x ^= primitive;
                x &= size - 1;
            }
        }
        for i in 0..size - 1 {
            log_table[exp_table[i as usize] as usize] = i;
        }
        // log_table[0] == 0, pero no se usa nunca.
        GenericGF {
            exp_table,
            log_table,
            size,
            generator_base: b,
        }
    }

    /// `GenericGF.QR_CODE_FIELD_256`: x^8 + x^4 + x^3 + x^2 + 1, base 0.
    pub(crate) fn qr_code_field_256() -> &'static GenericGF {
        static FIELD: OnceLock<GenericGF> = OnceLock::new();
        FIELD.get_or_init(|| GenericGF::new(0b1_0001_1101, 256, 0))
    }

    fn zero(&self) -> GenericGFPoly<'_> {
        GenericGFPoly::new(self, vec![0])
    }

    /// `buildMonomial`: `coefficient * x^degree`.
    fn build_monomial(&self, degree: usize, coefficient: i32) -> GenericGFPoly<'_> {
        if coefficient == 0 {
            return self.zero();
        }
        let mut coefficients = vec![0; degree + 1];
        coefficients[0] = coefficient;
        GenericGFPoly::new(self, coefficients)
    }

    /// Suma y resta, que en GF(size) son lo mismo.
    fn add_or_subtract(a: i32, b: i32) -> i32 {
        a ^ b
    }

    /// 2 elevado a `a` en GF(size).
    fn exp(&self, a: i32) -> i32 {
        self.exp_table[a as usize]
    }

    /// Inverso multiplicativo de `a`. Java lanza `ArithmeticException` con 0.
    fn inverse(&self, a: i32) -> i32 {
        assert!(a != 0, "inverso de 0");
        self.exp_table[(self.size - self.log_table[a as usize] - 1) as usize]
    }

    /// Producto de `a` y `b` en GF(size).
    fn multiply(&self, a: i32, b: i32) -> i32 {
        if a == 0 || b == 0 {
            return 0;
        }
        self.exp_table
            [((self.log_table[a as usize] + self.log_table[b as usize]) % (self.size - 1)) as usize]
    }

    fn generator_base(&self) -> i32 {
        self.generator_base
    }
}

/// Polinomio con coeficientes en un `GenericGF`, del término de mayor grado
/// al de menor (`GenericGFPoly`). Inmutable.
#[derive(Clone, Debug)]
pub(crate) struct GenericGFPoly<'a> {
    field: &'a GenericGF,
    coefficients: Vec<i32>,
}

impl<'a> GenericGFPoly<'a> {
    /// Quita los ceros iniciales salvo en el polinomio constante 0. Java
    /// lanza `IllegalArgumentException` con `coefficients` vacío.
    fn new(field: &'a GenericGF, coefficients: Vec<i32>) -> GenericGFPoly<'a> {
        assert!(!coefficients.is_empty(), "coeficientes vacíos");
        let coefficients_length = coefficients.len();
        if coefficients_length > 1 && coefficients[0] == 0 {
            // El término de mayor grado no puede ser 0, salvo en el polinomio "0".
            let mut first_non_zero = 1;
            while first_non_zero < coefficients_length && coefficients[first_non_zero] == 0 {
                first_non_zero += 1;
            }
            if first_non_zero == coefficients_length {
                GenericGFPoly {
                    field,
                    coefficients: vec![0],
                }
            } else {
                GenericGFPoly {
                    field,
                    coefficients: coefficients[first_non_zero..].to_vec(),
                }
            }
        } else {
            GenericGFPoly {
                field,
                coefficients,
            }
        }
    }

    fn coefficients(&self) -> &[i32] {
        &self.coefficients
    }

    /// `getDegree()`.
    fn degree(&self) -> usize {
        self.coefficients.len() - 1
    }

    /// Si es el polinomio "0".
    fn is_zero(&self) -> bool {
        self.coefficients[0] == 0
    }

    /// Coeficiente del término `x^degree`.
    fn coefficient(&self, degree: usize) -> i32 {
        self.coefficients[self.coefficients.len() - 1 - degree]
    }

    fn add_or_subtract(&self, other: &GenericGFPoly<'a>) -> GenericGFPoly<'a> {
        if self.is_zero() {
            return other.clone();
        }
        if other.is_zero() {
            return self.clone();
        }

        let mut smaller_coefficients = &self.coefficients;
        let mut larger_coefficients = &other.coefficients;
        if smaller_coefficients.len() > larger_coefficients.len() {
            std::mem::swap(&mut smaller_coefficients, &mut larger_coefficients);
        }
        let mut sum_diff = vec![0; larger_coefficients.len()];
        let length_diff = larger_coefficients.len() - smaller_coefficients.len();
        // Los términos altos que solo tiene el polinomio de mayor grado.
        sum_diff[..length_diff].copy_from_slice(&larger_coefficients[..length_diff]);

        for i in length_diff..larger_coefficients.len() {
            sum_diff[i] = GenericGF::add_or_subtract(
                smaller_coefficients[i - length_diff],
                larger_coefficients[i],
            );
        }

        GenericGFPoly::new(self.field, sum_diff)
    }

    fn multiply(&self, other: &GenericGFPoly<'a>) -> GenericGFPoly<'a> {
        if self.is_zero() || other.is_zero() {
            return self.field.zero();
        }
        let a_coefficients = &self.coefficients;
        let a_length = a_coefficients.len();
        let b_coefficients = &other.coefficients;
        let b_length = b_coefficients.len();
        let mut product = vec![0; a_length + b_length - 1];
        for i in 0..a_length {
            let a_coeff = a_coefficients[i];
            for j in 0..b_length {
                product[i + j] = GenericGF::add_or_subtract(
                    product[i + j],
                    self.field.multiply(a_coeff, b_coefficients[j]),
                );
            }
        }
        GenericGFPoly::new(self.field, product)
    }

    fn multiply_by_monomial(&self, degree: usize, coefficient: i32) -> GenericGFPoly<'a> {
        if coefficient == 0 {
            return self.field.zero();
        }
        let size = self.coefficients.len();
        let mut product = vec![0; size + degree];
        for i in 0..size {
            product[i] = self.field.multiply(self.coefficients[i], coefficient);
        }
        GenericGFPoly::new(self.field, product)
    }

    /// `divide(other)`: `[cociente, resto]`. Java lanza
    /// `IllegalArgumentException` al dividir por 0.
    fn divide(&self, other: &GenericGFPoly<'a>) -> (GenericGFPoly<'a>, GenericGFPoly<'a>) {
        assert!(!other.is_zero(), "Divide by 0");

        let mut quotient = self.field.zero();
        let mut remainder = self.clone();

        let denominator_leading_term = other.coefficient(other.degree());
        let inverse_denominator_leading_term = self.field.inverse(denominator_leading_term);

        while remainder.degree() >= other.degree() && !remainder.is_zero() {
            let degree_difference = remainder.degree() - other.degree();
            let scale = self.field.multiply(
                remainder.coefficient(remainder.degree()),
                inverse_denominator_leading_term,
            );
            let term = other.multiply_by_monomial(degree_difference, scale);
            let iteration_quotient = self.field.build_monomial(degree_difference, scale);
            quotient = quotient.add_or_subtract(&iteration_quotient);
            remainder = remainder.add_or_subtract(&term);
        }

        (quotient, remainder)
    }
}

/// `ReedSolomonEncoder`: guarda los generadores ya construidos.
pub(crate) struct ReedSolomonEncoder<'a> {
    field: &'a GenericGF,
    cached_generators: Vec<GenericGFPoly<'a>>,
}

impl<'a> ReedSolomonEncoder<'a> {
    pub(crate) fn new(field: &'a GenericGF) -> ReedSolomonEncoder<'a> {
        ReedSolomonEncoder {
            field,
            cached_generators: vec![GenericGFPoly::new(field, vec![1])],
        }
    }

    fn build_generator(&mut self, degree: usize) -> &GenericGFPoly<'a> {
        if degree >= self.cached_generators.len() {
            let mut last_generator =
                self.cached_generators[self.cached_generators.len() - 1].clone();
            for d in self.cached_generators.len()..=degree {
                let next_generator = last_generator.multiply(&GenericGFPoly::new(
                    self.field,
                    vec![
                        1,
                        self.field.exp(d as i32 - 1 + self.field.generator_base()),
                    ],
                ));
                self.cached_generators.push(next_generator.clone());
                last_generator = next_generator;
            }
        }
        &self.cached_generators[degree]
    }

    /// `encode(toEncode, ecBytes)`: los primeros `len - ec_bytes` valores son
    /// los datos; escribe las `ec_bytes` palabras de corrección detrás. Java
    /// lanza `IllegalArgumentException` sin palabras de corrección o sin datos.
    pub(crate) fn encode(&mut self, to_encode: &mut [i32], ec_bytes: usize) {
        assert!(ec_bytes != 0, "No error correction bytes");
        assert!(to_encode.len() > ec_bytes, "No data bytes provided");
        let data_bytes = to_encode.len() - ec_bytes;
        let field = self.field;
        let generator = self.build_generator(ec_bytes).clone();
        let info_coefficients = to_encode[..data_bytes].to_vec();
        let mut info = GenericGFPoly::new(field, info_coefficients);
        info = info.multiply_by_monomial(ec_bytes, 1);
        let remainder = info.divide(&generator).1;
        let coefficients = remainder.coefficients();
        let num_zero_coefficients = ec_bytes - coefficients.len();
        for value in &mut to_encode[data_bytes..data_bytes + num_zero_coefficients] {
            *value = 0;
        }
        to_encode[data_bytes + num_zero_coefficients..].copy_from_slice(coefficients);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // ReedSolomonTestCase.testEncoder con los vectores de testQRCode (los de
    // ISO 18004, anexo I). Las pruebas aleatorias necesitan el decodificador.
    fn test_encoder(data_words: &[i32], ec_words: &[i32]) {
        let mut encoder = ReedSolomonEncoder::new(GenericGF::qr_code_field_256());
        let mut message_expected = data_words.to_vec();
        message_expected.extend_from_slice(ec_words);
        let mut message = data_words.to_vec();
        message.resize(data_words.len() + ec_words.len(), 0);
        encoder.encode(&mut message, ec_words.len());
        assert_eq!(message_expected, message);
    }

    #[test]
    fn qr_code() {
        test_encoder(
            &[
                0x10, 0x20, 0x0C, 0x56, 0x61, 0x80, 0xEC, 0x11, 0xEC, 0x11, 0xEC, 0x11, 0xEC, 0x11,
                0xEC, 0x11,
            ],
            &[0xA5, 0x24, 0xD4, 0xC1, 0xED, 0x36, 0xC7, 0x87, 0x2C, 0x55],
        );
        test_encoder(
            &[
                0x72, 0x67, 0x2F, 0x77, 0x69, 0x6B, 0x69, 0x2F, 0x4D, 0x61, 0x69, 0x6E, 0x5F, 0x50,
                0x61, 0x67, 0x65, 0x3B, 0x3B, 0x00, 0xEC, 0x11, 0xEC, 0x11, 0xEC, 0x11, 0xEC, 0x11,
                0xEC, 0x11, 0xEC, 0x11,
            ],
            &[
                0xD8, 0xB8, 0xEF, 0x14, 0xEC, 0xD0, 0xCC, 0x85, 0x73, 0x40, 0x0B, 0xB5, 0x5A, 0xB8,
                0x8B, 0x2E, 0x08, 0x62,
            ],
        );
    }

    #[test]
    fn field_tables() {
        let field = GenericGF::qr_code_field_256();
        assert_eq!(1, field.exp(0));
        assert_eq!(2, field.exp(1));
        // a^8 = x^4 + x^3 + x^2 + 1 = 0x1d.
        assert_eq!(0x1d, field.exp(8));
        for a in 1..256 {
            assert_eq!(1, field.multiply(a, field.inverse(a)), "a = {a}");
        }
    }
}
