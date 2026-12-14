//! Paquete de configuración de transportes firmado: puerto de
//! `core/ConfigBundle.java`.
//!
//! ```text
//! {
//!   "format": "unbound-bundle/1",
//!   "key_id": "lab-2026",
//!   "payload": "<base64 del JSON>",
//!   "signature": "<base64 ECDSA P-256 SHA-256 DER>"
//! }
//! ```
//!
//! La firma cubre `"unbound-bundle/1\n" || bytes del payload`. Cada camino de
//! rechazo devuelve el mismo [`Error`] y el mismo mensaje que Java, en el
//! mismo orden de comprobación: tamaño, JSON exterior, formato, `key_id`,
//! clave de confianza, Base64, clave P-256, firma, JSON interior, contenido y
//! vigencia.
//!
//! # Firma
//!
//! Java usa `SHA256withECDSA` de SunEC. Aquí la verificación la hace `ring`
//! (`ECDSA_P256_SHA256_FIXED`), y lo que rodea a la verificación se copia de
//! la JDK 21 para decidir igual con firmas raras:
//!
//! - la firma DER se decodifica con las reglas estrictas de
//!   `ECUtil.decodeSignature` (sin longitud indefinida ni longitudes
//!   redundantes, enteros sin ceros de más, nada detrás), pero un entero con
//!   el bit alto activo se lee sin signo, como hace la JDK;
//! - `r` y `s` de más de 32 octetos, cero o mayores que el orden: firma no
//!   válida; `s` alta (maleabilidad) se acepta, como en la JDK;
//! - la JDK valida la clave pública antes de mirar la firma: con una clave
//!   que no está en la curva el resultado es «firma no válida» aunque la
//!   firma ni siquiera se pueda decodificar.
//!
//! Solo se admiten claves P-256 en la codificación canónica
//! SubjectPublicKeyInfo (91 octetos, punto sin comprimir). `ConfigBundle.java`
//! aplica la misma regla desde este cambio; antes aceptaba cualquier curva
//! que conociera `KeyFactory`, aunque la documentación solo prevé P-256.

use ring::agreement;
use ring::rand::SystemRandom;
use ring::signature::{UnparsedPublicKey, ECDSA_P256_SHA256_FIXED};
use unbound_policy::jlang::{decode_utf8, index_of, trim, utf16, JavaString};

use crate::base64;
use crate::json::{JsonArray, JsonError, JsonObject, Value};

/// `ConfigBundle.FORMAT`.
pub const FORMAT: &str = "unbound-bundle/1";
/// `ConfigBundle.MAX_BYTES`: tamaño máximo aceptado antes de analizar nada.
pub const MAX_BYTES: usize = 64 * 1024;

/// Prefijo DER de una clave pública P-256 en SubjectPublicKeyInfo con el
/// punto sin comprimir (`04 || X || Y`).
pub const P256_SPKI_PREFIX: [u8; 27] = [
    0x30, 0x59, 0x30, 0x13, 0x06, 0x07, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01, 0x06, 0x08, 0x2a,
    0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07, 0x03, 0x42, 0x00, 0x04,
];
/// Longitud de [`P256_SPKI_PREFIX`] más las dos coordenadas.
pub const P256_SPKI_LEN: usize = 91;

/// `ConfigBundle.Error` (mismo orden: el ordinal cruza JNI).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    /// Mal formado, tamaño, formato, tipo, contenido no válido.
    Invalid = 0,
    /// `key_id` sin clave de confianza.
    UnknownKey = 1,
    /// Firma que no verifica o no se puede verificar.
    BadSignature = 2,
    /// Catálogo vencido.
    Expired = 3,
    /// Reloj anterior a la emisión (con 5 minutos de margen).
    NotYetValid = 4,
}

/// Rechazo: código y mensaje de `BundleException`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BundleError {
    /// Código.
    pub error: Error,
    /// Mismo texto que el mensaje de la excepción de Java.
    pub message: &'static str,
}

