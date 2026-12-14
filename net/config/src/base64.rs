//! `java.util.Base64.getDecoder().decode(String)` (alfabeto estándar, RFC 4648).
//!
//! Reglas de la JDK que cambian el resultado respecto a otros decodificadores:
//! el relleno `=` es opcional, pero si aparece tiene que estar completo y al
//! final; los bits sobrantes de la última unidad se ignoran (no se exige
//! forma canónica); una entrada de un solo carácter es un error; y la cadena
//! se pasa antes a ISO-8859-1, así que cualquier carácter fuera de Latin-1 se
//! convierte en `?` y hace fallar la decodificación.

/// Valor de cada carácter del alfabeto; -1 si no pertenece; -2 para `=`.
fn value(b: u8) -> i32 {
    match b {
        b'A'..=b'Z' => i32::from(b - b'A'),
        b'a'..=b'z' => i32::from(b - b'a') + 26,
        b'0'..=b'9' => i32::from(b - b'0') + 52,
        b'+' => 62,
        b'/' => 63,
        b'=' => -2,
        _ => -1,
    }
}

/// Decodifica como `Base64.getDecoder().decode(src)`. `None` equivale a la
/// `IllegalArgumentException` de Java.
pub fn decode(src: &[u16]) -> Option<Vec<u8>> {
    // String.getBytes(ISO_8859_1): lo que no cabe en un octeto pasa a '?',
    // que no es Base64, así que basta con rechazarlo.
    let bytes: Vec<u8> = src
        .iter()
        .map(|&c| u8::try_from(c).ok())
        .collect::<Option<Vec<u8>>>()?;
    decode_bytes(&bytes)
}

/// `Base64.getDecoder().decode(byte[])`.
pub fn decode_bytes(src: &[u8]) -> Option<Vec<u8>> {
    let sl = src.len();
    if sl == 0 {
        return Some(Vec::new());
    }
    if sl < 2 {
        return None;
    }
    let mut dst = Vec::with_capacity(sl / 4 * 3 + 3);
    let mut sp = 0;
    let mut bits: u32 = 0;
    let mut shiftto: i32 = 18;
    while sp < sl {
        let b = value(src[sp]);
        sp += 1;
        if b < 0 {
            if b == -2 {
                // =     shiftto==18: relleno innecesario
                // x=    shiftto==12: una sola x colgando
                // xx=   shiftto==6 al final: falta el último =
                // xx=y  shiftto==6: lo último no es =
                if (shiftto == 6
                    && (sp == sl || {
                        let next = src[sp];
                        sp += 1;
                        next != b'='
                    }))
                    || shiftto == 18
                {
                    return None;
                }
                break;
            }
            return None;
        }
        bits |= (b as u32) << shiftto;
        shiftto -= 6;
        if shiftto < 0 {
            dst.push((bits >> 16) as u8);
            dst.push((bits >> 8) as u8);
            dst.push(bits as u8);
            shiftto = 18;
            bits = 0;
        }
    }
    match shiftto {
        6 => dst.push((bits >> 16) as u8),
        0 => {
            dst.push((bits >> 16) as u8);
            dst.push((bits >> 8) as u8);
        }
        12 => return None,
        _ => {}
    }
    // Tras el relleno no puede quedar nada.
    if sp < sl {
        return None;
    }
    Some(dst)
}

#[cfg(test)]
mod tests {
    use super::*;
    use unbound_policy::jlang::utf16;

    fn d(s: &str) -> Option<Vec<u8>> {
        decode(&utf16(s))
    }

    #[test]
    fn jdk_padding_rules() {
        assert_eq!(d(""), Some(vec![]));
        assert_eq!(d("QQ"), Some(b"A".to_vec()));
        assert_eq!(d("QQ=="), Some(b"A".to_vec()));
        assert_eq!(d("QQ="), None);
        assert_eq!(d("QUI"), Some(b"AB".to_vec()));
        assert_eq!(d("QUI="), Some(b"AB".to_vec()));
        assert_eq!(d("Q"), None);
        assert_eq!(d("QUJDR"), None);
        assert_eq!(d("="), None);
        assert_eq!(d("=="), None);
        assert_eq!(d("QUJD=="), None);
        assert_eq!(d("QQ==QQ"), None);
        assert_eq!(d("A=AA"), None);
        // Bits sobrantes no canónicos: se aceptan.
        assert_eq!(d("QR=="), Some(b"A".to_vec()));
        assert_eq!(d("QU JD"), None);
        assert_eq!(d("QUJ\u{0100}"), None);
        assert_eq!(d("@@@"), None);
    }
}
