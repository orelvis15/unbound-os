// SPDX-License-Identifier: Apache-2.0
// Port de ZXing 3.5.4 (Copyright 2009 ZXing authors, Apache-2.0):
// com/google/zxing/RGBLuminanceSource.java, GrayscaleLuminanceSource.java,
// common/GlobalHistogramBinarizer.java y common/HybridBinarizer.java.
//! De píxeles a luminancia y de luminancia a una matriz de bits.
//!
//! Solo el camino de `BinaryBitmap.getBlackMatrix()` con un
//! `HybridBinarizer` sobre un `RGBLuminanceSource` (o sobre una luminancia
//! ya calculada): sin recortes, giros ni `getBlackRow` (son de los lectores
//! 1D).

use crate::DecodeError;
use crate::bit_matrix::BitMatrix;

/// `RGBLuminanceSource.toGrayscale`: la luminancia de cada píxel ARGB
/// (`0xAARRGGBB`) es `(r + 2g + b) / 4`. El canal alfa no cuenta.
pub(crate) fn argb_to_luminance(pixels: &[u32]) -> Vec<u8> {
    pixels.iter().map(|&pixel| luminance(pixel)).collect()
}

/// Como [`argb_to_luminance`], con cada píxel en 4 bytes little-endian (lo
/// que deja un `IntBuffer` de Java con `ByteOrder.LITTLE_ENDIAN`).
pub(crate) fn argb_le_to_luminance(bytes: &[u8]) -> Vec<u8> {
    bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&c| luminance(u32::from_le_bytes(c)))
        .collect()
}

fn luminance(pixel: u32) -> u8 {
    let r = (pixel >> 16) & 0xff; // rojo
    let g2 = (pixel >> 7) & 0x1fe; // 2 * verde
    let b = pixel & 0xff; // azul
    // Media que favorece el verde, sin multiplicar.
    ((r + g2 + b) / 4) as u8
}

/// Una imagen en luminancia de 8 bits, por filas (`GrayscaleLuminanceSource`
/// sin recorte: `getRow` y `getMatrix` son los propios bytes).
pub(crate) struct LuminanceSource<'a> {
    luminances: &'a [u8],
    width: i32,
    height: i32,
}