/// Resultado de [`verify`]: el rechazo, o el `NullPointerException` que Java
/// lanzaría si no hay mapa de claves de confianza.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerifyError {
    /// `BundleException`.
    Bundle(BundleError),
    /// `trusted == null` (Java: `NullPointerException`).
    NullTrusted,
}

impl From<BundleError> for VerifyError {
    fn from(e: BundleError) -> Self {
        VerifyError::Bundle(e)
    }
}

const fn err(error: Error, message: &'static str) -> BundleError {
    BundleError { error, message }
}

const MALFORMED: BundleError = err(Error::Invalid, "paquete mal formado");
const BAD_KEY: BundleError = err(Error::Invalid, "clave WireGuard no válida");

impl From<JsonError> for BundleError {
    fn from(_: JsonError) -> Self {
        MALFORMED
    }
}

/// Proveedor WireGuard del catálogo (`ConfigBundle.WireGuardProvider`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WireGuardProvider {
    /// Nombre visible (`"vpn"` si falta).
    pub name: JavaString,
    /// `host:puerto`.
    pub endpoint: JavaString,
    /// Clave pública del servidor (Base64 de 32 octetos).
    pub public_key: JavaString,
    /// Clave precompartida opcional.
    pub preshared_key: Option<JavaString>,
    /// Direcciones de la interfaz.
    pub addresses: Vec<JavaString>,
    /// Servidores DNS.
    pub dns: Vec<JavaString>,
    /// Rutas por el túnel (por defecto `0.0.0.0/0` y `::/0`).
    pub allowed_ips: Vec<JavaString>,
    /// MTU probada: 1280, 1360 o 1420.
    pub mtu: i32,
    /// Keepalive en segundos (0 = sin keepalive).
    pub persistent_keepalive: i32,
    /// Solo laboratorio: clave privada incluida en el paquete.
    pub lab_private_key: Option<JavaString>,
}

/// Catálogo verificado (`ConfigBundle`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bundle {
    /// Clave que firmó.
    pub key_id: JavaString,
    /// Emisión (segundos Unix).
    pub issued_at: i64,
    /// Vencimiento (segundos Unix).
    pub expires_at: i64,
    /// Proveedores WireGuard.
    pub wireguard: Vec<WireGuardProvider>,
    /// Puentes de Tor.
    pub tor_bridges: Vec<JavaString>,
    /// Si se usan los puentes.
    pub tor_use_bridges: bool,
    /// Bytes originales, para guardarlos cifrados y volver a verificarlos.
    pub raw: Vec<u8>,
}

/// Clave de confianza: identificador y SubjectPublicKeyInfo DER.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrustedKey {
    /// `key_id`.
    pub id: JavaString,
    /// SubjectPublicKeyInfo DER (`PublicKey.getEncoded()`).
    pub spki: Vec<u8>,
}

/// La codificación es una clave P-256 canónica.
pub fn is_p256_spki(spki: &[u8]) -> bool {
    spki.len() == P256_SPKI_LEN && spki.starts_with(&P256_SPKI_PREFIX)
}

