// SPDX-License-Identifier: Apache-2.0
// Port de ZXing 3.5.4 (Copyright 2007 ZXing authors, Apache-2.0):
// com/google/zxing/qrcode/detector/AlignmentPatternFinder.java y
// AlignmentPattern.java.
//! Búsqueda del patrón de alineación de abajo a la derecha en una zona de la
//! imagen (`AlignmentPatternFinder`).

use crate::DecodeError;
use crate::bit_matrix::BitMatrix;
use crate::result_point::ResultPoint;

/// Un patrón de alineación: su centro y el tamaño estimado de módulo
/// (`AlignmentPattern`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct AlignmentPattern {
    x: f32,
    y: f32,
    estimated_module_size: f32,
}

impl AlignmentPattern {
    pub(crate) fn point(&self) -> ResultPoint {
        ResultPoint {
            x: self.x,
            y: self.y,
        }
    }

    /// `aboutEquals`.
    fn about_equals(&self, module_size: f32, i: f32, j: f32) -> bool {
        if (i - self.y).abs() <= module_size && (j - self.x).abs() <= module_size {
            let module_size_diff = (module_size - self.estimated_module_size).abs();
            return module_size_diff <= 1.0 || module_size_diff <= self.estimated_module_size;
        }
        false
    }

    /// `combineEstimate`: la media con la nueva estimación.
    fn combine_estimate(&self, i: f32, j: f32, new_module_size: f32) -> AlignmentPattern {
        AlignmentPattern {
            x: (self.x + j) / 2.0,
            y: (self.y + i) / 2.0,
            estimated_module_size: (self.estimated_module_size + new_module_size) / 2.0,
        }
    }
}

/// `AlignmentPatternFinder`: busca 1:1:1 (blanco, negro, blanco) desde la
/// fila central de la zona hacia fuera y lo confirma en vertical.
pub(crate) struct AlignmentPatternFinder<'a> {
    image: &'a BitMatrix,
    possible_centers: Vec<AlignmentPattern>,
    start_x: i32,
    start_y: i32,
    width: i32,
    height: i32,
    module_size: f32,
}

