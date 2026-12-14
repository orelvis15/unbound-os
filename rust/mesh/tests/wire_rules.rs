// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
//! Port de `WireRulesTest`: límites, compresión, ventana temporal, relé,
//! fragmentos y QR.

mod common;

use common::*;
use unbound_mesh::Error;
use unbound_mesh::crypto::{self, RandomSource};
use unbound_mesh::neomambi::{
    ContactUrl, FragmentPayload, FragmentReassembler, Packet, PacketDeduplicator, PeerId, codec,
    compression, fragmenter, message_type, protocol, relay_rule,
};
use unbound_mesh::util::ByteWriter;

const NOW: i64 = 1_800_000_000_000;

fn a() -> PeerId {
    PeerId::from_hex("0102030405060708").unwrap()
}

fn b() -> PeerId {
    PeerId::from_hex("1112131415161718").unwrap()
}

fn expect_wire_error<T: std::fmt::Debug>(r: Result<T, Error>) {
    match r {
        Err(Error::Wire(_)) => {}
        other => panic!("se esperaba WireFormatException: {other:?}"),
    }
}

#[test]
fn v2_is_emitted_and_truncations_are_rejected() {
    let wire = codec::encode(&Packet::directed(
        message_type::MESSAGE,
        a(),
        b(),
        b"hola".to_vec(),
        7,
        NOW,
    ))
    .unwrap();
    assert_eq!(2, wire[0]);
    for n in 0..wire.len() {
        assert!(
            codec::try_decode(&wire[..n], false).is_none(),
            "prefijo de {n} bytes aceptado"
        );
    }
    assert!(codec::try_decode(&wire, false).is_some());
}

#[test]
fn ttl_above_15_and_unknown_types_are_rejected() {
    let mut wire = codec::encode(&Packet::broadcast(
        message_type::MESSAGE,
        a(),
        b"x".to_vec(),
        15,
        NOW,
    ))
    .unwrap();
    assert!(codec::try_decode(&wire, false).is_some());
    wire[2] = 16;
    assert!(codec::try_decode(&wire, false).is_none());
    wire[2] = 7;
    wire[1] = 0x30;
    assert!(
        codec::try_decode(&wire, false).is_none(),
        "0x30 no existe para un nodo Neo Mambí"
    );
    assert!(codec::try_decode(&wire, true).is_some());
    wire[1] = 0x31;
    assert!(codec::try_decode(&wire, true).is_none());
}

#[test]
fn oversized_payload_is_rejected_before_reading() {
    // Cabecera v2 con longitud declarada de 4 GiB−1 y sin datos: no debe reservar memoria.
    let mut w = ByteWriter::new();
    w.u8(2)
        .u8(message_type::MESSAGE)
        .u8(7)
        .u64(NOW)
        .u8(0)
        .u32(0xFFFF_FFFF)
        .bytes(a().as_bytes());
    assert!(codec::try_decode(&w.into_vec(), false).is_none());
    let big = vec![0u8; message_type::max_payload(message_type::LEAVE) + 1];
    let Ok(w) = codec::encode_with(
        &Packet::broadcast(message_type::LEAVE, a(), big, 7, NOW),
        false,
    ) else {
        return;
    };
    assert!(codec::try_decode(&w, false).is_none());
}

#[test]
fn compression_bomb_and_lying_sizes_are_rejected() {
    let deflated = compression::deflate(&[0u8; 60_000]);
    assert!((deflated.len() as i64) * 1032 < 1_000_000);
    // Tamaño declarado mayor que lo permitido por la razón 1032:1.
    let mut lie = ByteWriter::new();
    lie.u16(0xFFFF).bytes(&deflated[..8]);
    expect_wire_error(compression::decompress(&lie.into_vec(), 1 << 20));
    // Tamaño declarado distinto del real.
    let small = compression::deflate(&[0u8; 1000]);
    let mut wrong = ByteWriter::new();
    wrong.u16(999).bytes(&small);
    expect_wire_error(compression::decompress(&wrong.into_vec(), 1 << 20));
    let mut ok = ByteWriter::new();
    ok.u16(1000).bytes(&small);
    let ok = ok.into_vec();
    assert_eq!(
        vec![0u8; 1000],
        compression::decompress(&ok, 1 << 20).unwrap()
    );
    expect_wire_error(compression::decompress(&ok, 999));
    // Datos que no compensan comprimir.
    assert!(compression::maybe_compress(&SeededRandom::new(1).bytes(400)).is_none());
    assert!(compression::maybe_compress(&[0u8; 100]).is_none());
}

#[test]
fn timestamp_window_is_minus_120_plus_thirty_seconds() {
    assert!(protocol::timestamp_acceptable(NOW - 120_000, NOW));
    assert!(!protocol::timestamp_acceptable(NOW - 120_001, NOW));
    assert!(protocol::timestamp_acceptable(NOW + 30_000, NOW));
    assert!(!protocol::timestamp_acceptable(NOW + 30_001, NOW));
}