/// Verifica firma, formato y vigencia (`ConfigBundle.verify`).
///
/// `raw` es `None` cuando Java pasa `null`; `trusted`, `None` cuando el mapa
/// es `null`. Con claves repetidas vale la última, como en un `HashMap`.
pub fn verify(
    raw: Option<&[u8]>,
    trusted: Option<&[TrustedKey]>,
    now_seconds: i64,
) -> Result<Bundle, VerifyError> {
    let raw = match raw {
        Some(r) if !r.is_empty() && r.len() <= MAX_BYTES => r,
        _ => return Err(err(Error::Invalid, "tamaño no válido").into()),
    };
    let outer = JsonObject::parse(&decode_utf8(raw)).map_err(BundleError::from)?;
    if !outer
        .opt_string_equals("format", FORMAT)
        .map_err(BundleError::from)?
    {
        return Err(err(Error::Invalid, "formato desconocido").into());
    }
    let key_id = outer
        .get_string("key_id")
        .map_err(BundleError::from)?
        .to_vec();
    let trusted = trusted.ok_or(VerifyError::NullTrusted)?;
    let Some(key) = trusted.iter().rev().find(|k| k.id == key_id) else {
        return Err(err(Error::UnknownKey, "clave de firma no reconocida").into());
    };
    let payload_bytes =
        base64::decode(outer.get_string("payload").map_err(BundleError::from)?).ok_or(MALFORMED)?;
    let signature = base64::decode(outer.get_string("signature").map_err(BundleError::from)?)
        .ok_or(MALFORMED)?;
    if !is_p256_spki(&key.spki) {
        // Java: InvalidKeyException → GeneralSecurityException.
        return Err(err(Error::BadSignature, "firma no verificable").into());
    }
    let mut message = Vec::with_capacity(FORMAT.len() + 1 + payload_bytes.len());
    message.extend_from_slice(FORMAT.as_bytes());
    message.push(b'\n');
    message.extend_from_slice(&payload_bytes);
    match verify_signature(
        &key.spki[P256_SPKI_PREFIX.len() - 1..],
        &message,
        &signature,
    ) {
        Ok(true) => {}
        Ok(false) => return Err(err(Error::BadSignature, "firma no válida").into()),
        Err(()) => return Err(err(Error::BadSignature, "firma no verificable").into()),
    }
    let payload = JsonObject::parse(&decode_utf8(&payload_bytes)).map_err(BundleError::from)?;
    let bundle = build(key_id, &payload, raw)?;
    if now_seconds < bundle.issued_at.wrapping_sub(300) {
        return Err(err(Error::NotYetValid, "reloj anterior a la emisión").into());
    }
    if now_seconds >= bundle.expires_at {
        return Err(err(Error::Expired, "catálogo vencido").into());
    }
    Ok(bundle)
}

/// Constructor privado de `ConfigBundle`.
fn build(key_id: JavaString, payload: &JsonObject, raw: &[u8]) -> Result<Bundle, BundleError> {
    if !payload.opt_string_equals("type", "transport-catalog")? {
        return Err(err(Error::Invalid, "tipo de paquete desconocido"));
    }
    let issued_at = payload.get_long("issued_at")?;
    let expires_at = payload.get_long("expires_at")?;
    let mut wireguard = Vec::new();
    if let Some(w) = payload.opt_object("wireguard") {
        let providers = w.get_array("providers")?;
        for i in 0..providers.len() {
            wireguard.push(provider(providers.get_object(i)?)?);
        }
    }
    let (tor_bridges, tor_use_bridges) = match payload.opt_object("tor") {
        Some(t) => (
            strings(t.opt_array("bridges"))?,
            t.opt_boolean("use_bridges", false),
        ),
        None => (Vec::new(), false),
    };
    Ok(Bundle {
        key_id,
        issued_at,
        expires_at,
        wireguard,
        tor_bridges,
        tor_use_bridges,
        raw: raw.to_vec(),
    })
}

