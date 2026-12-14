// SPDX-License-Identifier: Apache-2.0
// Port de ZXing 3.5.4 (Copyright 2007-2008 ZXing authors, Apache-2.0):
// com/google/zxing/common/reedsolomon/GenericGF.java, GenericGFPoly.java,
// ReedSolomonEncoder.java y ReedSolomonDecoder.java.
//! Códigos Reed-Solomon sobre GF(256): codificación y decodificación.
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

    fn one(&self) -> GenericGFPoly<'_> {
        GenericGFPoly::new(self, vec![1])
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

    /// Logaritmo en base 2 de `a` en GF(size). Java lanza
    /// `IllegalArgumentException` con 0.
    fn log(&self, a: i32) -> i32 {
        assert!(a != 0, "logaritmo de 0");
        self.log_table[a as usize]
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

    fn size(&self) -> i32 {
        self.size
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

    /// `evaluateAt(a)`: el valor del polinomio en `a`.
    fn evaluate_at(&self, a: i32) -> i32 {
        if a == 0 {
            // El coeficiente de x^0.
            return self.coefficient(0);
        }
        if a == 1 {
            // La suma de los coeficientes.
            let mut result = 0;
            for &coefficient in &self.coefficients {
                result = GenericGF::add_or_subtract(result, coefficient);
            }
            return result;
        }
        let mut result = self.coefficients[0];
        for &coefficient in &self.coefficients[1..] {
            result = GenericGF::add_or_subtract(self.field.multiply(a, result), coefficient);
        }
        result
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

    /// `multiply(int scalar)`.
    fn multiply_scalar(&self, scalar: i32) -> GenericGFPoly<'a> {
        if scalar == 0 {
            return self.field.zero();
        }
        if scalar == 1 {
            return self.clone();
        }
        let product = self
            .coefficients
            .iter()
            .map(|&c| self.field.multiply(c, scalar))
            .collect();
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

/// Fallo de `ReedSolomonDecoder` (`ReedSolomonException`): demasiados
/// errores para corregirlos.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ReedSolomonError(&'static str);

/// `ReedSolomonDecoder`: corrige los errores de un mensaje con su síndrome,
/// el algoritmo de Euclides, la búsqueda de Chien y la fórmula de Forney.
pub(crate) struct ReedSolomonDecoder<'a> {
    field: &'a GenericGF,
}

impl<'a> ReedSolomonDecoder<'a> {
    pub(crate) fn new(field: &'a GenericGF) -> ReedSolomonDecoder<'a> {
        ReedSolomonDecoder { field }
    }

    /// `decodeWithECCount(received, twoS)`: corrige `received` (datos y
    /// `two_s` palabras de corrección) en su sitio y devuelve cuántos errores
    /// ha corregido.
    pub(crate) fn decode_with_ec_count(
        &self,
        received: &mut [i32],
        two_s: usize,
    ) -> Result<usize, ReedSolomonError> {
        let field = self.field;
        let poly = GenericGFPoly::new(field, received.to_vec());
        let mut syndrome_coefficients = vec![0; two_s];
        let mut no_error = true;
        for i in 0..two_s {
            let eval = poly.evaluate_at(field.exp(i as i32 + field.generator_base()));
            syndrome_coefficients[two_s - 1 - i] = eval;
            if eval != 0 {
                no_error = false;
            }
        }
        if no_error {
            return Ok(0);
        }
        let syndrome = GenericGFPoly::new(field, syndrome_coefficients);
        let (sigma, omega) =
            self.run_euclidean_algorithm(field.build_monomial(two_s, 1), syndrome, two_s)?;
        let error_locations = self.find_error_locations(&sigma)?;
        let error_magnitudes = self.find_error_magnitudes(&omega, &error_locations);
        for (&location, &magnitude) in error_locations.iter().zip(&error_magnitudes) {
            let position = received.len() as i32 - 1 - field.log(location);
            if position < 0 {
                return Err(ReedSolomonError("Bad error location"));
            }
            let position = position as usize;
            received[position] = GenericGF::add_or_subtract(received[position], magnitude);
        }
        Ok(error_locations.len())
    }

    /// `runEuclideanAlgorithm(a, b, R)`: `(sigma, omega)`.
    fn run_euclidean_algorithm(
        &self,
        a: GenericGFPoly<'a>,
        b: GenericGFPoly<'a>,
        big_r: usize,
    ) -> Result<(GenericGFPoly<'a>, GenericGFPoly<'a>), ReedSolomonError> {
        let field = self.field;
        // Se supone que el grado de a es >= el de b.
        let (a, b) = if a.degree() < b.degree() {
            (b, a)
        } else {
            (a, b)
        };

        let mut r_last = a;
        let mut r = b;
        let mut t_last = field.zero();
        let mut t = field.one();

        // Euclides hasta que el grado de r sea menor que R/2.
        while 2 * r.degree() >= big_r {
            let r_last_last = r_last;
            let t_last_last = t_last;
            r_last = r;
            t_last = t;

            // Divide r_last_last entre r_last: cociente en q y resto en r.
            if r_last.is_zero() {
                // ¿Euclides ya había terminado?
                return Err(ReedSolomonError("r_{i-1} was zero"));
            }
            r = r_last_last;
            let mut q = field.zero();
            let denominator_leading_term = r_last.coefficient(r_last.degree());
            let dlt_inverse = field.inverse(denominator_leading_term);
            while r.degree() >= r_last.degree() && !r.is_zero() {
                let degree_diff = r.degree() - r_last.degree();
                let scale = field.multiply(r.coefficient(r.degree()), dlt_inverse);
                q = q.add_or_subtract(&field.build_monomial(degree_diff, scale));
                r = r.add_or_subtract(&r_last.multiply_by_monomial(degree_diff, scale));
            }

            t = q.multiply(&t_last).add_or_subtract(&t_last_last);

            // Java lanza IllegalStateException; la división siempre reduce
            // el grado, así que no ocurre.
            assert!(
                r.degree() < r_last.degree(),
                "Division algorithm failed to reduce polynomial?"
            );
        }

        let sigma_tilde_at_zero = t.coefficient(0);
        if sigma_tilde_at_zero == 0 {
            return Err(ReedSolomonError("sigmaTilde(0) was zero"));
        }

        let inverse = field.inverse(sigma_tilde_at_zero);
        let sigma = t.multiply_scalar(inverse);
        let omega = r.multiply_scalar(inverse);
        Ok((sigma, omega))
    }

    /// `findErrorLocations`: las raíces del localizador (búsqueda de Chien).
    fn find_error_locations(
        &self,
        error_locator: &GenericGFPoly<'a>,
    ) -> Result<Vec<i32>, ReedSolomonError> {
        let field = self.field;
        let num_errors = error_locator.degree();
        if num_errors == 1 {
            // Atajo.
            return Ok(vec![error_locator.coefficient(1)]);
        }
        let mut result = Vec::with_capacity(num_errors);
        let mut i = 1;
        while i < field.size() && result.len() < num_errors {
            if error_locator.evaluate_at(i) == 0 {
                result.push(field.inverse(i));
            }
            i += 1;
        }
        if result.len() != num_errors {
            return Err(ReedSolomonError(
                "Error locator degree does not match number of roots",
            ));
        }
        Ok(result)
    }

    /// `findErrorMagnitudes`: fórmula de Forney.
    fn find_error_magnitudes(
        &self,
        error_evaluator: &GenericGFPoly<'a>,
        error_locations: &[i32],
    ) -> Vec<i32> {
        let field = self.field;
        let s = error_locations.len();
        let mut result = vec![0; s];
        for i in 0..s {
            let xi_inverse = field.inverse(error_locations[i]);
            let mut denominator = 1;
            for (j, &location) in error_locations.iter().enumerate() {
                if i != j {
                    // 1 + término, escrito como en Java (el rodeo evita un
                    // fallo de HotSpot; el resultado es el mismo).
                    let term = field.multiply(location, xi_inverse);
                    let term_plus_1 = if (term & 0x1) == 0 {
                        term | 1
                    } else {
                        term & !1
                    };
                    denominator = field.multiply(denominator, term_plus_1);
                }
            }
            result[i] = field.multiply(
                error_evaluator.evaluate_at(xi_inverse),
                field.inverse(denominator),
            );
            if field.generator_base() != 0 {
                result[i] = field.multiply(result[i], xi_inverse);
            }
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `java.util.Random`, para repetir las pruebas aleatorias de ZXing con
    /// la misma semilla.
    struct JavaRandom(u64);

    impl JavaRandom {
        fn new(seed: i64) -> JavaRandom {
            JavaRandom((seed as u64 ^ 0x5DEECE66D) & ((1 << 48) - 1))
        }

        fn next(&mut self, bits: u32) -> i32 {
            self.0 = (self.0.wrapping_mul(0x5DEECE66D).wrapping_add(0xB)) & ((1 << 48) - 1);
            (self.0 >> (48 - bits)) as i32
        }

        fn next_int(&mut self, bound: i32) -> i32 {
            let mut r = self.next(31);
            let m = bound - 1;
            if (bound & m) == 0 {
                ((bound as i64 * r as i64) >> 31) as i32
            } else {
                let mut u = r;
                loop {
                    r = u % bound;
                    if u.wrapping_sub(r).wrapping_add(m) >= 0 {
                        break r;
                    }
                    u = self.next(31);
                }
            }
        }
    }

    /// `ReedSolomonTestCase.corrupt`.
    fn corrupt(received: &mut [i32], how_many: usize, random: &mut JavaRandom, max: i32) {
        let mut corrupted = vec![false; received.len()];
        let mut j = 0;
        while j < how_many {
            let location = random.next_int(received.len() as i32) as usize;
            let value = random.next_int(max);
            if corrupted[location] || received[location] == value {
                continue;
            }
            corrupted[location] = true;
            received[location] = value;
            j += 1;
        }
    }

    /// `ReedSolomonTestCase.testDecoder`: corrige hasta la mitad de las
    /// palabras de corrección; con más, o falla o (si llega a decodificar)
    /// no se comprueba nada.
    fn test_decoder(data_words: &[i32], ec_words: &[i32]) {
        let decoder = ReedSolomonDecoder::new(GenericGF::qr_code_field_256());
        let mut message = vec![0; data_words.len() + ec_words.len()];
        let max_errors = ec_words.len() / 2;
        let mut random = JavaRandom::new(0xDEADBEEF);
        for _ in 0..10 {
            let mut i = 0;
            while i < ec_words.len() {
                if i > 10 && i < (ec_words.len() / 2).saturating_sub(10) {
                    // Como en Java: se saltan casos intermedios.
                    i += ec_words.len() / 10;
                }
                message[..data_words.len()].copy_from_slice(data_words);
                message[data_words.len()..].copy_from_slice(ec_words);
                corrupt(&mut message, i, &mut random, 256);
                match decoder.decode_with_ec_count(&mut message, ec_words.len()) {
                    Err(e) => {
                        assert!(i > max_errors, "falla con {i} errores: {e:?}");
                        break;
                    }
                    Ok(_) => {
                        if i < max_errors {
                            assert_eq!(data_words, &message[..data_words.len()], "{i} errores");
                        }
                    }
                }
                i += 1;
            }
        }
    }

    fn test_encode_decode(data_words: &[i32], ec_words: &[i32]) {
        test_encoder(data_words, ec_words);
        test_decoder(data_words, ec_words);
    }

    /// `ReedSolomonTestCase.testEncodeDecodeRandom`.
    fn test_encode_decode_random(data_size: usize, ec_size: usize) {
        let mut encoder = ReedSolomonEncoder::new(GenericGF::qr_code_field_256());
        let mut random = JavaRandom::new(0xDEADBEEF);
        for _ in 0..3 {
            let data_words: Vec<i32> = (0..data_size).map(|_| random.next_int(256)).collect();
            let mut message = data_words.clone();
            message.resize(data_size + ec_size, 0);
            encoder.encode(&mut message, ec_size);
            test_decoder(&data_words, &message[data_size..]);
        }
    }

    // ReedSolomonTestCase.testQRCode, entero.
    #[test]
    fn qr_code_decode() {
        test_encode_decode(
            &[
                0x10, 0x20, 0x0C, 0x56, 0x61, 0x80, 0xEC, 0x11, 0xEC, 0x11, 0xEC, 0x11, 0xEC, 0x11,
                0xEC, 0x11,
            ],
            &[0xA5, 0x24, 0xD4, 0xC1, 0xED, 0x36, 0xC7, 0x87, 0x2C, 0x55],
        );
        test_encode_decode(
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
        test_encode_decode_random(10, 240);
        test_encode_decode_random(128, 127);
        test_encode_decode_random(220, 35);
    }

    // GenericGFPolyTestCase.testZero y testEvaluate.
    #[test]
    fn poly_zero_and_evaluate() {
        let field = GenericGF::qr_code_field_256();
        assert!(field.build_monomial(1, 0).is_zero());
        assert!(field.build_monomial(1, 2).multiply_scalar(0).is_zero());
        assert_eq!(3, field.build_monomial(0, 3).evaluate_at(0));
    }

    /// Un error en una palabra concreta se corrige y se cuenta.
    #[test]
    fn counts_corrections() {
        let decoder = ReedSolomonDecoder::new(GenericGF::qr_code_field_256());
        let mut message = vec![
            0x10, 0x20, 0x0C, 0x56, 0x61, 0x80, 0xEC, 0x11, 0xEC, 0x11, 0xEC, 0x11, 0xEC, 0x11,
            0xEC, 0x11, 0xA5, 0x24, 0xD4, 0xC1, 0xED, 0x36, 0xC7, 0x87, 0x2C, 0x55,
        ];
        let original = message.clone();
        assert_eq!(Ok(0), decoder.decode_with_ec_count(&mut message, 10));
        message[3] ^= 0x5A;
        message[20] = 0;
        assert_eq!(Ok(2), decoder.decode_with_ec_count(&mut message, 10));
        assert_eq!(original, message);
    }

    // ReedSolomonTestCase.testEncoder con los vectores de testQRCode (los de
    // ISO 18004, anexo I).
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
