// SPDX-License-Identifier: Apache-2.0
// Port de ZXing 3.5.4 (Copyright 2007 ZXing authors, Apache-2.0):
// com/google/zxing/qrcode/detector/FinderPatternFinder.java,
// FinderPattern.java y FinderPatternInfo.java.
//! Búsqueda de los tres patrones de posición (`FinderPatternFinder`).
//!
//! Sin `ResultPointCallback` (el lector no lo pide). Todo en `int` y
//! `float` como en Java, con las mismas operaciones en el mismo orden: el
//! resultado ha de ser el mismo píxel a píxel.

use crate::DecodeError;
use crate::bit_matrix::BitMatrix;
use crate::result_point::{ResultPoint, order_best_patterns};

const CENTER_QUORUM: i32 = 2;
/// 1 píxel por módulo por 3 módulos del centro.
const MIN_SKIP: i32 = 3;
/// Hasta la versión 20, para móviles.
const MAX_MODULES: i32 = 97;

/// Un patrón de posición candidato: su centro, el tamaño estimado de módulo
/// y cuántas veces se ha visto (`FinderPattern`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct FinderPattern {
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) estimated_module_size: f32,
    count: i32,
}

impl FinderPattern {
    fn new(pos_x: f32, pos_y: f32, estimated_module_size: f32) -> FinderPattern {
        FinderPattern {
            x: pos_x,
            y: pos_y,
            estimated_module_size,
            count: 1,
        }
    }

    pub(crate) fn point(&self) -> ResultPoint {
        ResultPoint {
            x: self.x,
            y: self.y,
        }
    }

    /// `aboutEquals`: si está cerca de (`j`, `i`) y su módulo se parece.
    fn about_equals(&self, module_size: f32, i: f32, j: f32) -> bool {
        if (i - self.y).abs() <= module_size && (j - self.x).abs() <= module_size {
            let module_size_diff = (module_size - self.estimated_module_size).abs();
            return module_size_diff <= 1.0 || module_size_diff <= self.estimated_module_size;
        }
        false
    }

    /// `combineEstimate`: la media ponderada por `count` con la nueva
    /// estimación.
    fn combine_estimate(&self, i: f32, j: f32, new_module_size: f32) -> FinderPattern {
        let combined_count = self.count + 1;
        let count = self.count as f32;
        let combined_x = (count * self.x + j) / combined_count as f32;
        let combined_y = (count * self.y + i) / combined_count as f32;
        let combined_module_size =
            (count * self.estimated_module_size + new_module_size) / combined_count as f32;
        FinderPattern {
            x: combined_x,
            y: combined_y,
            estimated_module_size: combined_module_size,
            count: combined_count,
        }
    }
}

/// Los tres patrones ya ordenados (`FinderPatternInfo`).
pub(crate) struct FinderPatternInfo {
    pub(crate) bottom_left: FinderPattern,
    pub(crate) top_left: FinderPattern,
    pub(crate) top_right: FinderPattern,
}

/// `FinderPatternFinder`: recorre filas buscando 1:1:3:1:1 y confirma en
/// vertical, en horizontal y en diagonal.
pub(crate) struct FinderPatternFinder<'a> {
    image: &'a BitMatrix,
    possible_centers: Vec<FinderPattern>,
    has_skipped: bool,
}