/// Constructor de `WireGuardProvider`.
fn provider(o: &JsonObject) -> Result<WireGuardProvider, BundleError> {
    let name = o
        .opt_string("name", Some(&utf16("vpn")))?
        .unwrap_or_default();
    let endpoint = o.get_string("endpoint")?.to_vec();
    let public_key = require_key(o.get_string("public_key")?)?;
    let preshared_key = if o.is_null("preshared_key") {
        None
    } else {
        Some(match o.opt("preshared_key") {
            // El toString() de un objeto o una lista empieza por { o [, que
            // no es Base64: la misma decisión sin construir el texto.
            Some(Value::Object(_)) | Some(Value::Array(_)) => return Err(BAD_KEY),
            Some(v) => require_key(&v.to_java_string()?)?,
            None => return Err(BAD_KEY),
        })
    };
    let addresses = strings(Some(o.get_array("addresses")?))?;
    let dns = strings(Some(o.get_array("dns")?))?;
    let allowed_ips = if o.has("allowed_ips") {
        strings(Some(o.get_array("allowed_ips")?))?
    } else {
        vec![utf16("0.0.0.0/0"), utf16("::/0")]
    };
    let mtu = o.opt_int("mtu", 1280);
    let persistent_keepalive = o.opt_int("persistent_keepalive", 0);
    let lab_private_key = if o.is_null("lab_private_key") {
        None
    } else {
        o.opt_string("lab_private_key", None)?
    };
    if addresses.is_empty() || dns.is_empty() {
        return Err(err(Error::Invalid, "proveedor sin direcciones o DNS"));
    }
    if mtu != 1280 && mtu != 1360 && mtu != 1420 {
        return Err(err(Error::Invalid, "MTU no probada"));
    }
    if !allowed_ips.iter().any(|a| *a == utf16("0.0.0.0/0")) {
        return Err(err(Error::Invalid, "el túnel debe cubrir 0.0.0.0/0"));
    }
    Ok(WireGuardProvider {
        name,
        endpoint,
        public_key,
        preshared_key,
        addresses,
        dns,
        allowed_ips,
        mtu,
        persistent_keepalive,
        lab_private_key,
    })
}

/// `requireKey`: Base64 de exactamente 32 octetos.
fn require_key(b64: &[u16]) -> Result<JavaString, BundleError> {
    match base64::decode(b64) {
        Some(k) if k.len() == 32 => Ok(b64.to_vec()),
        _ => Err(BAD_KEY),
    }
}

/// `strings(JSONArray)`: todos los elementos tienen que ser cadenas.
fn strings(a: Option<&JsonArray>) -> Result<Vec<JavaString>, BundleError> {
    let Some(a) = a else { return Ok(Vec::new()) };
    (0..a.len())
        .map(|i| {
            a.get_string(i)
                .map(<[u16]>::to_vec)
                .map_err(BundleError::from)
        })
        .collect()
}

/// Entrada nula en la lista de claves de confianza (el
/// `NullPointerException` de `parseTrustedKeys` en Java).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NullEntry;

/// `ConfigBundle.parseTrustedKeys`: entradas `"key_id:base64(SPKI DER)"`.
/// Las mal formadas se ignoran; las que no son P-256 canónicas, también.
pub fn parse_trusted_keys(
    entries: Option<&[Option<JavaString>]>,
) -> Result<Vec<TrustedKey>, NullEntry> {
    let mut keys = Vec::new();
    let Some(entries) = entries else {
        return Ok(keys);
    };
    for entry in entries {
        let entry = entry.as_deref().ok_or(NullEntry)?;
        let sep = match index_of(entry, u16::from(b':')) {
            Some(s) if s > 0 => s,
            _ => continue,
        };
        let Some(der) = base64::decode(trim(&entry[sep + 1..])) else {
            continue;
        };
        if !is_p256_spki(&der) {
            continue;
        }
        keys.push(TrustedKey {
            id: trim(&entry[..sep]).to_vec(),
            spki: der,
        });
    }
    Ok(keys)
}

/// `Signature.verify` de SunEC sobre `04 || X || Y`. `Ok(false)`: no
/// verifica; `Err(())`: `SignatureException` (DER ilegible con clave válida).
fn verify_signature(point: &[u8], message: &[u8], signature: &[u8]) -> Result<bool, ()> {
    let (r, s) = match decode_der_signature(signature) {
        Some(rs) => rs,
        None => {
            return if point_is_valid(point) {
                Err(())
            } else {
                Ok(false)
            }
        }
    };
    let k = r.len().max(s.len());
    if k > 32 {
        return Ok(false);
    }
    let mut fixed = [0u8; 64];
    fixed[32 - r.len()..32].copy_from_slice(&r);
    fixed[64 - s.len()..].copy_from_slice(&s);
    // ring rechaza r o s nulos o >= n y claves fuera de la curva, igual que
    // verifySignedDigest y validatePublicKey de la JDK.
    Ok(UnparsedPublicKey::new(&ECDSA_P256_SHA256_FIXED, point)
        .verify(message, &fixed)
        .is_ok())
}