impl<'a> AlignmentPatternFinder<'a> {
    pub(crate) fn new(
        image: &'a BitMatrix,
        start_x: i32,
        start_y: i32,
        width: i32,
        height: i32,
        module_size: f32,
    ) -> AlignmentPatternFinder<'a> {
        AlignmentPatternFinder {
            image,
            possible_centers: Vec::with_capacity(5),
            start_x,
            start_y,
            width,
            height,
            module_size,
        }
    }

    /// `find()`: el primer patrón visto dos veces; si no hay ninguno, el
    /// primero visto una vez.
    pub(crate) fn find(mut self) -> Result<AlignmentPattern, DecodeError> {
        let image = self.image;
        let start_x = self.start_x;
        let height = self.height;
        let max_j = start_x + self.width;
        let middle_i = self.start_y + (height / 2);
        // Buscamos negro/blanco/negro en proporción 1:1:1.
        for i_gen in 0..height {
            // Desde el centro hacia fuera.
            let i = middle_i
                + if (i_gen & 0x01) == 0 {
                    (i_gen + 1) / 2
                } else {
                    -((i_gen + 1) / 2)
                };
            let mut state_count = [0i32; 3];
            let mut j = start_x;
            // Se descartan los blancos del principio: si se empieza a mitad
            // de un tramo blanco, no se sabe dónde empezó.
            while j < max_j && !image.get(j, i) {
                j += 1;
            }
            let mut current_state = 0usize;
            while j < max_j {
                if image.get(j, i) {
                    // Píxel negro.
                    if current_state == 1 {
                        // Contando negros.
                        state_count[1] += 1;
                    } else if current_state == 2 {
                        // Contando blancos: ¿un ganador?
                        if self.found_pattern_cross(&state_count)
                            && let Some(confirmed) = self.handle_possible_center(&state_count, i, j)
                        {
                            return Ok(confirmed);
                        }
                        state_count[0] = state_count[2];
                        state_count[1] = 1;
                        state_count[2] = 0;
                        current_state = 1;
                    } else {
                        current_state += 1;
                        state_count[current_state] += 1;
                    }
                } else {
                    // Píxel blanco.
                    if current_state == 1 {
                        // Contando negros.
                        current_state += 1;
                    }
                    state_count[current_state] += 1;
                }
                j += 1;
            }
            if self.found_pattern_cross(&state_count)
                && let Some(confirmed) = self.handle_possible_center(&state_count, i, max_j)
            {
                return Ok(confirmed);
            }
        }

        // Nada visto y confirmado dos veces: si hubo algún candidato, ese.
        self.possible_centers
            .first()
            .copied()
            .ok_or(DecodeError::NotFound)
    }

    /// `foundPatternCross`: cada cuenta a menos de medio módulo del tamaño
    /// estimado.
    fn found_pattern_cross(&self, state_count: &[i32; 3]) -> bool {
        let module_size = self.module_size;
        let max_variance = module_size / 2.0;
        for &count in state_count {
            if (module_size - count as f32).abs() >= max_variance {
                return false;
            }
        }
        true
    }

    /// `crossCheckVertical`: el centro vertical del candidato, o NaN.
    fn cross_check_vertical(
        &self,
        start_i: i32,
        center_j: i32,
        max_count: i32,
        original_state_count_total: i32,
    ) -> f32 {
        let image = self.image;
        let max_i = image.height();
        let mut state_count = [0i32; 3];

        // Hacia arriba desde el centro.
        let mut i = start_i;
        while i >= 0 && image.get(center_j, i) && state_count[1] <= max_count {
            state_count[1] += 1;
            i -= 1;
        }
        // Demasiados módulos en este estado o fuera de la imagen.
        if i < 0 || state_count[1] > max_count {
            return f32::NAN;
        }
        while i >= 0 && !image.get(center_j, i) && state_count[0] <= max_count {
            state_count[0] += 1;
            i -= 1;
        }
        if state_count[0] > max_count {
            return f32::NAN;
        }

        // Y hacia abajo.
        i = start_i + 1;
        while i < max_i && image.get(center_j, i) && state_count[1] <= max_count {
            state_count[1] += 1;
            i += 1;
        }
        if i == max_i || state_count[1] > max_count {
            return f32::NAN;
        }
        while i < max_i && !image.get(center_j, i) && state_count[2] <= max_count {
            state_count[2] += 1;
            i += 1;
        }
        if state_count[2] > max_count {
            return f32::NAN;
        }

        let state_count_total = state_count[0] + state_count[1] + state_count[2];
        if 5 * (state_count_total - original_state_count_total).abs()
            >= 2 * original_state_count_total
        {
            return f32::NAN;
        }

        if self.found_pattern_cross(&state_count) {
            center_from_end(&state_count, i)
        } else {
            f32::NAN
        }
    }

    /// `handlePossibleCenter`: si el candidato se confirma en vertical y ya
    /// se había visto, el patrón combinado; si no, lo guarda y devuelve
    /// `None`.
    fn handle_possible_center(
        &mut self,
        state_count: &[i32; 3],
        i: i32,
        j: i32,
    ) -> Option<AlignmentPattern> {
        let state_count_total = state_count[0] + state_count[1] + state_count[2];
        let center_j = center_from_end(state_count, j);
        let center_i =
            self.cross_check_vertical(i, center_j as i32, 2 * state_count[1], state_count_total);
        if !center_i.is_nan() {
            let estimated_module_size =
                (state_count[0] + state_count[1] + state_count[2]) as f32 / 3.0;
            for center in &self.possible_centers {
                // Más o menos el mismo centro y tamaño de módulo.
                if center.about_equals(estimated_module_size, center_i, center_j) {
                    return Some(center.combine_estimate(
                        center_i,
                        center_j,
                        estimated_module_size,
                    ));
                }
            }
            // No se había visto: se guarda.
            self.possible_centers.push(AlignmentPattern {
                x: center_j,
                y: center_i,
                estimated_module_size,
            });
        }
        None
    }
}

/// `centerFromEnd`: el centro de un 1:1:1 que acaba en `end`.
fn center_from_end(state_count: &[i32; 3], end: i32) -> f32 {
    (end - state_count[2]) as f32 - state_count[1] as f32 / 2.0
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Un patrón de alineación de 5x5 módulos de 4 píxeles centrado en
    /// (50, 40): se encuentra su centro.
    #[test]
    fn finds_centered_pattern() {
        let mut image = BitMatrix::square(100);
        // Anillo exterior negro de 20x20 y centro negro de 4x4.
        for y in 30..50 {
            for x in 40..60 {
                let ring = !(34..46).contains(&y) || !(44..56).contains(&x);
                let center = (38..42).contains(&y) && (48..52).contains(&x);
                if ring || center {
                    image.set(x, y);
                }
            }
        }
        let finder = AlignmentPatternFinder::new(&image, 30, 20, 40, 40, 4.0);
        let pattern = finder.find().unwrap();
        assert_eq!((50.0, 40.0), (pattern.x, pattern.y));
    }
}
