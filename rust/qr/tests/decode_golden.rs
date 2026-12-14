// SPDX-License-Identifier: Apache-2.0
//! Lecturas de referencia comprobadas contra ZXing real.
//!
//! `tests/golden/decode/expected.txt` guarda, para cada imagen y cada giro
//! exacto de 0, 90, 180 y 270 grados, lo que devuelve el lector de
//! `apps/mesh` (`MultiFormatReader` con `POSSIBLE_FORMATS=[QR_CODE]` y
//! `TRY_HARDER` sobre `HybridBinarizer(RGBLuminanceSource)`) de ZXing 3.5.4
//! en la JVM: el texto, o la excepción de `QRCodeReader`. Lo escribe
//! `tools/QrDecodeGolden.java`. Esta prueba exige que [`decode_argb`] y
//! [`decode_luminance`] den exactamente lo mismo con cada imagen, fallos
//! incluidos.
//!
//! Las imágenes están en `tests/golden/decode/images/` en PNG: de grises
//! (la luminancia que ve el lector) o RGBA. Las de caja negra de ZXing que no
//! están en el repositorio se generan con `tools/decode-corpus.sh <dir>`; con
//! `UNBOUND_QR_CORPUS=<dir>` la prueba las busca también allí y exige
//! encontrarlas todas.
//!
//! El PNG se lee con un decodificador mínimo (inflate y filtros, sin
//! entrelazado, 8 bits, grises o RGBA) para no añadir dependencias.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use unbound_qr::{DecodeError, decode_argb, decode_luminance};

// ------------------------------------------------------------------ inflate

/// Lector de bits de DEFLATE (el bit menos significativo primero).
struct Bits<'a> {
    data: &'a [u8],
    pos: usize,
    bit: u32,
}

impl Bits<'_> {
    fn bit(&mut self) -> u32 {
        let b = (self.data[self.pos] >> self.bit) & 1;
        self.bit += 1;
        if self.bit == 8 {
            self.bit = 0;
            self.pos += 1;
        }
        u32::from(b)
    }

    fn bits(&mut self, n: u32) -> u32 {
        (0..n).fold(0, |acc, i| acc | (self.bit() << i))
    }

    fn align(&mut self) {
        if self.bit != 0 {
            self.bit = 0;
            self.pos += 1;
        }
    }
}

/// Código de Huffman canónico: cuántos códigos hay de cada longitud y los
/// símbolos ordenados por código.
struct Huffman {
    counts: [u16; 16],
    symbols: Vec<u16>,
}

impl Huffman {
    fn new(lengths: &[u8]) -> Huffman {
        let mut counts = [0u16; 16];
        for &l in lengths {
            counts[usize::from(l)] += 1;
        }
        counts[0] = 0;
        let mut offsets = [0u16; 16];
        for len in 1..15 {
            offsets[len + 1] = offsets[len] + counts[len];
        }
        let mut symbols = vec![0; lengths.len()];
        for (symbol, &l) in lengths.iter().enumerate() {
            if l != 0 {
                symbols[usize::from(offsets[usize::from(l)])] = symbol as u16;
                offsets[usize::from(l)] += 1;
            }
        }
        Huffman { counts, symbols }
    }

    fn decode(&self, bits: &mut Bits<'_>) -> u16 {
        let (mut code, mut first, mut index) = (0i32, 0i32, 0i32);
        for len in 1..16 {
            code |= bits.bit() as i32;
            let count = i32::from(self.counts[len]);
            if code - first < count {
                return self.symbols[(index + code - first) as usize];
            }
            index += count;
            first += count;
            first <<= 1;
            code <<= 1;
        }
        panic!("código de Huffman no válido");
    }
}

const LENGTH_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const LENGTH_EXTRA: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DIST_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DIST_EXTRA: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];