fn id(i: i32) -> [u8; 16] {
    let h = crypto::sha256(&[&[i as u8, (i >> 8) as u8]]);
    h[..16].try_into().unwrap()
}

#[test]
fn deduplicator_is_bounded_lru() {
    let mut d = PacketDeduplicator::default();
    for i in 0..3000 {
        assert!(!d.should_drop(&id(i)));
    }
    assert_eq!(protocol::DEDUP_CAPACITY, d.size());
    assert!(d.should_drop(&id(2999)));
    assert!(!d.should_drop(&id(0)), "el más antiguo ya se olvidó");
}

#[test]
fn relay_rule() {
    let b7 = Packet::broadcast(message_type::MESSAGE, a(), b"x".to_vec(), 7, NOW);
    assert!(relay_rule::should_relay(&b7, &b()));
    assert_eq!(6, relay_rule::decrement(&b7).ttl);
    assert!(!relay_rule::should_relay(&b7.with_ttl(1), &b()));
    assert!(relay_rule::should_relay(&b7.with_ttl(2), &b()));
    assert!(
        !relay_rule::should_relay(&b7, &a()),
        "lo propio no se reenvía"
    );
    let to_me = Packet::directed(message_type::NOISE_ENCRYPTED, a(), b(), vec![0; 20], 7, NOW);
    assert!(!relay_rule::should_relay(&to_me, &b()));
    assert!(relay_rule::should_relay(&to_me, &PeerId::new([0; 8])));
}

#[test]
fn reassembly_limits() {
    let big = Packet::broadcast(
        message_type::MESSAGE,
        a(),
        SeededRandom::new(2).bytes(2000),
        7,
        NOW,
    );
    let frames = fragmenter::wire_frames(&big, 512, &SeededRandom::new(3)).unwrap();
    assert!(frames.len() > 10);
    let mut r = FragmentReassembler::new(4, 1 << 20);
    let first = FragmentPayload::decode(codec::decode(&frames[0], false).unwrap().payload(), false)
        .unwrap();
    assert!(r.accept(&a(), &first, NOW).is_none());
    // Mismo índice con datos distintos: descartado.
    let mut other = first.data().to_vec();
    other[0] ^= 1;
    let forged = FragmentPayload::new(
        first.fragment_id(),
        first.index,
        first.total,
        first.original_type,
        other,
    )
    .unwrap();
    assert!(r.accept(&a(), &forged, NOW).is_none());
    // Total absurdo para el tipo: descartado sin reservar.
    let absurd = FragmentPayload::new([0; 8], 0, 0xFFFF, message_type::LEAVE, vec![0; 10]).unwrap();
    assert!(r.accept(&a(), &absurd, NOW).is_none());
    // Tope de ensamblados simultáneos.
    for i in 0..10u8 {
        let mut fid = [0u8; 8];
        fid[0] = i + 1;
        r.accept(
            &a(),
            &FragmentPayload::new(fid, 0, 3, message_type::MESSAGE, vec![0; 10]).unwrap(),
            NOW,
        );
    }
    assert!(r.pending_count() <= 4);
    r.cleanup(NOW + protocol::FRAGMENT_TIMEOUT_MS + 1);
    assert_eq!(0, r.pending_count());
    // Tipo original desconocido (0x30 sin extensiones): inválido.
    let p30 = FragmentPayload::new([0; 8], 0, 1, message_type::UNBOUND_ENVELOPE, vec![0])
        .unwrap()
        .encode();
    expect_wire_error(FragmentPayload::decode(&p30, false));
    assert!(FragmentPayload::decode(&p30, true).is_ok());
}

#[test]
fn contact_url_cross_checks() {
    let np = crypto::sha256(&[b"np"]);
    let sp = crypto::ed25519_public_key(&crypto::sha256(&[b"sp"]));
    let good = ContactUrl::of(&np, Some(&sp), Some("Ana"));
    let url = good.encode();
    assert!(ContactUrl::parse_verified(&url).is_some());
    let wrong_p = url.replace(
        &format!("p={}", good.peer_id_hex),
        &format!("p={}", "00".repeat(8)),
    );
    assert!(
        ContactUrl::parse_verified(&wrong_p).is_none(),
        "p no coincide con SHA-256(np)"
    );
    let wrong_f = url.replace(
        &format!("f={}", good.fingerprint_hex),
        &format!("f={}", "00".repeat(32)),
    );
    assert!(
        ContactUrl::parse_verified(&wrong_f).is_none(),
        "f no coincide con SHA-256(np)"
    );
    let no_np = url.replace(&format!("&np={}", good.noise_key_hex.as_ref().unwrap()), "");
    assert!(
        ContactUrl::parse_verified(&no_np).is_none(),
        "sin clave Noise no se puede verificar"
    );
    assert!(
        ContactUrl::parse_verified(&url.replace("neomambi://contact", "https://contact")).is_none()
    );
    assert!(ContactUrl::parse_verified("neomambi://contact").is_none());
    assert!(ContactUrl::parse_verified(&url.replace("np=", "np=zz")).is_none());
}
