//! Lo que hace la app de malla con una tarjeta: el QR que dibuja el
//! codificador, convertido en píxeles ARGB como los de `Bitmap.getPixels`,
//! se vuelve a leer igual por las dos entradas del lector.

use unbound_qr::{EcLevel, decode_argb, decode_argb_le, encode};

fn render(text: &str, module: usize, margin: usize) -> (usize, Vec<u32>) {
    let qr = encode(text, EcLevel::M).unwrap();
    let side = qr.size_with_margin(margin) * module;
    let mut px = vec![0u32; side * side];
    for y in 0..side {
        for x in 0..side {
            let dark = qr.dark_with_margin(margin, x / module, y / module);
            px[y * side + x] = if dark { 0xFF00_0000 } else { 0xFFFF_FFFF };
        }
    }
    (side, px)
}

#[test]
fn a_contact_card_reads_back_through_both_entry_points() {
    let url = "neomambi://contact?p=00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff\
               &k=ffeeddccbbaa99887766554433221100ffeeddccbbaa99887766554433221100&n=Ana%20%C3%91";
    for module in [3, 5, 8] {
        let (side, px) = render(url, module, 2);
        let bytes: Vec<u8> = px.iter().flat_map(|p| p.to_le_bytes()).collect();
        assert_eq!(decode_argb(side, side, &px).as_deref(), Ok(url));
        assert_eq!(decode_argb_le(side, side, &bytes).as_deref(), Ok(url));
    }
}

#[test]
fn an_image_without_a_code_is_not_found() {
    let px = vec![0xFFu8; 200 * 200 * 4];
    assert_eq!(
        decode_argb_le(200, 200, &px),
        Err(unbound_qr::DecodeError::NotFound)
    );
}

#[test]
#[should_panic(expected = "faltan píxeles")]
fn short_pixel_data_panics_like_java() {
    let _ = decode_argb_le(10, 10, &[0; 399]);
}