/// Datos zlib: cabecera de 2 bytes y bloques DEFLATE (sin comprobar Adler-32).
fn inflate_zlib(data: &[u8]) -> Vec<u8> {
    assert_eq!(8, data[0] & 0x0F, "zlib: método");
    let mut bits = Bits {
        data: &data[2..],
        pos: 0,
        bit: 0,
    };
    let mut out = Vec::new();
    loop {
        let last = bits.bit() == 1;
        match bits.bits(2) {
            0 => {
                bits.align();
                let d = bits.data;
                let len = usize::from(u16::from_le_bytes([d[bits.pos], d[bits.pos + 1]]));
                bits.pos += 4;
                out.extend_from_slice(&d[bits.pos..bits.pos + len]);
                bits.pos += len;
            }
            1 => {
                let mut lengths = [0u8; 288];
                lengths[..144].fill(8);
                lengths[144..256].fill(9);
                lengths[256..280].fill(7);
                lengths[280..].fill(8);
                let lit = Huffman::new(&lengths);
                let dist = Huffman::new(&[5; 30]);
                inflate_block(&mut bits, &lit, &dist, &mut out);
            }
            2 => {
                let hlit = bits.bits(5) as usize + 257;
                let hdist = bits.bits(5) as usize + 1;
                let hclen = bits.bits(4) as usize + 4;
                const ORDER: [usize; 19] = [
                    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
                ];
                let mut cl = [0u8; 19];
                for &i in &ORDER[..hclen] {
                    cl[i] = bits.bits(3) as u8;
                }
                let clh = Huffman::new(&cl);
                let mut lengths = Vec::with_capacity(hlit + hdist);
                while lengths.len() < hlit + hdist {
                    match clh.decode(&mut bits) {
                        s @ 0..=15 => lengths.push(s as u8),
                        16 => {
                            let prev = *lengths.last().expect("zlib: repetición sin longitud");
                            let n = 3 + bits.bits(2);
                            lengths.extend((0..n).map(|_| prev));
                        }
                        17 => {
                            let n = 3 + bits.bits(3);
                            lengths.extend((0..n).map(|_| 0));
                        }
                        _ => {
                            let n = 11 + bits.bits(7);
                            lengths.extend((0..n).map(|_| 0));
                        }
                    }
                }
                let lit = Huffman::new(&lengths[..hlit]);
                let dist = Huffman::new(&lengths[hlit..]);
                inflate_block(&mut bits, &lit, &dist, &mut out);
            }
            _ => panic!("zlib: tipo de bloque"),
        }
        if last {
            return out;
        }
    }
}

fn inflate_block(bits: &mut Bits<'_>, lit: &Huffman, dist: &Huffman, out: &mut Vec<u8>) {
    loop {
        let symbol = usize::from(lit.decode(bits));
        match symbol {
            0..=255 => out.push(symbol as u8),
            256 => return,
            _ => {
                let i = symbol - 257;
                let len =
                    usize::from(LENGTH_BASE[i]) + bits.bits(u32::from(LENGTH_EXTRA[i])) as usize;
                let d = usize::from(dist.decode(bits));
                let back = usize::from(DIST_BASE[d]) + bits.bits(u32::from(DIST_EXTRA[d])) as usize;
                let start = out.len() - back;
                for k in 0..len {
                    out.push(out[start + k]);
                }
            }
        }
    }
}

// ---------------------------------------------------------------------- PNG

/// Píxeles de un PNG: luminancia (grises) o ARGB.
enum Pixels {
    Gray(Vec<u8>),
    Argb(Vec<u32>),
}

struct Image {
    width: usize,
    height: usize,
    pixels: Pixels,
}

fn be32(b: &[u8]) -> u32 {
    u32::from_be_bytes([b[0], b[1], b[2], b[3]])
}