impl<'a> LuminanceSource<'a> {
    /// `luminances` tiene al menos `width * height` bytes.
    pub(crate) fn new(luminances: &'a [u8], width: i32, height: i32) -> LuminanceSource<'a> {
        debug_assert!(luminances.len() >= width as usize * height as usize);
        LuminanceSource {
            luminances,
            width,
            height,
        }
    }

    /// `getRow(y)`.
    fn row(&self, y: i32) -> &[u8] {
        let start = y as usize * self.width as usize;
        &self.luminances[start..start + self.width as usize]
    }
}

const LUMINANCE_BITS: u32 = 5;
const LUMINANCE_SHIFT: u32 = 8 - LUMINANCE_BITS;
const LUMINANCE_BUCKETS: usize = 1 << LUMINANCE_BITS;

/// `GlobalHistogramBinarizer.getBlackMatrix()`: un único umbral para toda la
/// imagen, sacado del histograma de cuatro filas.
///
/// Java lanza `IllegalArgumentException` (al crear la `BitMatrix`) si la
/// imagen no tiene píxeles; los llamadores lo descartan antes.
pub(crate) fn global_histogram_black_matrix(
    source: &LuminanceSource<'_>,
) -> Result<BitMatrix, DecodeError> {
    let width = source.width;
    let height = source.height;
    let mut matrix = BitMatrix::new(width, height);

    // Histograma rápido con cuatro filas de la imagen. En las pruebas de caja
    // negra resultó más robusto que la diagonal que se usaba antes.
    let mut local_buckets = [0i32; LUMINANCE_BUCKETS];
    for y in 1..5 {
        let row = height * y / 5;
        let local_luminances = source.row(row);
        let right = (width * 4) / 5;
        for x in width / 5..right {
            let pixel = local_luminances[x as usize];
            local_buckets[(pixel >> LUMINANCE_SHIFT) as usize] += 1;
        }
    }
    let black_point = estimate_black_point(&local_buckets)?;

    // La imagen entera solo se lee si el punto negro sale bien.
    let local_luminances = source.luminances;
    for y in 0..height {
        let offset = y as usize * width as usize;
        for x in 0..width {
            let pixel = i32::from(local_luminances[offset + x as usize]);
            if pixel < black_point {
                matrix.set(x, y);
            }
        }
    }

    Ok(matrix)
}

/// `GlobalHistogramBinarizer.estimateBlackPoint`. Los productos van con la
/// aritmética circular de `int`, como en Java.
fn estimate_black_point(buckets: &[i32; LUMINANCE_BUCKETS]) -> Result<i32, DecodeError> {
    // El pico más alto del histograma.
    let num_buckets = buckets.len() as i32;
    let mut max_bucket_count = 0;
    let mut first_peak = 0i32;
    let mut first_peak_size = 0;
    for x in 0..num_buckets {
        if buckets[x as usize] > first_peak_size {
            first_peak = x;
            first_peak_size = buckets[x as usize];
        }
        if buckets[x as usize] > max_bucket_count {
            max_bucket_count = buckets[x as usize];
        }
    }

    // El segundo pico, que esté algo lejos del primero.
    let mut second_peak = 0i32;
    let mut second_peak_score = 0i32;
    for x in 0..num_buckets {
        let distance_to_biggest = x - first_peak;
        // Se favorecen los picos lejanos multiplicando por la distancia al
        // cuadrado.
        let score = buckets[x as usize]
            .wrapping_mul(distance_to_biggest)
            .wrapping_mul(distance_to_biggest);
        if score > second_peak_score {
            second_peak = x;
            second_peak_score = score;
        }
    }

    // first_peak ha de ser el pico negro.
    if first_peak > second_peak {
        std::mem::swap(&mut first_peak, &mut second_peak);
    }

    // Con muy poco contraste no hay un punto negro con sentido: mejor fallar
    // que arriesgarse a un falso positivo.
    if second_peak - first_peak <= num_buckets / 16 {
        return Err(DecodeError::NotFound);
    }

    // Un valle bajo entre los dos, más cerca del pico blanco.
    let mut best_valley = second_peak - 1;
    let mut best_valley_score = -1;
    let mut x = second_peak - 1;
    while x > first_peak {
        let from_first = x - first_peak;
        let score = from_first
            .wrapping_mul(from_first)
            .wrapping_mul(second_peak - x)
            .wrapping_mul(max_bucket_count - buckets[x as usize]);
        if score > best_valley_score {
            best_valley = x;
            best_valley_score = score;
        }
        x -= 1;
    }

    Ok(best_valley << LUMINANCE_SHIFT)
}

// HybridBinarizer usa bloques de 8x8 píxeles y mira 5x5 bloques alrededor de
// cada uno: es la menor dimensión que acepta.
const BLOCK_SIZE_POWER: u32 = 3;
const BLOCK_SIZE: i32 = 1 << BLOCK_SIZE_POWER;
const BLOCK_SIZE_MASK: i32 = BLOCK_SIZE - 1;
const MINIMUM_DIMENSION: i32 = BLOCK_SIZE * 5;
const MIN_DYNAMIC_RANGE: i32 = 24;

/// `HybridBinarizer.getBlackMatrix()`: umbral local por bloques de 8x8
/// (media de los puntos negros de los 5x5 bloques de alrededor). Con
/// imágenes de menos de 40 píxeles de ancho o de alto usa
/// [`global_histogram_black_matrix`].
pub(crate) fn hybrid_black_matrix(source: &LuminanceSource<'_>) -> Result<BitMatrix, DecodeError> {
    let width = source.width;
    let height = source.height;
    if width >= MINIMUM_DIMENSION && height >= MINIMUM_DIMENSION {
        let luminances = source.luminances;
        let mut sub_width = width >> BLOCK_SIZE_POWER;
        if (width & BLOCK_SIZE_MASK) != 0 {
            sub_width += 1;
        }
        let mut sub_height = height >> BLOCK_SIZE_POWER;
        if (height & BLOCK_SIZE_MASK) != 0 {
            sub_height += 1;
        }
        let black_points = calculate_black_points(luminances, sub_width, sub_height, width, height);

        let mut new_matrix = BitMatrix::new(width, height);
        calculate_threshold_for_block(
            luminances,
            sub_width,
            sub_height,
            width,
            height,
            &black_points,
            &mut new_matrix,
        );
        Ok(new_matrix)
    } else {
        // Imagen demasiado pequeña: el histograma global.
        global_histogram_black_matrix(source)
    }
}

/// `calculateThresholdForBlock`: umbraliza cada bloque con la media de los
/// puntos negros de los 5x5 bloques de alrededor.
fn calculate_threshold_for_block(
    luminances: &[u8],
    sub_width: i32,
    sub_height: i32,
    width: i32,
    height: i32,
    black_points: &[Vec<i32>],
    matrix: &mut BitMatrix,
) {
    let max_y_offset = height - BLOCK_SIZE;
    let max_x_offset = width - BLOCK_SIZE;
    for y in 0..sub_height {
        let mut yoffset = y << BLOCK_SIZE_POWER;
        if yoffset > max_y_offset {
            yoffset = max_y_offset;
        }
        let top = cap(y, sub_height - 3);
        for x in 0..sub_width {
            let mut xoffset = x << BLOCK_SIZE_POWER;
            if xoffset > max_x_offset {
                xoffset = max_x_offset;
            }
            let left = cap(x, sub_width - 3) as usize;
            let mut sum = 0;
            for z in -2..=2 {
                let black_row = &black_points[(top + z) as usize];
                sum += black_row[left - 2]
                    + black_row[left - 1]
                    + black_row[left]
                    + black_row[left + 1]
                    + black_row[left + 2];
            }
            let average = sum / 25;
            threshold_block(luminances, xoffset, yoffset, average, width, matrix);
        }
    }
}

fn cap(value: i32, max: i32) -> i32 {
    if value < 2 { 2 } else { value.min(max) }
}

/// `thresholdBlock`: un bloque de 8x8 con un umbral dado.
fn threshold_block(
    luminances: &[u8],
    xoffset: i32,
    yoffset: i32,
    threshold: i32,
    stride: i32,
    matrix: &mut BitMatrix,
) {
    let mut offset = (yoffset * stride + xoffset) as usize;
    for y in 0..BLOCK_SIZE {
        for x in 0..BLOCK_SIZE {
            // Con <=, los píxeles a 0 son negros aunque el umbral sea 0.
            if i32::from(luminances[offset + x as usize]) <= threshold {
                matrix.set(xoffset + x, yoffset + y);
            }
        }
        offset += stride as usize;
    }
}

/// `calculateBlackPoints`: un punto negro por bloque de 8x8. Bloques con
/// poco contraste se suponen fondo claro, salvo que los vecinos ya
/// calculados digan otra cosa.
fn calculate_black_points(
    luminances: &[u8],
    sub_width: i32,
    sub_height: i32,
    width: i32,
    height: i32,
) -> Vec<Vec<i32>> {
    let max_y_offset = height - BLOCK_SIZE;
    let max_x_offset = width - BLOCK_SIZE;
    let mut black_points = vec![vec![0i32; sub_width as usize]; sub_height as usize];
    for y in 0..sub_height {
        let mut yoffset = y << BLOCK_SIZE_POWER;
        if yoffset > max_y_offset {
            yoffset = max_y_offset;
        }
        for x in 0..sub_width {
            let mut xoffset = x << BLOCK_SIZE_POWER;
            if xoffset > max_x_offset {
                xoffset = max_x_offset;
            }
            let mut sum = 0i32;
            let mut min = 0xFF;
            let mut max = 0;
            let mut offset = (yoffset * width + xoffset) as usize;
            let mut yy = 0;
            while yy < BLOCK_SIZE {
                for xx in 0..BLOCK_SIZE as usize {
                    let pixel = i32::from(luminances[offset + xx]);
                    sum += pixel;
                    // Aún buscando buen contraste.
                    if pixel < min {
                        min = pixel;
                    }
                    if pixel > max {
                        max = pixel;
                    }
                }
                // Una vez alcanzado el rango dinámico, el resto de filas solo
                // se suma.
                if max - min > MIN_DYNAMIC_RANGE {
                    yy += 1;
                    offset += width as usize;
                    while yy < BLOCK_SIZE {
                        for xx in 0..BLOCK_SIZE as usize {
                            sum += i32::from(luminances[offset + xx]);
                        }
                        yy += 1;
                        offset += width as usize;
                    }
                }
                yy += 1;
                offset += width as usize;
            }

            // Por defecto, la media del bloque.
            let mut average = sum >> (BLOCK_SIZE_POWER * 2);
            if max - min <= MIN_DYNAMIC_RANGE {
                // Poco contraste: o todo claro o todo oscuro. La media
                // partiría el ruido en blanco y negro.
                //
                // Se supone fondo claro: sin estimación local del nivel
                // oscuro, la mitad del mínimo.
                average = min / 2;

                if y > 0 && x > 0 {
                    // Con vecinos ya calculados, se corrige la suposición:
                    // un código oscuro siempre está rodeado de algo de fondo
                    // claro con buenas estimaciones, y el punto negro de los
                    // bordes vale para el interior.
                    //
                    // (min < bp) es arbitrario, pero funciona mejor que lo
                    // demás que se probó.
                    let (xu, yu) = (x as usize, y as usize);
                    let average_neighbor_black_point = (black_points[yu - 1][xu]
                        + (2 * black_points[yu][xu - 1])
                        + black_points[yu - 1][xu - 1])
                        / 4;
                    if min < average_neighbor_black_point {
                        average = average_neighbor_black_point;
                    }
                }
            }
            black_points[y as usize][x as usize] = average;
        }
    }
    black_points
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn luminance_formula() {
        assert_eq!(
            vec![0, 255, 63, 127, 63, 255, 18],
            argb_to_luminance(&[
                0xFF00_0000, // negro
                0xFFFF_FFFF, // blanco: (255 + 510 + 255) / 4
                0xFFFF_0000, // rojo: 255 / 4
                0xFF00_FF00, // verde: 510 / 4
                0x0000_00FF, // azul, alfa 0: el alfa no cuenta
                0x00FF_FFFF, // blanco transparente
                0x8010_1410, // (16 + 2 * 20 + 16) / 4
            ])
        );
    }

    #[test]
    fn little_endian_bytes_give_the_same_luminance() {
        let px = [
            0xFF00_0000u32,
            0xFFFF_FFFF,
            0xFFFF_0000,
            0xFF00_FF00,
            0x0000_00FF,
            0x00FF_FFFF,
            0x8010_1410,
        ];
        let bytes: Vec<u8> = px.iter().flat_map(|p| p.to_le_bytes()).collect();
        assert_eq!(argb_to_luminance(&px), argb_le_to_luminance(&bytes));
    }

    #[test]
    fn estimate_black_point_cases() {
        // Un único pico: el segundo es el cubo 0 (puntuación 0). Si está a
        // más de 2 cubos, sale un umbral entre los dos…
        let mut buckets = [0; LUMINANCE_BUCKETS];
        buckets[10] = 100;
        assert_eq!(Ok(7 << LUMINANCE_SHIFT), estimate_black_point(&buckets));
        // … y si no, falta contraste: falla.
        buckets[10] = 0;
        buckets[1] = 100;
        assert_eq!(Err(DecodeError::NotFound), estimate_black_point(&buckets));
        // Dos picos (negro en 2, blanco en 28): el valle maximiza
        // (x - 2)² (28 - x), en x = 19.
        buckets[1] = 0;
        buckets[2] = 50;
        buckets[28] = 100;
        let black_point = estimate_black_point(&buckets).unwrap();
        assert_eq!(19 << LUMINANCE_SHIFT, black_point);
    }

    /// Una imagen de 48x48 mitad negra, mitad blanca: el umbral local la
    /// separa igual que el global.
    #[test]
    fn hybrid_and_global_agree_on_simple_image() {
        let (w, h) = (48, 48);
        let mut lum = vec![230u8; w * h];
        for y in 0..h {
            for x in 0..w / 2 {
                lum[y * w + x] = 20;
            }
        }
        let source = LuminanceSource::new(&lum, w as i32, h as i32);
        let hybrid = hybrid_black_matrix(&source).unwrap();
        let global = global_histogram_black_matrix(&source).unwrap();
        for y in 0..h as i32 {
            for x in 0..w as i32 {
                assert_eq!(x < 24, hybrid.get(x, y), "({x}, {y})");
                assert_eq!(x < 24, global.get(x, y), "({x}, {y})");
            }
        }
    }
}
