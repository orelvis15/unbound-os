// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
//! Port de `NoiseVectorsTest`: vectores oficiales de Noise (cacophony y snow)
//! para Noise_XX_25519_ChaChaPoly_SHA256 y Noise_X_25519_ChaChaPoly_SHA256, y
//! los de Noise_IK_25519_ChaChaPoly_SHA256 (solo Rust: salida por la malla).

mod common;

use common::*;
use serde_json::Value;
use std::sync::Arc;
use unbound_mesh::Error;
use unbound_mesh::crypto::{RandomSource, X25519KeyPair};
use unbound_mesh::noise::{CipherState, HandshakePattern, HandshakeState, TransportPair};

fn no_rng() -> Option<Arc<dyn RandomSource>> {
    Some(Arc::new(NoRandom))
}

fn vector(file: &str, p: HandshakePattern) -> Value {
    let root = resource(file);
    for v in list(&root, "vectors") {
        if str(v, "protocol_name") == p.protocol_name() {
            return v.clone();
        }
    }
    panic!("sin vector {p:?}");
}

fn initiator(p: HandshakePattern, v: &Value) -> HandshakeState {
    let rs = opt_hex(v, "init_remote_static").map(|b| <[u8; 32]>::try_from(b).unwrap());
    HandshakeState::initiator(
        p,
        &hexv(v, "init_prologue"),
        X25519KeyPair::from_private(&arr32(v, "init_static")),
        rs,
        no_rng(),
    )
    .unwrap()
    .with_fixed_ephemeral(X25519KeyPair::from_private(&arr32(v, "init_ephemeral")))
}

fn responder(p: HandshakePattern, v: &Value) -> HandshakeState {
    let r = HandshakeState::responder(
        p,
        &hexv(v, "resp_prologue"),
        X25519KeyPair::from_private(&arr32(v, "resp_static")),
        no_rng(),
    )
    .unwrap();
    match opt_hex(v, "resp_ephemeral") {
        None => r,
        Some(re) => r.with_fixed_ephemeral(X25519KeyPair::from_private(&re.try_into().unwrap())),
    }
}

fn run(label: &str, p: HandshakePattern, v: &Value) {
    let mut init = initiator(p, v);
    let mut resp = responder(p, v);
    let msgs = list(v, "messages");
    assert!(
        msgs.len() > p.message_count(),
        "{label}: faltan mensajes de transporte"
    );
    let mut it: Option<TransportPair> = None;
    let mut rt: Option<TransportPair> = None;
    for (i, m) in msgs.iter().enumerate() {
        let payload = hexv(m, "payload");
        let expected = hexv(m, "ciphertext");
        let from_initiator = p.is_one_way() || i % 2 == 0;
        let at = format!("{label} mensaje {i}");
        if i < p.message_count() {
            let (w, r) = if from_initiator {
                (&mut init, &mut resp)
            } else {
                (&mut resp, &mut init)
            };
            assert!(w.is_my_turn(), "{at}");
            let out = w.write_message(&payload).unwrap();
            assert_eq!(expected, out, "{at}");
            assert_eq!(payload, r.read_message(&out).unwrap(), "{at}");
            if i == p.message_count() - 1 {
                assert!(init.is_finished());
                assert!(resp.is_finished());
                assert_eq!(init.handshake_hash(), resp.handshake_hash());
                if let Some(hh) = opt_hex(v, "handshake_hash") {
                    assert_eq!(hh, init.handshake_hash().to_vec(), "{at} hash");
                }
                assert_eq!(
                    Some(X25519KeyPair::from_private(&arr32(v, "init_static")).public_key()),
                    resp.remote_static()
                );
                it = Some(init.transport().unwrap());
                rt = Some(resp.transport().unwrap());
            } else {
                assert!(!init.is_finished());
            }
        } else {
            let (it, rt) = (it.as_mut().unwrap(), rt.as_mut().unwrap());
            let out = if from_initiator {
                it.send.encrypt_with_ad(&[], &payload)
            } else {
                rt.send.encrypt_with_ad(&[], &payload)
            }
            .unwrap();
            assert_eq!(expected, out, "{at}");
            let back = if from_initiator {
                rt.receive.decrypt_with_ad(&[], &out)
            } else {
                it.receive.decrypt_with_ad(&[], &out)
            }
            .unwrap();
            assert_eq!(payload, back, "{at}");
        }
    }
}

fn run_file(file: &str) -> usize {
    let root = resource(file);
    assert!(root.get("source_url").is_some());
    assert!(root.get("license").is_some());
    let mut n = 0;
    for v in list(&root, "vectors") {
        let name = str(v, "protocol_name");
        let p = if name == HandshakePattern::XX.protocol_name() {
            HandshakePattern::XX
        } else if name == HandshakePattern::X.protocol_name() {
            HandshakePattern::X
        } else if name == HandshakePattern::IK.protocol_name() {
            HandshakePattern::IK
        } else {
            panic!("patrón no soportado {name}");
        };
        run(&format!("{file} {name}"), p, v);
        n += 1;
    }
    n
}

#[test]
fn cacophony_vectors() {
    assert_eq!(2, run_file("/noise/cacophony-subset.json"));
}

#[test]
fn snow_vectors() {
    assert_eq!(2, run_file("/noise/snow-subset.json"));
}

#[test]
fn ik_vectors() {
    assert_eq!(1, run_file("/noise/cacophony-ik.json"));
    assert_eq!(1, run_file("/noise/snow-ik.json"));
}

#[test]
fn ik_initiator_needs_the_responder_static() {
    let s = X25519KeyPair::from_private(&[7; 32]);
    assert!(HandshakeState::initiator(HandshakePattern::IK, &[], s, None, no_rng()).is_err());
}

#[test]
fn ik_message_for_another_responder_is_rejected() {
    let v = vector("/noise/cacophony-ik.json", HandshakePattern::IK);
    let mut init = initiator(HandshakePattern::IK, &v);
    let m1 = init.write_message(&[]).unwrap();
    // Otra estática: no puede descifrar la del iniciador (es) ni seguir.
    let mut other = HandshakeState::responder(
        HandshakePattern::IK,
        &hexv(&v, "resp_prologue"),
        X25519KeyPair::from_private(&[9; 32]),
        no_rng(),
    )
    .unwrap();
    match other.read_message(&m1) {
        Err(Error::Crypto(_)) => {}
        r => panic!("un respondedor equivocado aceptó el mensaje 1: {r:?}"),
    }
}

#[test]
fn tampered_handshake_message_is_rejected() {
    let v = vector("/noise/cacophony-subset.json", HandshakePattern::XX);
    let mut init = initiator(HandshakePattern::XX, &v);
    let mut resp = responder(HandshakePattern::XX, &v);
    resp.read_message(&init.write_message(&[]).unwrap())
        .unwrap();
    let mut m2 = resp.write_message(&[]).unwrap();
    m2[40] ^= 1; // dentro de la estática cifrada
    match init.read_message(&m2) {
        Err(Error::Crypto(_)) => {}
        other => panic!("mensaje 2 manipulado aceptado: {other:?}"),
    }
}

#[test]
fn nonce_format_is_four_zero_bytes_then_little_endian_counter() {
    assert_eq!(
        [0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0],
        CipherState::format_nonce(1)
    );
    assert_eq!(
        [0, 0, 0, 0, 0x08, 0x07, 0x06, 0x05, 0x04, 0x03, 0x02, 0x01],
        CipherState::format_nonce(0x0102030405060708)
    );
}