impl<'a> FinderPatternFinder<'a> {
    pub(crate) fn new(image: &'a BitMatrix) -> FinderPatternFinder<'a> {
        FinderPatternFinder {
            image,
            possible_centers: Vec::new(),
            has_skipped: false,
        }
    }

    /// `find(hints)`; de las pistas solo cuenta `TRY_HARDER`.
    pub(crate) fn find(mut self, try_harder: bool) -> Result<FinderPatternInfo, DecodeError> {
        let max_i = self.image.height();
        let max_j = self.image.width();
        // Buscamos módulos negro/blanco/negro/blanco/negro en proporción
        // 1:1:3:1:1; state_count lleva la cuenta de los vistos.

        // Si la mayor versión que se admite ocupa 1/4 del alto de la imagen,
        // y el centro mide 3 módulos, este es el menor número de píxeles que
        // puede medir el centro: se salta eso. Con TRY_HARDER se miran todas
        // las versiones, por densas que sean.
        let mut i_skip = (3 * max_i) / (4 * MAX_MODULES);
        if i_skip < MIN_SKIP || try_harder {
            i_skip = MIN_SKIP;
        }

        let mut done = false;
        let mut i = i_skip - 1;
        while i < max_i && !done {
            // Una fila de valores blanco/negro.
            let mut state_count = [0i32; 5];
            let mut current_state = 0usize;
            let mut j = 0;
            while j < max_j {
                if self.image.get(j, i) {
                    // Píxel negro.
                    if (current_state & 1) == 1 {
                        // Contando blancos.
                        current_state += 1;
                    }
                    state_count[current_state] += 1;
                } else if (current_state & 1) == 0 {
                    // Píxel blanco contando negros.
                    if current_state == 4 {
                        // ¿Un ganador?
                        if found_pattern_cross(&state_count) {
                            // Sí.
                            let confirmed = self.handle_possible_center(&state_count, i, j);
                            if confirmed {
                                // Desde aquí, una fila de cada dos: mirarlas
                                // todas resultó demasiado caro y no mejoraba.
                                i_skip = 2;
                                if self.has_skipped {
                                    done = self.have_multiply_confirmed_centers();
                                } else {
                                    let row_skip = self.find_row_skip();
                                    if row_skip > state_count[2] {
                                        // Salta las filas entre el centro
                                        // confirmado más bajo y lo más alto del
                                        // tercero, retrocediendo el tamaño del
                                        // último centro visto y el i_skip que
                                        // se va a sumar.
                                        i += row_skip - state_count[2] - i_skip;
                                        j = max_j - 1;
                                    }
                                }
                            } else {
                                do_shift_counts2(&mut state_count);
                                current_state = 3;
                                j += 1;
                                continue;
                            }
                            // Vuelta a empezar.
                            current_state = 0;
                            state_count = [0; 5];
                        } else {
                            // No: se desplazan las cuentas dos posiciones.
                            do_shift_counts2(&mut state_count);
                            current_state = 3;
                        }
                    } else {
                        current_state += 1;
                        state_count[current_state] += 1;
                    }
                } else {
                    // Píxel blanco contando blancos.
                    state_count[current_state] += 1;
                }
                j += 1;
            }
            if found_pattern_cross(&state_count) {
                let confirmed = self.handle_possible_center(&state_count, i, max_j);
                if confirmed {
                    i_skip = state_count[0];
                    if self.has_skipped {
                        // Ya está el tercero.
                        done = self.have_multiply_confirmed_centers();
                    }
                }
            }
            i += i_skip;
        }

        let pattern_info = self.select_best_patterns()?;
        let order = order_best_patterns(pattern_info.map(|p| p.point()));

        Ok(FinderPatternInfo {
            bottom_left: pattern_info[order[0]],
            top_left: pattern_info[order[1]],
            top_right: pattern_info[order[2]],
        })
    }

    /// `crossCheckDiagonal`: confirma 1:1:3:1:1 en la diagonal que baja hacia
    /// la derecha por (`center_j`, `center_i`).
    fn cross_check_diagonal(&self, center_i: i32, center_j: i32) -> bool {
        let image = self.image;
        let mut state_count = [0i32; 5];

        // Hacia arriba a la izquierda, el centro negro.
        let mut i = 0;
        while center_i >= i && center_j >= i && image.get(center_j - i, center_i - i) {
            state_count[2] += 1;
            i += 1;
        }
        if state_count[2] == 0 {
            return false;
        }

        // El blanco.
        while center_i >= i && center_j >= i && !image.get(center_j - i, center_i - i) {
            state_count[1] += 1;
            i += 1;
        }
        if state_count[1] == 0 {
            return false;
        }

        // El borde negro.
        while center_i >= i && center_j >= i && image.get(center_j - i, center_i - i) {
            state_count[0] += 1;
            i += 1;
        }
        if state_count[0] == 0 {
            return false;
        }

        let max_i = image.height();
        let max_j = image.width();

        // Y hacia abajo a la derecha.
        i = 1;
        while center_i + i < max_i && center_j + i < max_j && image.get(center_j + i, center_i + i)
        {
            state_count[2] += 1;
            i += 1;
        }

        while center_i + i < max_i && center_j + i < max_j && !image.get(center_j + i, center_i + i)
        {
            state_count[3] += 1;
            i += 1;
        }
        if state_count[3] == 0 {
            return false;
        }

        while center_i + i < max_i && center_j + i < max_j && image.get(center_j + i, center_i + i)
        {
            state_count[4] += 1;
            i += 1;
        }
        if state_count[4] == 0 {
            return false;
        }

        found_pattern_diagonal(&state_count)
    }

    /// `crossCheckVertical`: desde el centro horizontal de un candidato,
    /// confirma 1:1:3:1:1 en vertical y devuelve el centro vertical, o NaN.
    fn cross_check_vertical(
        &self,
        start_i: i32,
        center_j: i32,
        max_count: i32,
        original_state_count_total: i32,
    ) -> f32 {
        let image = self.image;
        let max_i = image.height();
        let mut state_count = [0i32; 5];

        // Hacia arriba desde el centro.
        let mut i = start_i;
        while i >= 0 && image.get(center_j, i) {
            state_count[2] += 1;
            i -= 1;
        }
        if i < 0 {
            return f32::NAN;
        }
        while i >= 0 && !image.get(center_j, i) && state_count[1] <= max_count {
            state_count[1] += 1;
            i -= 1;
        }
        // Demasiados módulos en este estado o fuera de la imagen.
        if i < 0 || state_count[1] > max_count {
            return f32::NAN;
        }
        while i >= 0 && image.get(center_j, i) && state_count[0] <= max_count {
            state_count[0] += 1;
            i -= 1;
        }
        if state_count[0] > max_count {
            return f32::NAN;
        }

        // Y hacia abajo.
        i = start_i + 1;
        while i < max_i && image.get(center_j, i) {
            state_count[2] += 1;
            i += 1;
        }
        if i == max_i {
            return f32::NAN;
        }
        while i < max_i && !image.get(center_j, i) && state_count[3] < max_count {
            state_count[3] += 1;
            i += 1;
        }
        if i == max_i || state_count[3] >= max_count {
            return f32::NAN;
        }
        while i < max_i && image.get(center_j, i) && state_count[4] < max_count {
            state_count[4] += 1;
            i += 1;
        }
        if state_count[4] >= max_count {
            return f32::NAN;
        }

        // Si se parece a un patrón pero su tamaño difiere más de un 40 % del
        // original, se supone un falso positivo.
        let state_count_total: i32 = state_count.iter().sum();
        if 5 * (state_count_total - original_state_count_total).abs()
            >= 2 * original_state_count_total
        {
            return f32::NAN;
        }

        if found_pattern_cross(&state_count) {
            center_from_end(&state_count, i)
        } else {
            f32::NAN
        }
    }

    /// `crossCheckHorizontal`: como `cross_check_vertical`, en horizontal y
    /// con una tolerancia de tamaño del 20 %.
    fn cross_check_horizontal(
        &self,
        start_j: i32,
        center_i: i32,
        max_count: i32,
        original_state_count_total: i32,
    ) -> f32 {
        let image = self.image;
        let max_j = image.width();
        let mut state_count = [0i32; 5];

        let mut j = start_j;
        while j >= 0 && image.get(j, center_i) {
            state_count[2] += 1;
            j -= 1;
        }
        if j < 0 {
            return f32::NAN;
        }
        while j >= 0 && !image.get(j, center_i) && state_count[1] <= max_count {
            state_count[1] += 1;
            j -= 1;
        }
        if j < 0 || state_count[1] > max_count {
            return f32::NAN;
        }
        while j >= 0 && image.get(j, center_i) && state_count[0] <= max_count {
            state_count[0] += 1;
            j -= 1;
        }
        if state_count[0] > max_count {
            return f32::NAN;
        }

        j = start_j + 1;
        while j < max_j && image.get(j, center_i) {
            state_count[2] += 1;
            j += 1;
        }
        if j == max_j {
            return f32::NAN;
        }
        while j < max_j && !image.get(j, center_i) && state_count[3] < max_count {
            state_count[3] += 1;
            j += 1;
        }
        if j == max_j || state_count[3] >= max_count {
            return f32::NAN;
        }
        while j < max_j && image.get(j, center_i) && state_count[4] < max_count {
            state_count[4] += 1;
            j += 1;
        }
        if state_count[4] >= max_count {
            return f32::NAN;
        }

        // Si se parece a un patrón pero su tamaño difiere bastante del
        // original, se supone un falso positivo.
        let state_count_total: i32 = state_count.iter().sum();
        if 5 * (state_count_total - original_state_count_total).abs() >= original_state_count_total
        {
            return f32::NAN;
        }

        if found_pattern_cross(&state_count) {
            center_from_end(&state_count, j)
        } else {
            f32::NAN
        }
    }

    /// `handlePossibleCenter(stateCount, i, j)`: confirma un candidato visto
    /// en la fila `i` acabando en la columna `j` y lo añade (o lo combina con
    /// uno parecido). Devuelve si se ha confirmado.
    fn handle_possible_center(&mut self, state_count: &[i32; 5], i: i32, j: i32) -> bool {
        let state_count_total: i32 = state_count.iter().sum();
        let mut center_j = center_from_end(state_count, j);
        let center_i =
            self.cross_check_vertical(i, center_j as i32, state_count[2], state_count_total);
        if !center_i.is_nan() {
            // Segunda comprobación.
            center_j = self.cross_check_horizontal(
                center_j as i32,
                center_i as i32,
                state_count[2],
                state_count_total,
            );
            if !center_j.is_nan() && self.cross_check_diagonal(center_i as i32, center_j as i32) {
                let estimated_module_size = state_count_total as f32 / 7.0;
                let mut found = false;
                for index in 0..self.possible_centers.len() {
                    let center = self.possible_centers[index];
                    // Más o menos el mismo centro y tamaño de módulo.
                    if center.about_equals(estimated_module_size, center_i, center_j) {
                        self.possible_centers[index] =
                            center.combine_estimate(center_i, center_j, estimated_module_size);
                        found = true;
                        break;
                    }
                }
                if !found {
                    let point = FinderPattern::new(center_j, center_i, estimated_module_size);
                    self.possible_centers.push(point);
                }
                return true;
            }
        }
        false
    }

    /// `findRowSkip`: con dos centros confirmados, cuántas filas se pueden
    /// saltar antes de buscar el tercero (en el peor caso, la diferencia
    /// entre las distancias en x y en y de esos dos centros).
    fn find_row_skip(&mut self) -> i32 {
        let max = self.possible_centers.len();
        if max <= 1 {
            return 0;
        }
        let mut first_confirmed_center: Option<FinderPattern> = None;
        for center in &self.possible_centers {
            if center.count >= CENTER_QUORUM {
                match first_confirmed_center {
                    None => first_confirmed_center = Some(*center),
                    Some(first) => {
                        // Dos centros confirmados. Es el caso en que el de
                        // arriba a la izquierda se encuentra el último.
                        self.has_skipped = true;
                        return ((first.x - center.x).abs() - (first.y - center.y).abs()) as i32
                            / 2;
                    }
                }
            }
        }
        0
    }

    /// `haveMultiplyConfirmedCenters`: si hay al menos tres centros
    /// confirmados y sus módulos no varían demasiado (desviación total de
    /// hasta el 5 % de la suma). Como en Java, la media divide entre todos los
    /// candidatos, no solo los confirmados.
    fn have_multiply_confirmed_centers(&self) -> bool {
        let mut confirmed_count = 0;
        let mut total_module_size = 0.0f32;
        let max = self.possible_centers.len();
        for pattern in &self.possible_centers {
            if pattern.count >= CENTER_QUORUM {
                confirmed_count += 1;
                total_module_size += pattern.estimated_module_size;
            }
        }
        if confirmed_count < 3 {
            return false;
        }
        // Al menos tres confirmados, pero alguno puede ser un falso positivo:
        // se mira si los tamaños estimados varían demasiado.
        let average = total_module_size / max as f32;
        let mut total_deviation = 0.0f32;
        for pattern in &self.possible_centers {
            total_deviation += (pattern.estimated_module_size - average).abs();
        }
        total_deviation <= 0.05 * total_module_size
    }

    /// `selectBestPatterns`: de los candidatos confirmados, los tres con
    /// módulos parecidos que más se acercan a un triángulo rectángulo
    /// isósceles.
    fn select_best_patterns(&mut self) -> Result<[FinderPattern; 3], DecodeError> {
        let start_size = self.possible_centers.len();
        if start_size < 3 {
            // No hay patrones suficientes.
            return Err(DecodeError::NotFound);
        }

        self.possible_centers.retain(|p| p.count >= CENTER_QUORUM);

        // `Collections.sort` es estable, como `sort_by`; `Float.compare`
        // ordena igual que `total_cmp` con tamaños positivos.
        self.possible_centers
            .sort_by(|a, b| a.estimated_module_size.total_cmp(&b.estimated_module_size));

        let mut distortion = f64::MAX;
        let mut best_patterns: Option<[FinderPattern; 3]> = None;

        let centers = &self.possible_centers;
        let size = centers.len();
        for i in 0..size.saturating_sub(2) {
            let fpi = centers[i];
            let min_module_size = fpi.estimated_module_size;

            for j in i + 1..size - 1 {
                let fpj = centers[j];
                let squares0 = squared_distance(&fpi, &fpj);

                for &fpk in &centers[j + 1..] {
                    let max_module_size = fpk.estimated_module_size;
                    if max_module_size > min_module_size * 1.4 {
                        // Módulos demasiado distintos.
                        continue;
                    }

                    let mut a = squares0;
                    let mut b = squared_distance(&fpj, &fpk);
                    let mut c = squared_distance(&fpi, &fpk);

                    // Orden ascendente, en línea.
                    if a < b {
                        if b > c {
                            if a < c {
                                std::mem::swap(&mut b, &mut c);
                            } else {
                                let temp = a;
                                a = c;
                                c = b;
                                b = temp;
                            }
                        }
                    } else if b < c {
                        if a < c {
                            std::mem::swap(&mut a, &mut b);
                        } else {
                            let temp = a;
                            a = b;
                            b = c;
                            c = temp;
                        }
                    } else {
                        std::mem::swap(&mut a, &mut c);
                    }

                    // a² + b² = c² (Pitágoras) y a = b (isósceles). Esta
                    // fórmula, heurística, funciona mejor que comprobar las
                    // dos condiciones por separado.
                    let d = (c - 2.0 * b).abs() + (c - 2.0 * a).abs();
                    if d < distortion {
                        distortion = d;
                        best_patterns = Some([fpi, fpj, fpk]);
                    }
                }
            }
        }

        match best_patterns {
            Some(best) if distortion != f64::MAX => Ok(best),
            _ => Err(DecodeError::NotFound),
        }
    }
}

/// `centerFromEnd`: el centro de un 1:1:3:1:1 que acaba en `end`.
fn center_from_end(state_count: &[i32; 5], end: i32) -> f32 {
    (end - state_count[4] - state_count[3]) as f32 - state_count[2] as f32 / 2.0
}

/// `foundPatternCross`: si las cuentas se parecen a 1:1:3:1:1 con menos de un
/// 50 % de variación.
fn found_pattern_cross(state_count: &[i32; 5]) -> bool {
    let mut total_module_size = 0;
    for &count in state_count {
        if count == 0 {
            return false;
        }
        total_module_size += count;
    }
    if total_module_size < 7 {
        return false;
    }
    let module_size = total_module_size as f32 / 7.0;
    let max_variance = module_size / 2.0;
    // Menos de un 50 % de variación sobre 1-1-3-1-1.
    (module_size - state_count[0] as f32).abs() < max_variance
        && (module_size - state_count[1] as f32).abs() < max_variance
        && (3.0 * module_size - state_count[2] as f32).abs() < 3.0 * max_variance
        && (module_size - state_count[3] as f32).abs() < max_variance
        && (module_size - state_count[4] as f32).abs() < max_variance
}

/// `foundPatternDiagonal`: como `found_pattern_cross` con menos de un 75 %.
fn found_pattern_diagonal(state_count: &[i32; 5]) -> bool {
    let mut total_module_size = 0;
    for &count in state_count {
        if count == 0 {
            return false;
        }
        total_module_size += count;
    }
    if total_module_size < 7 {
        return false;
    }
    let module_size = total_module_size as f32 / 7.0;
    let max_variance = module_size / 1.333;
    // Menos de un 75 % de variación sobre 1-1-3-1-1.
    (module_size - state_count[0] as f32).abs() < max_variance
        && (module_size - state_count[1] as f32).abs() < max_variance
        && (3.0 * module_size - state_count[2] as f32).abs() < 3.0 * max_variance
        && (module_size - state_count[3] as f32).abs() < max_variance
        && (module_size - state_count[4] as f32).abs() < max_variance
}

/// `doShiftCounts2`.
fn do_shift_counts2(state_count: &mut [i32; 5]) {
    state_count[0] = state_count[2];
    state_count[1] = state_count[3];
    state_count[2] = state_count[4];
    state_count[3] = 1;
    state_count[4] = 0;
}

/// `squaredDistance`: la resta en `float`, el cuadrado en `double`.
fn squared_distance(a: &FinderPattern, b: &FinderPattern) -> f64 {
    let x = f64::from(a.x - b.x);
    let y = f64::from(a.y - b.y);
    x * x + y * y
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pattern_cross() {
        assert!(found_pattern_cross(&[1, 1, 3, 1, 1]));
        assert!(found_pattern_cross(&[4, 4, 12, 4, 4]));
        assert!(!found_pattern_cross(&[4, 4, 12, 4, 0]));
        assert!(!found_pattern_cross(&[1, 1, 1, 1, 1]));
        assert!(found_pattern_diagonal(&[3, 5, 12, 4, 6]));
    }

    #[test]
    fn combine_estimate() {
        let p = FinderPattern::new(10.0, 20.0, 3.0);
        assert!(p.about_equals(3.5, 21.0, 11.0));
        assert!(!p.about_equals(3.5, 24.0, 11.0));
        let q = p.combine_estimate(22.0, 12.0, 4.0);
        assert_eq!(
            (11.0, 21.0, 3.5, 2),
            (q.x, q.y, q.estimated_module_size, q.count)
        );
    }
}
