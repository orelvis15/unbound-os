//! Claves WireGuard generadas en el dispositivo (§5.2: clave única por
//! equipo; la privada nunca sale del teléfono).

use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use gotatun::x25519::{PublicKey, StaticSecret};
use zeroize::Zeroizing;

/// Aplica el «clamping» de Curve25519 que hace `wg genkey`.
fn clamp(k: &mut [u8; 32]) {
    k[0] &= 248;
    k[31] &= 127;
    k[31] |= 64;
}

/// Genera un par de claves con el generador del sistema operativo.
///
/// Devuelve (privada, pública) en base64 estándar, formato de `wg`.
pub fn generate_keypair() -> Result<(Zeroizing<String>, String), getrandom::Error> {
    let mut secret = Zeroizing::new([0u8; 32]);
    getrandom::fill(secret.as_mut())?;
    clamp(&mut secret);
    let public = public_from_bytes(&secret);
    Ok((Zeroizing::new(STANDARD.encode(secret.as_ref())), public))
}

fn public_from_bytes(secret: &[u8; 32]) -> String {
    let s = StaticSecret::from(*secret);
    STANDARD.encode(PublicKey::from(&s).as_bytes())
}

/// Clave pública de una privada en base64, o `None` si la entrada no es
/// una clave de 32 octetos.
pub fn public_key_of(private_b64: &str) -> Option<String> {
    let raw = Zeroizing::new(STANDARD.decode(private_b64.trim()).ok()?);
    if raw.len() != 32 {
        return None;
    }
    let mut k = Zeroizing::new([0u8; 32]);
    k.copy_from_slice(&raw);
    if k.iter().all(|b| *b == 0) {
        return None;
    }
    Some(public_from_bytes(&k))
}

/// JSON de `NativeEngine.wgKeypair`.
pub fn keypair_json() -> Option<String> {
    let (private, public) = generate_keypair().ok()?;
    // Construido a mano para no dejar copias de la privada en estructuras
    // intermedias de serde.
    let mut out = Zeroizing::new(String::with_capacity(120));
    out.push_str("{\"private_key\":\"");
    out.push_str(&private);
    out.push_str("\",\"public_key\":\"");
    out.push_str(&public);
    out.push_str("\"}");
    Some(out.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keypair_is_clamped_and_consistent() {
        let (private, public) = generate_keypair().unwrap();
        let raw = STANDARD.decode(private.as_bytes()).unwrap();
        assert_eq!(raw.len(), 32);
        assert_eq!(raw[0] & 7, 0);
        assert_eq!(raw[31] & 0x80, 0);
        assert_eq!(raw[31] & 0x40, 0x40);
        assert_eq!(STANDARD.decode(&public).unwrap().len(), 32);
        assert_eq!(public_key_of(&private).as_deref(), Some(public.as_str()));
    }

    #[test]
    fn keypairs_are_unique() {
        let a = generate_keypair().unwrap();
        let b = generate_keypair().unwrap();
        assert_ne!(*a.0, *b.0);
        assert_ne!(a.1, b.1);
    }

    #[test]
    fn known_vector_rfc7748() {
        // RFC 7748 §6.1: clave privada de Alice y su pública.
        let alice = hex("77076d0a7318a57d3c16c17251b26645df4c2f87ebc0992ab177fba51db92c2a");
        let expected = hex("8520f0098930a754748b7ddcb43ef75a0dbf3a0d26381af4eba4a98eaa9b4e6a");
        let got = public_key_of(&STANDARD.encode(alice)).unwrap();
        assert_eq!(STANDARD.decode(got).unwrap(), expected);
    }

    #[test]
    fn invalid_private_keys() {
        assert_eq!(public_key_of(""), None);
        assert_eq!(public_key_of("no es base64!"), None);
        assert_eq!(public_key_of(&STANDARD.encode([1u8; 31])), None);
        assert_eq!(public_key_of(&STANDARD.encode([1u8; 33])), None);
        assert_eq!(public_key_of(&STANDARD.encode([0u8; 32])), None);
    }

    #[test]
    fn json_shape() {
        let j = keypair_json().unwrap();
        let v: serde_json::Value = serde_json::from_str(&j).unwrap();
        let private = v["private_key"].as_str().unwrap();
        let public = v["public_key"].as_str().unwrap();
        assert_eq!(public_key_of(private).as_deref(), Some(public));
        assert_eq!(v.as_object().unwrap().len(), 2);
    }

    fn hex(s: &str) -> Vec<u8> {
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
            .collect()
    }
}
