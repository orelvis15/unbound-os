//! Casos de `ConfigBundleTest.java`, cada camino de rechazo y los paquetes
//! de `tests/vectors/` (generados con `tests/lab/bundle/make_bundle.py`, que
//! firma con OpenSSL). La paridad decisión a decisión con la JVM se prueba en
//! `ConfigBundleDifferentialTest` de `apps/tunnel`.

use std::path::PathBuf;

use ring::rand::SystemRandom;
use ring::signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_ASN1_SIGNING};
use unbound_config::bundle::{
    parse_trusted_keys, verify, Bundle, BundleError, Error, TrustedKey, VerifyError, FORMAT,
    MAX_BYTES, P256_SPKI_PREFIX,
};
use unbound_policy::jlang::{lossy, utf16};

const NOW: i64 = 1_800_000_000;

fn b64(data: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::new();
    for chunk in data.chunks(3) {
        let n = chunk.iter().fold(0u32, |a, &x| a << 8 | u32::from(x)) << (8 * (3 - chunk.len()));
        for i in 0..=chunk.len() {
            s.push(A[(n >> (18 - 6 * i) & 63) as usize] as char);
        }
        for _ in chunk.len()..3 {
            s.push('=');
        }
    }
    s
}

struct Signer {
    key: EcdsaKeyPair,
    rng: SystemRandom,
}

impl Signer {
    fn new() -> Signer {
        let rng = SystemRandom::new();
        let pkcs8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, &rng).unwrap();
        let key = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, pkcs8.as_ref(), &rng)
            .unwrap();
        Signer { key, rng }
    }

    fn spki(&self) -> Vec<u8> {
        let mut spki = P256_SPKI_PREFIX[..P256_SPKI_PREFIX.len() - 1].to_vec();
        spki.extend_from_slice(self.key.public_key().as_ref());
        spki
    }

    fn trusted(&self) -> Vec<TrustedKey> {
        let entries = [
            Some(utf16(&format!("lab:{}", b64(&self.spki())))),
            Some(utf16("roto")),
            Some(utf16("x:@@@")),
        ];
        let keys = parse_trusted_keys(Some(&entries)).unwrap();
        assert_eq!(keys.len(), 1);
        keys
    }

    fn sign_raw(&self, payload: &[u8]) -> Vec<u8> {
        let mut msg = format!("{FORMAT}\n").into_bytes();
        msg.extend_from_slice(payload);
        self.key.sign(&self.rng, &msg).unwrap().as_ref().to_vec()
    }

    fn bundle(&self, payload: &str) -> Vec<u8> {
        outer(payload.as_bytes(), &self.sign_raw(payload.as_bytes()))
    }
}

fn outer(payload: &[u8], signature: &[u8]) -> Vec<u8> {
    format!(
        r#"{{"format":"{FORMAT}","key_id":"lab","payload":"{}","signature":"{}"}}"#,
        b64(payload),
        b64(signature)
    )
    .into_bytes()
}

fn provider(extra: &str) -> String {
    format!(
        r#"{{"name":"lab-1","endpoint":"10.0.2.2:51820","public_key":"{}","addresses":["10.66.0.2/32"],"dns":["10.66.0.1"]{extra}}}"#,
        b64(&[0u8; 32])
    )
}