/// La clave pública es un punto válido de P-256 (coordenadas menores que p y
/// sobre la curva), lo mismo que `ECUtil.validatePublicKey`. ring hace esa
/// validación al acordar una clave ECDH con el punto, y es la única forma de
/// pedírsela sin verificar una firma.
fn point_is_valid(point: &[u8]) -> bool {
    let rng = SystemRandom::new();
    let Ok(mine) = agreement::EphemeralPrivateKey::generate(&agreement::ECDH_P256, &rng) else {
        return false;
    };
    let peer = agreement::UnparsedPublicKey::new(&agreement::ECDH_P256, point);
    agreement::agree_ephemeral(mine, &peer, |_| ()).is_ok()
}

/// Valor DER leído como `DerValue` con `allowBER = false`: etiqueta,
/// contenido y posición siguiente.
fn der_value(buf: &[u8], offset: usize) -> Option<(u8, &[u8], usize)> {
    let len = buf.len() - offset;
    if len < 2 {
        return None;
    }
    let mut pos = offset;
    let tag = buf[pos];
    pos += 1;
    if tag & 0x1f == 0x1f {
        return None;
    }
    let len_byte = buf[pos];
    pos += 1;
    if len_byte == 0x80 {
        // Longitud indefinida: solo BER.
        return None;
    }
    let length: i64 = if len_byte & 0x80 == 0 {
        i64::from(len_byte)
    } else {
        let mut n = len_byte & 0x7f;
        if n > 4 {
            return None;
        }
        if len < 2 + usize::from(n) {
            return None;
        }
        let mut l: i32 = i32::from(buf[pos]);
        pos += 1;
        n -= 1;
        if l == 0 {
            return None;
        }
        while n > 0 {
            l = l.wrapping_shl(8).wrapping_add(i32::from(buf[pos]));
            pos += 1;
            n -= 1;
        }
        if l < 0 || l <= 127 {
            return None;
        }
        i64::from(l)
    };
    if (len as i64) - length < (pos - offset) as i64 {
        return None;
    }
    let end = pos + length as usize;
    Some((tag, &buf[pos..end], end))
}

/// `ECUtil.decodeSignature`: `SEQUENCE { INTEGER r, INTEGER s }` estricto.
/// Devuelve las magnitudes sin ceros a la izquierda (al menos un octeto).
fn decode_der_signature(sig: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
    let (tag, content, end) = der_value(sig, 0)?;
    if tag != 0x30 {
        return None;
    }
    let mut values = Vec::new();
    let mut pos = 0;
    while pos < content.len() {
        let (t, c, next) = der_value(content, pos)?;
        values.push((t, c));
        pos = next;
    }
    if values.len() != 2 || end != sig.len() {
        return None;
    }
    let positive = |(t, c): (u8, &[u8])| -> Option<Vec<u8>> {
        if t != 0x02 || c.is_empty() {
            return None;
        }
        if c.len() >= 2 && c[0] == 0 && c[1] < 0x80 {
            return None;
        }
        let nz = c.iter().position(|&b| b != 0).unwrap_or(c.len() - 1);
        Some(c[nz..].to_vec())
    };
    Some((positive(values[0])?, positive(values[1])?))
}

#[cfg(test)]
mod tests {
    //! Casos de `ConfigBundleTest.java` con vectores firmados por la JVM
    //! (ver `tests/vectors.rs` para los de `make_bundle.py`).
    use super::*;