fn read_png(bytes: &[u8]) -> Image {
    assert_eq!(b"\x89PNG\r\n\x1a\n", &bytes[..8], "no es PNG");
    let mut pos = 8;
    let (mut width, mut height, mut color_type) = (0, 0, 0);
    let mut idat = Vec::new();
    while pos < bytes.len() {
        let len = be32(&bytes[pos..]) as usize;
        let kind = &bytes[pos + 4..pos + 8];
        let data = &bytes[pos + 8..pos + 8 + len];
        match kind {
            b"IHDR" => {
                width = be32(data) as usize;
                height = be32(&data[4..]) as usize;
                assert_eq!(8, data[8], "PNG: solo 8 bits");
                color_type = data[9];
                assert_eq!(0, data[12], "PNG: sin entrelazado");
            }
            b"IDAT" => idat.extend_from_slice(data),
            b"IEND" => break,
            _ => {}
        }
        pos += 12 + len;
    }
    let bpp = match color_type {
        0 => 1,
        6 => 4,
        _ => panic!("PNG: tipo de color {color_type}"),
    };
    let raw = inflate_zlib(&idat);
    let stride = width * bpp;
    assert_eq!(height * (stride + 1), raw.len(), "PNG: tamaño");
    let mut img = vec![0u8; height * stride];
    for y in 0..height {
        let filter = raw[y * (stride + 1)];
        let line = &raw[y * (stride + 1) + 1..(y + 1) * (stride + 1)];
        for x in 0..stride {
            let a = if x >= bpp {
                img[y * stride + x - bpp]
            } else {
                0
            };
            let b = if y > 0 { img[(y - 1) * stride + x] } else { 0 };
            let c = if x >= bpp && y > 0 {
                img[(y - 1) * stride + x - bpp]
            } else {
                0
            };
            let predictor = match filter {
                0 => 0,
                1 => a,
                2 => b,
                3 => ((u16::from(a) + u16::from(b)) / 2) as u8,
                4 => {
                    let p = i16::from(a) + i16::from(b) - i16::from(c);
                    let (pa, pb, pc) = (
                        (p - i16::from(a)).abs(),
                        (p - i16::from(b)).abs(),
                        (p - i16::from(c)).abs(),
                    );
                    if pa <= pb && pa <= pc {
                        a
                    } else if pb <= pc {
                        b
                    } else {
                        c
                    }
                }
                _ => panic!("PNG: filtro {filter}"),
            };
            img[y * stride + x] = line[x].wrapping_add(predictor);
        }
    }
    let pixels = if bpp == 1 {
        Pixels::Gray(img)
    } else {
        Pixels::Argb(
            img.as_chunks::<4>()
                .0
                .iter()
                .map(|p| u32::from_be_bytes([p[3], p[0], p[1], p[2]]))
                .collect(),
        )
    };
    Image {
        width,
        height,
        pixels,
    }
}

// ------------------------------------------------------------------- prueba

/// Giro exacto de `r` cuartos de vuelta en sentido horario (el mismo que
/// `QrDecodeGolden.rotate`).
fn rotate<T: Copy>(px: &[T], w: usize, h: usize, r: u32) -> Vec<T> {
    let (nw, nh) = if r.is_multiple_of(2) { (w, h) } else { (h, w) };
    let mut out = Vec::with_capacity(px.len());
    for y in 0..nh {
        for x in 0..nw {
            let (sx, sy) = match r {
                0 => (x, y),
                1 => (y, h - 1 - x),
                2 => (w - 1 - x, h - 1 - y),
                _ => (w - 1 - y, x),
            };
            out.push(px[sy * w + sx]);
        }
    }
    out
}

/// El resultado como en `expected.txt`.
fn describe(result: Result<String, DecodeError>) -> String {
    match result {
        Ok(text) => {
            let mut s = String::from("text ");
            for b in text.as_bytes() {
                write!(s, "{b:02x}").unwrap();
            }
            s
        }
        Err(e) => e.to_string(),
    }
}

/// Una lectura esperada: giro, tamaño tras el giro y resultado.
struct Case {
    rotation: u32,
    width: usize,
    height: usize,
    result: String,
}

fn golden_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/decode")
}

fn load_expected() -> BTreeMap<String, Vec<Case>> {
    let text = std::fs::read_to_string(golden_dir().join("expected.txt"))
        .expect("falta tests/golden/decode/expected.txt");
    let mut map: BTreeMap<String, Vec<Case>> = BTreeMap::new();
    for line in text
        .lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
    {
        let mut f = line.splitn(5, ' ');
        let name = f.next().unwrap().to_string();
        let case = Case {
            rotation: f.next().unwrap().parse().unwrap(),
            width: f.next().unwrap().parse().unwrap(),
            height: f.next().unwrap().parse().unwrap(),
            result: f.next().unwrap().to_string(),
        };
        map.entry(name).or_default().push(case);
    }
    map
}

