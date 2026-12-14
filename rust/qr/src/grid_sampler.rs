// SPDX-License-Identifier: Apache-2.0
// Port de ZXing 3.5.4 (Copyright 2007 ZXing authors, Apache-2.0):
// com/google/zxing/common/GridSampler.java y DefaultGridSampler.java.
//! Muestreo de la cuadrícula de módulos a través de una perspectiva
//! (`DefaultGridSampler`, la instancia por defecto de `GridSampler`).

use crate::DecodeError;
use crate::bit_matrix::BitMatrix;
use crate::perspective_transform::PerspectiveTransform;

/// `DefaultGridSampler.sampleGrid(image, dimensionX, dimensionY, transform)`:
/// lee el centro de cada módulo de una cuadrícula de `dimension_x` x
/// `dimension_y` llevándolo a la imagen con `transform`.
pub(crate) fn sample_grid(
    image: &BitMatrix,
    dimension_x: i32,
    dimension_y: i32,
    transform: &PerspectiveTransform,
) -> Result<BitMatrix, DecodeError> {
    if dimension_x <= 0 || dimension_y <= 0 {
        return Err(DecodeError::NotFound);
    }
    let mut bits = BitMatrix::new(dimension_x, dimension_y);
    let mut points = vec![0.0f32; 2 * dimension_x as usize];
    for y in 0..dimension_y {
        let max = points.len();
        let i_value = y as f32 + 0.5;
        for x in (0..max).step_by(2) {
            points[x] = (x / 2) as f32 + 0.5;
            points[x + 1] = i_value;
        }
        transform.transform_points(&mut points);
        // Basta con comprobar que los extremos caen en la imagen.
        check_and_nudge_points(image, &mut points)?;
        for x in (0..max).step_by(2) {
            // Java atrapa la ArrayIndexOutOfBoundsException de get(): a veces,
            // con patrones mal identificados, la transformación se "retuerce"
            // y lleva puntos intermedios fuera aunque los extremos estén
            // dentro.
            match image.try_get(points[x] as i32, points[x + 1] as i32) {
                Some(true) => bits.set((x / 2) as i32, y),
                Some(false) => {}
                None => return Err(DecodeError::NotFound),
            }
        }
    }
    Ok(bits)
}

/// `GridSampler.checkAndNudgePoints`: falla si algún punto de los extremos
/// cae a más de un píxel fuera de la imagen, y mete dentro los que caen
/// justo en el borde. Recorre desde el principio y desde el final hasta el
/// primer punto que no haya hecho falta mover.
fn check_and_nudge_points(image: &BitMatrix, points: &mut [f32]) -> Result<(), DecodeError> {
    let width = image.width();
    let height = image.height();
    // Desde el principio, hasta encontrar puntos que estén bien.
    let mut nudged = true;
    let max_offset = points.len() - 1; // points.len() ha de ser par
    let mut offset = 0;
    while offset < max_offset && nudged {
        nudged = nudge(points, offset, width, height)?;
        offset += 2;
    }
    // Desde el final.
    nudged = true;
    let mut offset = points.len() as isize - 2;
    while offset >= 0 && nudged {
        nudged = nudge(points, offset as usize, width, height)?;
        offset -= 2;
    }
    Ok(())
}

/// Un paso de `checkAndNudgePoints` sobre el punto de `offset`: si se ha
/// movido.
fn nudge(points: &mut [f32], offset: usize, width: i32, height: i32) -> Result<bool, DecodeError> {
    let x = points[offset] as i32;
    let y = points[offset + 1] as i32;
    if x < -1 || x > width || y < -1 || y > height {
        return Err(DecodeError::NotFound);
    }
    let mut nudged = false;
    if x == -1 {
        points[offset] = 0.0;
        nudged = true;
    } else if x == width {
        points[offset] = (width - 1) as f32;
        nudged = true;
    }
    if y == -1 {
        points[offset + 1] = 0.0;
        nudged = true;
    } else if y == height {
        points[offset + 1] = (height - 1) as f32;
        nudged = true;
    }
    Ok(nudged)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Con la identidad desplazada medio píxel se leen los píxeles tal cual.
    #[test]
    fn identity_sampling() {
        let mut image = BitMatrix::square(10);
        for i in 0..10 {
            image.set(i, i);
            image.set(9 - i, i);
        }
        let transform = PerspectiveTransform::quadrilateral_to_quadrilateral(
            0.0, 0.0, 10.0, 0.0, 10.0, 10.0, 0.0, 10.0, 0.0, 0.0, 10.0, 0.0, 10.0, 10.0, 0.0, 10.0,
        );
        let bits = sample_grid(&image, 10, 10, &transform).unwrap();
        assert_eq!(image, bits);
    }

    /// Los extremos a un píxel del borde se mueven dentro; a dos, fallan.
    #[test]
    fn nudging() {
        let image = BitMatrix::new(10, 5);
        let mut points = [-0.5, 5.2, 4.0, 2.0, 10.7, -1.5];
        check_and_nudge_points(&image, &mut points).unwrap();
        // (-0.5, 5.2) trunca a (0, 5): la y está en el borde y pasa a 4; el
        // siguiente, (4, 2), ya está bien y el recorrido para. Desde el
        // final, (10, -1) pasa a (9, 0) y (4, 2) vuelve a parar.
        assert_eq!([-0.5, 4.0, 4.0, 2.0, 9.0, 0.0], points);
        let mut points = [11.0, 0.0, 4.0, 2.0];
        assert_eq!(
            Err(DecodeError::NotFound),
            check_and_nudge_points(&image, &mut points)
        );
    }
}
