// SPDX-License-Identifier: Apache-2.0
// Port de ZXing 3.5.4 (Copyright 2007 ZXing authors, Apache-2.0):
// com/google/zxing/qrcode/detector/Detector.java.
//! Localización del código en la imagen (`Detector`): patrones de posición,
//! tamaño de módulo, dimensión, patrón de alineación, perspectiva y
//! muestreo de la cuadrícula.

use crate::DecodeError;
use crate::alignment_pattern_finder::{AlignmentPattern, AlignmentPatternFinder};
use crate::bit_matrix::BitMatrix;
use crate::finder_pattern_finder::{FinderPatternFinder, FinderPatternInfo};
use crate::grid_sampler;
use crate::math_utils;
use crate::perspective_transform::PerspectiveTransform;
use crate::result_point::ResultPoint;
use crate::version::Version;

/// `Detector`.
pub(crate) struct Detector<'a> {
    image: &'a BitMatrix,
}

impl<'a> Detector<'a> {
    pub(crate) fn new(image: &'a BitMatrix) -> Detector<'a> {
        Detector { image }
    }

    /// `detect(hints)`: la matriz de módulos muestreada. De las pistas solo
    /// cuenta `TRY_HARDER` (`NEED_RESULT_POINT_CALLBACK` no se usa).
    pub(crate) fn detect(&self, try_harder: bool) -> Result<BitMatrix, DecodeError> {
        let finder = FinderPatternFinder::new(self.image);
        let info = finder.find(try_harder)?;
        self.process_finder_pattern_info(&info)
    }

    /// `processFinderPatternInfo`.
    fn process_finder_pattern_info(
        &self,
        info: &FinderPatternInfo,
    ) -> Result<BitMatrix, DecodeError> {
        let top_left = info.top_left.point();
        let top_right = info.top_right.point();
        let bottom_left = info.bottom_left.point();

        let module_size = self.calculate_module_size(top_left, top_right, bottom_left);
        if module_size < 1.0 {
            return Err(DecodeError::NotFound);
        }
        let dimension = compute_dimension(top_left, top_right, bottom_left, module_size);
        let provisional_version = Version::get_provisional_version_for_dimension(dimension)?;
        let modules_between_fp_centers = provisional_version.dimension_for_version() as i32 - 7;

        let mut alignment_pattern: Option<AlignmentPattern> = None;
        // Toda versión por encima de la 1 tiene patrón de alineación.
        if !provisional_version.alignment_pattern_centers().is_empty() {
            // Dónde estaría un patrón de posición "abajo a la derecha".
            let bottom_right_x = top_right.x - top_left.x + bottom_left.x;
            let bottom_right_y = top_right.y - top_left.y + bottom_left.y;

            // El de alineación está 3 módulos más cerca de la esquina
            // superior izquierda.
            let correction_to_top_left = 1.0 - 3.0 / modules_between_fp_centers as f32;
            let est_alignment_x =
                (top_left.x + correction_to_top_left * (bottom_right_x - top_left.x)) as i32;
            let est_alignment_y =
                (top_left.y + correction_to_top_left * (bottom_right_y - top_left.y)) as i32;

            // Se amplía la zona de búsqueda antes de rendirse (algo arbitrario).
            let mut i = 4;
            while i <= 16 {
                if let Ok(pattern) = self.find_alignment_in_region(
                    module_size,
                    est_alignment_x,
                    est_alignment_y,
                    i as f32,
                ) {
                    alignment_pattern = Some(pattern);
                    break;
                }
                i <<= 1;
            }
            // Si no se encuentra, se sigue sin él.
        }

        let transform = create_transform(
            top_left,
            top_right,
            bottom_left,
            alignment_pattern.map(|p| p.point()),
            dimension,
        );

        grid_sampler::sample_grid(self.image, dimension, dimension, &transform)
    }

    /// `calculateModuleSize`: la media de las dos estimaciones.
    fn calculate_module_size(
        &self,
        top_left: ResultPoint,
        top_right: ResultPoint,
        bottom_left: ResultPoint,
    ) -> f32 {
        (self.calculate_module_size_one_way(top_left, top_right)
            + self.calculate_module_size_one_way(top_left, bottom_left))
            / 2.0
    }

    /// `calculateModuleSizeOneWay`: el tamaño de módulo midiendo el
    /// negro-blanco-negro de los dos patrones en la línea que los une.
    fn calculate_module_size_one_way(
        &self,
        pattern: ResultPoint,
        other_pattern: ResultPoint,
    ) -> f32 {
        let module_size_est1 = self.size_of_black_white_black_run_both_ways(
            pattern.x as i32,
            pattern.y as i32,
            other_pattern.x as i32,
            other_pattern.y as i32,
        );
        let module_size_est2 = self.size_of_black_white_black_run_both_ways(
            other_pattern.x as i32,
            other_pattern.y as i32,
            pattern.x as i32,
            pattern.y as i32,
        );
        if module_size_est1.is_nan() {
            return module_size_est2 / 7.0;
        }
        if module_size_est2.is_nan() {
            return module_size_est1 / 7.0;
        }
        // Se han medido 3 módulos negros y 1 blanco y 1 negro a cada lado:
        // la media, entre 7, es la suma entre 14.
        (module_size_est1 + module_size_est2) / 14.0
    }

    /// `sizeOfBlackWhiteBlackRunBothWays`: la medida hacia el otro patrón más
    /// la del lado contrario, sin salirse de la imagen.
    fn size_of_black_white_black_run_both_ways(
        &self,
        from_x: i32,
        from_y: i32,
        to_x: i32,
        to_y: i32,
    ) -> f32 {
        let mut result = self.size_of_black_white_black_run(from_x, from_y, to_x, to_y);

        // Ahora hacia el otro lado, sin salirse de la imagen.
        let width = self.image.width();
        let height = self.image.height();
        let mut scale = 1.0f32;
        let mut other_to_x = from_x - (to_x - from_x);
        if other_to_x < 0 {
            scale = from_x as f32 / (from_x - other_to_x) as f32;
            other_to_x = 0;
        } else if other_to_x >= width {
            scale = (width - 1 - from_x) as f32 / (other_to_x - from_x) as f32;
            other_to_x = width - 1;
        }
        let mut other_to_y = (from_y as f32 - (to_y - from_y) as f32 * scale) as i32;

        scale = 1.0;
        if other_to_y < 0 {
            scale = from_y as f32 / (from_y - other_to_y) as f32;
            other_to_y = 0;
        } else if other_to_y >= height {
            scale = (height - 1 - from_y) as f32 / (other_to_y - from_y) as f32;
            other_to_y = height - 1;
        }
        other_to_x = (from_x as f32 + (other_to_x - from_x) as f32 * scale) as i32;

        result += self.size_of_black_white_black_run(from_x, from_y, other_to_x, other_to_y);

        // El píxel del medio se ha contado dos veces.
        result - 1.0
    }

    /// `sizeOfBlackWhiteBlackRun`: con una variante de Bresenham, la
    /// distancia desde (`from_x`, `from_y`) hasta el final del segundo tramo
    /// negro hacia (`to_x`, `to_y`), o NaN si no hay negro-blanco-negro.
    fn size_of_black_white_black_run(
        &self,
        mut from_x: i32,
        mut from_y: i32,
        mut to_x: i32,
        mut to_y: i32,
    ) -> f32 {
        let steep = (to_y - from_y).abs() > (to_x - from_x).abs();
        if steep {
            std::mem::swap(&mut from_x, &mut from_y);
            std::mem::swap(&mut to_x, &mut to_y);
        }

        let dx = (to_x - from_x).abs();
        let dy = (to_y - from_y).abs();
        let mut error = -dx / 2;
        let xstep = if from_x < to_x { 1 } else { -1 };
        let ystep = if from_y < to_y { 1 } else { -1 };

        // En negro buscando blanco, la primera o la segunda vez.
        let mut state = 0;
        // Hasta x == to_x, sin pasarse.
        let x_limit = to_x + xstep;
        let mut x = from_x;
        let mut y = from_y;
        while x != x_limit {
            let real_x = if steep { y } else { x };
            let real_y = if steep { x } else { y };

            // ¿Cambio de blanco a negro o al revés? En los estados 0 y 2 se
            // cuenta negro y en el 1 blanco: con el color contrario se pasa
            // al siguiente estado, o se acaba si ya era el 2.
            if (state == 1) == self.image.get(real_x, real_y) {
                if state == 2 {
                    return math_utils::distance_int(x, y, from_x, from_y);
                }
                state += 1;
            }

            error += dy;
            if error > 0 {
                if y == to_y {
                    break;
                }
                y += ystep;
                error -= dx;
            }
            x += xstep;
        }
        // Negro-blanco-negro encontrado: se da por hecho que el píxel de fuera
        // de la imagen es "blanco", así que el final es (to_x + xstep, to_y).
        // Es una aproximación pequeña; se ignora.
        if state == 2 {
            return math_utils::distance_int(to_x + xstep, to_y, from_x, from_y);
        }
        // Sin negro-blanco-negro no hay estimación posible.
        f32::NAN
    }

    /// `findAlignmentInRegion`: busca un patrón de alineación (3 módulos) en
    /// un cuadrado de `allowance_factor` módulos alrededor de la estimación.
    fn find_alignment_in_region(
        &self,
        overall_est_module_size: f32,
        est_alignment_x: i32,
        est_alignment_y: i32,
        allowance_factor: f32,
    ) -> Result<AlignmentPattern, DecodeError> {
        let image = self.image;
        let allowance = (allowance_factor * overall_est_module_size) as i32;
        let alignment_area_left_x = 0.max(est_alignment_x.wrapping_sub(allowance));
        let alignment_area_right_x =
            (image.width() - 1).min(est_alignment_x.wrapping_add(allowance));
        if (alignment_area_right_x.wrapping_sub(alignment_area_left_x) as f32)
            < overall_est_module_size * 3.0
        {
            return Err(DecodeError::NotFound);
        }

        let alignment_area_top_y = 0.max(est_alignment_y.wrapping_sub(allowance));
        let alignment_area_bottom_y =
            (image.height() - 1).min(est_alignment_y.wrapping_add(allowance));
        if (alignment_area_bottom_y.wrapping_sub(alignment_area_top_y) as f32)
            < overall_est_module_size * 3.0
        {
            return Err(DecodeError::NotFound);
        }

        let alignment_finder = AlignmentPatternFinder::new(
            image,
            alignment_area_left_x,
            alignment_area_top_y,
            alignment_area_right_x.wrapping_sub(alignment_area_left_x),
            alignment_area_bottom_y.wrapping_sub(alignment_area_top_y),
            overall_est_module_size,
        );
        alignment_finder.find()
    }
}

/// `createTransform`: de las coordenadas de módulo (centros de los
/// patrones a 3,5 módulos del borde) a la imagen.
fn create_transform(
    top_left: ResultPoint,
    top_right: ResultPoint,
    bottom_left: ResultPoint,
    alignment_pattern: Option<ResultPoint>,
    dimension: i32,
) -> PerspectiveTransform {
    let dim_minus_three = dimension as f32 - 3.5;
    let bottom_right_x;
    let bottom_right_y;
    let source_bottom_right_x;
    let source_bottom_right_y;
    if let Some(alignment_pattern) = alignment_pattern {
        bottom_right_x = alignment_pattern.x;
        bottom_right_y = alignment_pattern.y;
        source_bottom_right_x = dim_minus_three - 3.0;
        source_bottom_right_y = source_bottom_right_x;
    } else {
        // Sin patrón de alineación, la esquina inferior derecha se supone.
        bottom_right_x = (top_right.x - top_left.x) + bottom_left.x;
        bottom_right_y = (top_right.y - top_left.y) + bottom_left.y;
        source_bottom_right_x = dim_minus_three;
        source_bottom_right_y = dim_minus_three;
    }

    PerspectiveTransform::quadrilateral_to_quadrilateral(
        3.5,
        3.5,
        dim_minus_three,
        3.5,
        source_bottom_right_x,
        source_bottom_right_y,
        3.5,
        dim_minus_three,
        top_left.x,
        top_left.y,
        top_right.x,
        top_right.y,
        bottom_right_x,
        bottom_right_y,
        bottom_left.x,
        bottom_left.y,
    )
}

/// `computeDimension`: el lado en módulos a partir de las distancias entre
/// patrones, ajustado a 1 módulo 4.
fn compute_dimension(
    top_left: ResultPoint,
    top_right: ResultPoint,
    bottom_left: ResultPoint,
    module_size: f32,
) -> i32 {
    let tltr_centers_dimension =
        math_utils::round(ResultPoint::distance(top_left, top_right) / module_size);
    let tlbl_centers_dimension =
        math_utils::round(ResultPoint::distance(top_left, bottom_left) / module_size);
    let mut dimension = ((tltr_centers_dimension.wrapping_add(tlbl_centers_dimension)) / 2) + 7;
    match dimension & 0x03 {
        // Módulo 4.
        0 => dimension += 1,
        // Con 1 no se hace nada.
        2 => dimension -= 1,
        3 => dimension -= 2,
        _ => {}
    }
    dimension
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dimension_is_one_mod_four() {
        let tl = ResultPoint { x: 10.0, y: 10.0 };
        for side in 10..200 {
            let tr = ResultPoint {
                x: 10.0 + side as f32,
                y: 10.0,
            };
            let bl = ResultPoint {
                x: 10.0,
                y: 10.0 + side as f32,
            };
            let dimension = compute_dimension(tl, tr, bl, 1.0);
            assert_eq!(1, dimension & 3, "lado {side}");
            assert!((dimension - (side + 7)).abs() <= 2);
        }
    }
}