fn payload(issued: i64, expires: i64, mtu: i32) -> String {
    payload_with(issued, expires, &provider(&format!(r#","mtu":{mtu}"#)), "")
}

fn payload_with(issued: i64, expires: i64, provider: &str, extra: &str) -> String {
    format!(
        r#"{{"type":"transport-catalog","issued_at":{issued},"expires_at":{expires},"wireguard":{{"providers":[{provider}]}}{extra}}}"#
    )
}

fn rejected(raw: &[u8], trusted: &[TrustedKey], now: i64) -> BundleError {
    match verify(Some(raw), Some(trusted), now) {
        Err(VerifyError::Bundle(e)) => e,
        other => panic!("se esperaba un rechazo: {other:?}"),
    }
}

fn expect(raw: &[u8], trusted: &[TrustedKey], error: Error, message: &str) {
    let e = rejected(raw, trusted, NOW);
    assert_eq!((e.error, e.message), (error, message));
}

#[test]
fn valid_bundle() {
    let s = Signer::new();
    let b = verify(
        Some(&s.bundle(&payload(NOW - 10, NOW + 3600, 1280))),
        Some(&s.trusted()),
        NOW,
    )
    .unwrap();
    assert_eq!(b.wireguard.len(), 1);
    assert_eq!(lossy(&b.wireguard[0].endpoint), "10.0.2.2:51820");
    assert_eq!(lossy(&b.wireguard[0].name), "lab-1");
    assert_eq!(
        b.wireguard[0].allowed_ips,
        vec![utf16("0.0.0.0/0"), utf16("::/0")]
    );
    assert_eq!(b.wireguard[0].mtu, 1280);
    assert_eq!(b.key_id, utf16("lab"));
    assert!(b.tor_bridges.is_empty() && !b.tor_use_bridges);
}

#[test]
fn tampered_payload_rejected() {
    let s = Signer::new();
    let good = payload(NOW - 10, NOW + 3600, 1280);
    let other = payload(NOW - 10, NOW + 999_999, 1280);
    let raw = outer(other.as_bytes(), &s.sign_raw(good.as_bytes()));
    expect(&raw, &s.trusted(), Error::BadSignature, "firma no válida");
}

#[test]
fn unknown_signer_rejected() {
    let s = Signer::new();
    let other = Signer::new();
    expect(
        &other.bundle(&payload(NOW - 10, NOW + 3600, 1280)),
        &s.trusted(),
        Error::BadSignature,
        "firma no válida",
    );
}

#[test]
fn expired_and_wrong_clock() {
    let s = Signer::new();
    let t = s.trusted();
    expect(
        &s.bundle(&payload(NOW - 7200, NOW - 1, 1280)),
        &t,
        Error::Expired,
        "catálogo vencido",
    );
    expect(
        &s.bundle(&payload(NOW + 86400, NOW + 90000, 1280)),
        &t,
        Error::NotYetValid,
        "reloj anterior a la emisión",
    );
    // Límites exactos: 300 s de margen y vencimiento en el segundo exacto.
    assert!(verify(
        Some(&s.bundle(&payload(NOW + 300, NOW + 900, 1280))),
        Some(&t),
        NOW
    )
    .is_ok());
    expect(
        &s.bundle(&payload(NOW + 301, NOW + 900, 1280)),
        &t,
        Error::NotYetValid,
        "reloj anterior a la emisión",
    );
    expect(
        &s.bundle(&payload(NOW - 10, NOW, 1280)),
        &t,
        Error::Expired,
        "catálogo vencido",
    );
    // issued_at - 300 desborda como un long de Java: i64::MIN + 1 - 300 es enorme.
    expect(
        &s.bundle(&payload(i64::MIN + 1, NOW + 900, 1280)),
        &t,
        Error::NotYetValid,
        "reloj anterior a la emisión",
    );
}

#[test]
fn untested_mtu_rejected() {
    let s = Signer::new();
    expect(
        &s.bundle(&payload(NOW - 10, NOW + 3600, 1500)),
        &s.trusted(),
        Error::Invalid,
        "MTU no probada",
    );
    // optInt de 1360.7 es 1360 (BigDecimal truncado): aceptado.
    let b = verify(
        Some(&s.bundle(&payload_with(
            NOW - 10,
            NOW + 3600,
            &provider(r#","mtu":1360.7"#),
            "",
        ))),
        Some(&s.trusted()),
        NOW,
    )
    .unwrap();
    assert_eq!(b.wireguard[0].mtu, 1360);
    // Texto que no es número: valor por defecto (1280).
    let b = verify(
        Some(&s.bundle(&payload_with(
            NOW - 10,
            NOW + 3600,
            &provider(r#","mtu":"x""#),
            "",
        ))),
        Some(&s.trusted()),
        NOW,
    )
    .unwrap();
    assert_eq!(b.wireguard[0].mtu, 1280);
}

#[test]
fn garbage_rejected() {
    let s = Signer::new();
    let t = s.trusted();
    expect(b"no es json", &t, Error::Invalid, "paquete mal formado");
    expect(b"", &t, Error::Invalid, "tamaño no válido");
    expect(
        &vec![b' '; MAX_BYTES + 1],
        &t,
        Error::Invalid,
        "tamaño no válido",
    );
    assert!(matches!(
        verify(None, Some(&t), NOW),
        Err(VerifyError::Bundle(BundleError {
            error: Error::Invalid,
            ..
        }))
    ));
}

#[test]
fn every_rejection_path_has_the_java_message() {
    let s = Signer::new();
    let t = s.trusted();
    let p = payload(NOW - 10, NOW + 3600, 1280);
    let sig = b64(&s.sign_raw(p.as_bytes()));
    let pay = b64(p.as_bytes());
    let o = |format: &str, key: &str, payload: &str, signature: &str| {
        format!(
            r#"{{"format":{format},"key_id":{key},"payload":{payload},"signature":{signature}}}"#
        )
        .into_bytes()
    };
    let q = |v: &str| format!("\"{v}\"");
    expect(
        &o("\"unbound-bundle/2\"", &q("lab"), &q(&pay), &q(&sig)),
        &t,
        Error::Invalid,
        "formato desconocido",
    );
    expect(
        &o("null", &q("lab"), &q(&pay), &q(&sig)),
        &t,
        Error::Invalid,
        "formato desconocido",
    );
    expect(
        &o(&q(FORMAT), &q("otra"), &q(&pay), &q(&sig)),
        &t,
        Error::UnknownKey,
        "clave de firma no reconocida",
    );
    expect(
        &o(&q(FORMAT), "7", &q(&pay), &q(&sig)),
        &t,
        Error::Invalid,
        "paquete mal formado",
    );
    expect(
        &o(&q(FORMAT), &q("lab"), &q("@@"), &q(&sig)),
        &t,
        Error::Invalid,
        "paquete mal formado",
    );
    expect(
        &o(&q(FORMAT), &q("lab"), &q(&pay), &q("@@")),
        &t,
        Error::Invalid,
        "paquete mal formado",
    );
    expect(
        &o(&q(FORMAT), &q("lab"), &q(&pay), &q("AAAA")),
        &t,
        Error::BadSignature,
        "firma no verificable",
    );
    // Sin clave de confianza: el NullPointerException de Java.
    assert_eq!(
        verify(
            Some(&o(&q(FORMAT), &q("lab"), &q(&pay), &q(&sig))),
            None,
            NOW
        ),
        Err(VerifyError::NullTrusted)
    );

    let bad = |payload: String, message: &str| {
        expect(&s.bundle(&payload), &t, Error::Invalid, message);
    };
    bad(
        p.replace("transport-catalog", "otro"),
        "tipo de paquete desconocido",
    );
    bad(
        p.replace(r#""issued_at":"#, r#""issued":"#),
        "paquete mal formado",
    );
    bad(
        p.replace(r#"["10.66.0.2/32"]"#, "[]"),
        "proveedor sin direcciones o DNS",
    );
    bad(p.replace(r#"["10.66.0.1"]"#, "[7]"), "paquete mal formado");
    bad(
        p.replace(&b64(&[0u8; 32]), &b64(&[0u8; 31])),
        "clave WireGuard no válida",
    );
    bad(
        payload_with(
            NOW - 10,
            NOW + 3600,
            &provider(r#","preshared_key":true"#),
            "",
        ),
        "clave WireGuard no válida",
    );
    bad(
        payload_with(
            NOW - 10,
            NOW + 3600,
            &provider(r#","allowed_ips":["::/0"]"#),
            "",
        ),
        "el túnel debe cubrir 0.0.0.0/0",
    );
    bad(
        payload_with(
            NOW - 10,
            NOW + 3600,
            &provider(r#","allowed_ips":null"#),
            "",
        ),
        "paquete mal formado",
    );
    bad(
        payload_with(
            NOW - 10,
            NOW + 3600,
            &provider(""),
            r#","tor":{"bridges":[1]}"#,
        ),
        "paquete mal formado",
    );
}

#[test]
fn optional_fields_follow_org_json() {
    let s = Signer::new();
    let t = s.trusted();
    let ok = |provider: String, extra: &str| -> Bundle {
        verify(
            Some(&s.bundle(&payload_with(NOW - 10, NOW + 3600, &provider, extra))),
            Some(&t),
            NOW,
        )
        .unwrap()
    };
    // preshared_key null: sin clave; un número de 43 cifras es Base64 de 32 octetos.
    assert_eq!(
        ok(provider(r#","preshared_key":null"#), "").wireguard[0].preshared_key,
        None
    );
    let digits = "1".repeat(43);
    assert_eq!(
        ok(provider(&format!(r#","preshared_key":{digits}"#)), "").wireguard[0].preshared_key,
        Some(utf16(&digits))
    );
    let b = ok(
        provider(r#","lab_private_key":1e2"#).replace(r#""name":"lab-1""#, r#""name":12.50"#),
        r#","tor":{"bridges":["a"],"use_bridges":"TRUE"}"#,
    );
    assert_eq!(lossy(&b.wireguard[0].name), "12.50");
    assert_eq!(b.wireguard[0].lab_private_key, Some(utf16("1E+2")));
    assert_eq!(b.tor_bridges, vec![utf16("a")]);
    assert!(b.tor_use_bridges);
    // "use_bridges" que no es booleano: valor por defecto.
    assert!(!ok(provider(""), r#","tor":{"use_bridges":"si"}"#).tor_use_bridges);
    // Sin "wireguard": catálogo sin proveedores.
    let p = format!(
        r#"{{"type":"transport-catalog","issued_at":{},"expires_at":{}}}"#,
        NOW - 10,
        NOW + 10
    );
    assert!(verify(Some(&s.bundle(&p)), Some(&t), NOW)
        .unwrap()
        .wireguard
        .is_empty());
    // issued_at como cadena: Long.parseLong.
    let p = format!(
        r#"{{"type":"transport-catalog","issued_at":"{}","expires_at":{}}}"#,
        NOW - 10,
        NOW + 10
    );
    assert_eq!(
        verify(Some(&s.bundle(&p)), Some(&t), NOW)
            .unwrap()
            .issued_at,
        NOW - 10
    );
}

fn der_int(v: &[u8]) -> Vec<u8> {
    let nz = v.iter().position(|&b| b != 0).unwrap_or(v.len() - 1);
    let mut v = v[nz..].to_vec();
    if v[0] & 0x80 != 0 {
        v.insert(0, 0);
    }
    let mut out = vec![0x02, v.len() as u8];
    out.extend(v);
    out
}

fn der_sig(r: &[u8], s: &[u8]) -> Vec<u8> {
    let mut body = der_int(r);
    body.extend(der_int(s));
    let mut out = vec![0x30, body.len() as u8];
    out.extend(body);
    out
}

/// (r, s) de 32 octetos de una firma DER válida.
fn split(sig: &[u8]) -> ([u8; 32], [u8; 32]) {
    let take = |at: usize| -> ([u8; 32], usize) {
        let len = sig[at + 1] as usize;
        let v = &sig[at + 2..at + 2 + len];
        let v = if v.len() > 32 { &v[v.len() - 32..] } else { v };
        let mut out = [0u8; 32];
        out[32 - v.len()..].copy_from_slice(v);
        (out, at + 2 + len)
    };
    let (r, next) = take(2);
    let (s, _) = take(next);
    (r, s)
}

const N: [u8; 32] = [
    0xff, 0xff, 0xff, 0xff, 0x00, 0x00, 0x00, 0x00, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
    0xbc, 0xe6, 0xfa, 0xad, 0xa7, 0x17, 0x9e, 0x84, 0xf3, 0xb9, 0xca, 0xc2, 0xfc, 0x63, 0x25, 0x51,
];

fn sub(a: &[u8; 32], b: &[u8; 32]) -> [u8; 32] {
    let mut out = [0u8; 32];
    let mut borrow = 0i16;
    for i in (0..32).rev() {
        let mut d = i16::from(a[i]) - i16::from(b[i]) - borrow;
        borrow = 0;
        if d < 0 {
            d += 256;
            borrow = 1;
        }
        out[i] = d as u8;
    }
    out
}

#[test]
fn signature_encoding_follows_sunec() {
    let s = Signer::new();
    let t = s.trusted();
    let p = payload(NOW - 10, NOW + 3600, 1280);
    let sig = s.sign_raw(p.as_bytes());
    let (r, sv) = split(&sig);
    let with = |sig: &[u8]| outer(p.as_bytes(), sig);
    // Re-codificar la misma firma: aceptada.
    assert!(verify(Some(&with(&der_sig(&r, &sv))), Some(&t), NOW).is_ok());
    // s alta (n - s): la JDK no exige s baja.
    assert!(verify(Some(&with(&der_sig(&r, &sub(&N, &sv)))), Some(&t), NOW).is_ok());
    // r = 0, s = n, r de 33 octetos: firma no válida.
    expect(
        &with(&der_sig(&[0], &sv)),
        &t,
        Error::BadSignature,
        "firma no válida",
    );
    expect(
        &with(&der_sig(&r, &N)),
        &t,
        Error::BadSignature,
        "firma no válida",
    );
    let mut long_r = vec![0x01];
    long_r.extend_from_slice(&r);
    expect(
        &with(&der_sig(&long_r, &sv)),
        &t,
        Error::BadSignature,
        "firma no válida",
    );
    // DER no canónico: firma no verificable.
    let mut padded = der_sig(&r, &sv);
    padded[1] += 1;
    padded.push(0);
    expect(
        &with(&padded),
        &t,
        Error::BadSignature,
        "firma no verificable",
    );
    expect(
        &with(&sig[..sig.len() - 1]),
        &t,
        Error::BadSignature,
        "firma no verificable",
    );
    // Formato fijo r||s (P1363) en vez de DER: no verificable.
    let mut fixed = r.to_vec();
    fixed.extend_from_slice(&sv);
    expect(
        &with(&fixed),
        &t,
        Error::BadSignature,
        "firma no verificable",
    );
}

#[test]
fn invalid_point_or_foreign_key_type() {
    let s = Signer::new();
    let p = payload(NOW - 10, NOW + 3600, 1280);
    let raw = s.bundle(&p);
    // Punto fuera de la curva: la JDK lo acepta como clave y la verificación
    // falla, aunque la firma ni siquiera se pueda decodificar.
    let mut off = s.spki();
    off[90] ^= 1;
    let off_curve = vec![TrustedKey {
        id: utf16("lab"),
        spki: off,
    }];
    expect(&raw, &off_curve, Error::BadSignature, "firma no válida");
    expect(
        &outer(p.as_bytes(), b"\x30\x00"),
        &off_curve,
        Error::BadSignature,
        "firma no válida",
    );
    // Clave que no es P-256 canónica: no verificable.
    let mut compressed = s.spki();
    compressed.truncate(60);
    let other = vec![TrustedKey {
        id: utf16("lab"),
        spki: compressed,
    }];
    expect(&raw, &other, Error::BadSignature, "firma no verificable");
    // Con claves repetidas vale la última, como en un HashMap.
    let mut both = off_curve.clone();
    both.extend(s.trusted());
    assert!(verify(Some(&raw), Some(&both), NOW).is_ok());
}

fn vectors() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/vectors")
}

fn vector_keys() -> Vec<TrustedKey> {
    let text = std::fs::read_to_string(vectors().join("trusted_keys.txt")).unwrap();
    let entries: Vec<Option<Vec<u16>>> = text.lines().map(|l| Some(utf16(l))).collect();
    parse_trusted_keys(Some(&entries)).unwrap()
}

/// Hora válida para todos los vectores (emitidos el 2026-12-13, el más corto
/// vence al día siguiente).
const VECTOR_NOW: i64 = 1_797_223_820 + 3600;

#[test]
fn make_bundle_vectors_verify() {
    let keys = vector_keys();
    assert_eq!(keys.len(), 1);
    let read = |name: &str| std::fs::read(vectors().join(name)).unwrap();

    let basic = verify(Some(&read("basic.unbound")), Some(&keys), VECTOR_NOW).unwrap();
    assert_eq!(basic.wireguard.len(), 1);
    assert_eq!(basic.wireguard[0].preshared_key, None);
    assert_eq!(lossy(&basic.wireguard[0].endpoint), "10.0.2.2:51820");

    let full = verify(Some(&read("full.unbound")), Some(&keys), VECTOR_NOW).unwrap();
    let w = &full.wireguard[0];
    assert_eq!(lossy(&w.name), "proveedor ñ");
    assert_eq!(w.mtu, 1420);
    assert_eq!(w.addresses.len(), 2);
    assert!(w.preshared_key.is_some() && w.lab_private_key.is_some());

    let bridges = verify(Some(&read("bridges.unbound")), Some(&keys), VECTOR_NOW).unwrap();
    assert_eq!(bridges.tor_bridges.len(), 2);
    assert!(bridges.tor_use_bridges);
    assert_eq!(bridges.wireguard[0].mtu, 1360);
    // Vence al día siguiente.
    let e = rejected(&read("bridges.unbound"), &keys, bridges.expires_at);
    assert_eq!(e.error, Error::Expired);
}

#[test]
fn any_flipped_byte_never_yields_a_different_accepted_bundle() {
    // Cambiar un octeto puede seguir dando un paquete válido solo si el
    // cambio no toca nada firmado (espacios, el nombre de una clave exterior
    // que org.json ignora...): en ese caso el contenido tiene que ser idéntico.
    let keys = vector_keys();
    let raw = std::fs::read(vectors().join("full.unbound")).unwrap();
    let good = verify(Some(&raw), Some(&keys), VECTOR_NOW).unwrap();
    for i in 0..raw.len() {
        for bit in [0x01u8, 0x20, 0x80] {
            let mut m = raw.clone();
            m[i] ^= bit;
            if let Ok(b) = verify(Some(&m), Some(&keys), VECTOR_NOW) {
                assert_eq!(
                    (b.key_id, b.wireguard, b.tor_bridges),
                    (
                        good.key_id.clone(),
                        good.wireguard.clone(),
                        good.tor_bridges.clone()
                    ),
                    "octeto {i}"
                );
            }
        }
    }
}