/// Lee una imagen con sus giros y devuelve las diferencias con ZXing.
fn check_image(path: &Path, name: &str, cases: &[Case]) -> Vec<String> {
    let image = read_png(&std::fs::read(path).unwrap());
    let mut diffs = Vec::new();
    for case in cases {
        let (w, h) = if case.rotation % 2 == 0 {
            (image.width, image.height)
        } else {
            (image.height, image.width)
        };
        assert_eq!((case.width, case.height), (w, h), "{name}: tamaño");
        let got = match &image.pixels {
            Pixels::Gray(lum) => {
                let lum = rotate(lum, image.width, image.height, case.rotation);
                let got = describe(decode_luminance(w, h, &lum));
                if case.rotation == 0 {
                    // La misma imagen en ARGB (gris opaco) da lo mismo.
                    let argb: Vec<u32> = lum
                        .iter()
                        .map(|&l| 0xFF00_0000 | (u32::from(l) * 0x01_0101))
                        .collect();
                    let via_argb = describe(decode_argb(w, h, &argb));
                    if via_argb != got {
                        diffs.push(format!(
                            "{name}: decode_argb {via_argb} != decode_luminance {got}"
                        ));
                    }
                }
                got
            }
            Pixels::Argb(argb) => describe(decode_argb(
                w,
                h,
                &rotate(argb, image.width, image.height, case.rotation),
            )),
        };
        if got != case.result {
            diffs.push(format!(
                "{name} giro {}: ZXing «{}», unbound-qr «{}»",
                case.rotation, case.result, got
            ));
        }
    }
    diffs
}

#[test]
fn same_results_as_zxing() {
    let expected = load_expected();
    let images = golden_dir().join("images");
    let corpus = std::env::var_os("UNBOUND_QR_CORPUS").map(PathBuf::from);

    // Las imágenes que hay, en el repositorio o en el corpus completo.
    let mut found = Vec::new();
    let mut missing = Vec::new();
    for (name, cases) in &expected {
        let local = images.join(name);
        let path = if local.exists() {
            Some(local)
        } else {
            corpus.as_ref().map(|c| c.join(name)).filter(|p| p.exists())
        };
        match path {
            Some(p) => found.push((p, name.as_str(), cases.as_slice())),
            None => missing.push(name.as_str()),
        }
    }
    if corpus.is_some() {
        assert!(
            missing.is_empty(),
            "faltan en UNBOUND_QR_CORPUS: {missing:?}"
        );
    }
    assert!(!found.is_empty(), "no hay imágenes en {}", images.display());

    // En paralelo: en depuración, cada lectura tarda.
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let next = std::sync::atomic::AtomicUsize::new(0);
    let diffs: Vec<String> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                scope.spawn(|| {
                    let mut diffs = Vec::new();
                    loop {
                        let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some((path, name, cases)) = found.get(i) else {
                            break;
                        };
                        diffs.extend(check_image(path, name, cases));
                    }
                    diffs
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|w| w.join().unwrap())
            .collect()
    });

    let decodes: usize = found.iter().map(|(_, _, cases)| cases.len()).sum();
    let mut by_result: BTreeMap<&str, usize> = BTreeMap::new();
    for (_, _, cases) in &found {
        for case in cases.iter() {
            let key = if case.result.starts_with("text ") {
                "text"
            } else {
                case.result.as_str()
            };
            *by_result.entry(key).or_default() += 1;
        }
    }
    println!(
        "{} imágenes ({} sin corpus completo), {} lecturas: {:?}; {} distintas de ZXing",
        found.len(),
        missing.len(),
        decodes,
        by_result,
        diffs.len()
    );
    assert!(
        diffs.is_empty(),
        "{} lecturas distintas de ZXing:\n{}",
        diffs.len(),
        diffs.join("\n")
    );
}