    #[test]
    fn der_rules_follow_the_jdk() {
        let ok = [0x30, 0x06, 0x02, 0x01, 0x05, 0x02, 0x01, 0x07];
        assert_eq!(decode_der_signature(&ok), Some((vec![5], vec![7])));
        // Bit alto activo: la JDK lo lee sin signo.
        let high = [0x30, 0x06, 0x02, 0x01, 0x85, 0x02, 0x01, 0x07];
        assert_eq!(decode_der_signature(&high), Some((vec![0x85], vec![7])));
        // Cero de más, longitud larga innecesaria, indefinida, sobrante, tres enteros.
        assert!(
            decode_der_signature(&[0x30, 0x07, 0x02, 0x02, 0x00, 0x05, 0x02, 0x01, 0x07]).is_none()
        );
        assert!(
            decode_der_signature(&[0x30, 0x81, 0x06, 0x02, 0x01, 0x05, 0x02, 0x01, 0x07]).is_none()
        );
        assert!(
            decode_der_signature(&[0x30, 0x80, 0x02, 0x01, 0x05, 0x02, 0x01, 0x07, 0, 0]).is_none()
        );
        assert!(
            decode_der_signature(&[0x30, 0x06, 0x02, 0x01, 0x05, 0x02, 0x01, 0x07, 0x00]).is_none()
        );
        assert!(
            decode_der_signature(&[0x30, 0x09, 0x02, 0x01, 1, 0x02, 0x01, 2, 0x02, 0x01, 3])
                .is_none()
        );
        // Cero válido (un octeto) y entero con 0x00 delante de un octeto alto.
        assert_eq!(
            decode_der_signature(&[0x30, 0x07, 0x02, 0x01, 0x00, 0x02, 0x02, 0x00, 0x80]),
            Some((vec![0], vec![0x80]))
        );
    }

    #[test]
    fn trusted_keys_ignore_malformed_and_non_p256() {
        let mut spki = P256_SPKI_PREFIX.to_vec();
        spki.extend([7u8; 64]);
        let b64 = |b: &[u8]| {
            use core::fmt::Write;
            // Base64 estándar mínimo para la prueba.
            const A: &[u8; 64] =
                b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
            let mut s = String::new();
            for chunk in b.chunks(3) {
                let n = chunk.iter().fold(0u32, |a, &x| a << 8 | u32::from(x))
                    << (8 * (3 - chunk.len()));
                for i in 0..=chunk.len() {
                    s.write_char(A[(n >> (18 - 6 * i) & 63) as usize] as char)
                        .unwrap();
                }
                for _ in chunk.len()..3 {
                    s.push('=');
                }
            }
            s
        };
        let entries = vec![
            Some(utf16(&format!(" lab : {} ", b64(&spki)))),
            Some(utf16("roto")),
            Some(utf16("x:@@@")),
            Some(utf16(&format!(":{}", b64(&spki)))),
            Some(utf16(&format!("rsa:{}", b64(&spki[..90])))),
        ];
        let keys = parse_trusted_keys(Some(&entries)).unwrap();
        assert_eq!(keys.len(), 1);
        assert_eq!(keys[0].id, utf16("lab"));
        assert_eq!(parse_trusted_keys(Some(&[None])), Err(NullEntry));
        assert_eq!(parse_trusted_keys(None), Ok(vec![]));
    }

    #[test]
    fn garbage_rejected() {
        let k: Vec<TrustedKey> = Vec::new();
        let invalid = |raw: Option<&[u8]>| match verify(raw, Some(&k), 1_800_000_000) {
            Err(VerifyError::Bundle(e)) => e.error == Error::Invalid,
            _ => false,
        };
        assert!(invalid(Some(b"no es json")));
        assert!(invalid(Some(b"")));
        assert!(invalid(None));
        assert!(invalid(Some(&vec![0u8; MAX_BYTES + 1])));
        assert_eq!(
            verify(
                Some(br#"{"format":"unbound-bundle/1","key_id":"x"}"#),
                None,
                0
            ),
            Err(VerifyError::NullTrusted)
        );
        assert_eq!(
            verify(
                Some(br#"{"format":"unbound-bundle/1","key_id":"x"}"#),
                Some(&k),
                0
            ),
            Err(VerifyError::Bundle(err(
                Error::UnknownKey,
                "clave de firma no reconocida"
            )))
        );
    }
}
