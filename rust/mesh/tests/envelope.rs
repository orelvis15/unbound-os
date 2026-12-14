// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
//! Port de `EnvelopeTest`: sobre 0x30 con Noise_X, cabecera inmutable como AD,
//! hops_left mutable y límites.

mod common;

use common::*;
use std::sync::Arc;
use unbound_mesh::Error;
use unbound_mesh::crypto::{RandomSource, X25519KeyPair, random_array};
use unbound_mesh::envelope::{self, Envelope, LinkFrame, OfferEntry, link_frame, sealing, tokens};
use unbound_mesh::util::ByteWriter;

const NOW: i64 = 1_800_000_000_000;

struct Fixture {
    rnd: Arc<SeededRandom>,
    alice: X25519KeyPair,
    carol: X25519KeyPair,
    mallory: X25519KeyPair,
}

fn fixture() -> Fixture {
    let rnd = Arc::new(SeededRandom::new(7));
    let alice = X25519KeyPair::generate(&*rnd);
    let carol = X25519KeyPair::generate(&*rnd);
    let mallory = X25519KeyPair::generate(&*rnd);
    Fixture {
        rnd,
        alice,
        carol,
        mallory,
    }
}

impl Fixture {
    fn seal(&self, body: &[u8], max_hops: i32) -> Envelope {
        let k = tokens::pair_key(
            self.alice.private_key(),
            &self.alice.public_key(),
            &self.carol.public_key(),
        )
        .unwrap();
        let id = random_array::<16>(&*self.rnd);
        let token = tokens::token(&k, &self.carol.public_key(), tokens::epoch_hour(NOW));
        let header = Envelope::header_of(&id, &token, NOW + 3_600_000, max_hops as u8);
        let payload = sealing::message_payload(NOW, body).unwrap();
        let ct = sealing::seal(
            &self.alice,
            &self.carol.public_key(),
            &header,
            &payload,
            self.rnd.clone(),
        )
        .unwrap();
        Envelope::new(id, token, NOW + 3_600_000, max_hops, max_hops, ct).unwrap()
    }
}

fn expect_wire<T: std::fmt::Debug>(r: Result<T, Error>) {
    match r {
        Err(Error::Wire(_)) => {}
        other => panic!("se esperaba WireFormatException: {other:?}"),
    }
}

fn expect_any_failure<T: std::fmt::Debug>(r: Result<T, Error>) {
    match r {
        Err(Error::Wire(_) | Error::InvalidArgument(_)) => {}
        other => panic!("se esperaba un rechazo: {other:?}"),
    }
}

#[test]
fn round_trip_authenticates_sender() {
    let f = fixture();
    let e = Envelope::decode(&f.seal(b"hola C", 4).encode()).unwrap();
    let o = sealing::open(&f.carol, &e).unwrap();
    assert_eq!(f.alice.public_key(), o.sender_static);
    assert_eq!(sealing::KIND_MESSAGE, o.kind);
    assert_eq!(NOW, o.time);
    assert_eq!(Some(b"hola C".to_vec()), o.body);
}

#[test]
fn every_byte_flip_in_header_or_ciphertext_is_detected() {
    let f = fixture();
    let wire = f.seal(b"integridad", 4).encode();
    let hops_left_offset = envelope::HEADER_SIZE;
    let mut detected = 0;
    for i in 0..wire.len() {
        if i == hops_left_offset {
            continue;
        }
        let mut t = wire.clone();
        t[i] ^= 0x01;
        let e = match Envelope::decode(&t) {
            Ok(e) => e,
            Err(Error::Wire(_)) => {
                detected += 1;
                continue;
            }
            Err(other) => panic!("{other:?}"),
        };
        match sealing::open(&f.carol, &e) {
            Err(Error::Crypto(_)) => detected += 1,
            other => panic!("byte {i} alterado y aceptado: {other:?}"),
        }
    }
    assert_eq!(wire.len() - 1, detected);
}

#[test]
fn hops_left_is_mutable_outside_the_ad() {
    let f = fixture();
    let e = f.seal(b"saltos", 4);
    let o = sealing::open(&f.carol, &e.with_hops_left(1)).unwrap();
    assert_eq!(Some(b"saltos".to_vec()), o.body);
}

#[test]
fn other_recipient_cannot_open() {
    let f = fixture();
    match sealing::open(&f.mallory, &f.seal(b"secreto", 4)) {
        Err(Error::Crypto(_)) => {} // correcto: MESH-05, sin revelar contenido a otra identidad
        other => panic!("otra identidad abrió el sobre: {other:?}"),
    }
}

#[test]
fn length_is_validated_before_allocating() {
    let header = Envelope::header_of(&[0; 16], &[0; 16], NOW, 4);
    let mut huge = ByteWriter::new();
    huge.bytes(&header).u8(4).u16(0xFFFF);
    expect_wire(Envelope::decode(&huge.into_vec()));
    let mut lying = ByteWriter::new();
    lying.bytes(&header).u8(4).u16(100).bytes(&[0; 10]);
    expect_wire(Envelope::decode(&lying.into_vec()));
    let mut hops5 = Envelope::header_of(&[0; 16], &[0; 16], NOW, 4);
    let n = hops5.len();
    hops5[n - 1] = 5;
    let mut bad = ByteWriter::new();
    bad.bytes(&hops5).u8(4).u16(1).bytes(&[0]);
    expect_wire(Envelope::decode(&bad.into_vec()));
    expect_wire(Envelope::decode(&vec![0u8; envelope::MAX_ENCODED + 1]));
}

#[test]
fn body_limit_and_padding_buckets() {
    let f = fixture();
    assert_eq!(
        f.seal(&[0; 1], 4).ciphertext_length(),
        f.seal(&[0; 100], 4).ciphertext_length()
    );
    assert!(f.seal(&vec![0; sealing::MAX_BODY], 4).ciphertext_length() <= envelope::MAX_CIPHERTEXT);
    // El recibo ocupa lo mismo que un mensaje corto: un relé no los distingue por tamaño.
    let header = Envelope::header_of(&[0; 16], &[0; 16], NOW, 4);
    let rnd: Arc<dyn RandomSource> = f.rnd.clone();
    let receipt = sealing::seal(
        &f.alice,
        &f.carol.public_key(),
        &header,
        &sealing::receipt_payload(&[0; 16], NOW),
        rnd,
    )
    .unwrap();
    assert_eq!(f.seal(&[0; 10], 4).ciphertext_length(), receipt.len());
    match sealing::message_payload(NOW, &vec![0; sealing::MAX_BODY + 1]) {
        Err(Error::InvalidArgument(_)) => {}
        other => panic!("cuerpo demasiado grande aceptado: {other:?}"),
    }
}

#[test]
fn destination_tokens_rotate_and_match_on_both_sides() {
    let f = fixture();
    let ka = tokens::pair_key(
        f.alice.private_key(),
        &f.alice.public_key(),
        &f.carol.public_key(),
    )
    .unwrap();
    let kc = tokens::pair_key(
        f.carol.private_key(),
        &f.carol.public_key(),
        &f.alice.public_key(),
    )
    .unwrap();
    assert_eq!(*ka, *kc);
    let h = tokens::epoch_hour(NOW);
    let to_carol = tokens::token(&ka, &f.carol.public_key(), h);
    assert_eq!(to_carol, tokens::token(&kc, &f.carol.public_key(), h));
    assert_ne!(
        to_carol,
        tokens::token(&ka, &f.carol.public_key(), h + 1),
        "cambia cada hora"
    );
    assert_ne!(
        to_carol,
        tokens::token(&ka, &f.alice.public_key(), h),
        "distinto por sentido"
    );
    let km = tokens::pair_key(
        f.mallory.private_key(),
        &f.mallory.public_key(),
        &f.carol.public_key(),
    )
    .unwrap();
    assert_ne!(
        to_carol,
        tokens::token(&km, &f.carol.public_key(), h),
        "distinto por pareja"
    );
    assert_eq!(envelope::TOKEN_SIZE, to_carol.len());
}

#[test]
fn link_frames_round_trip_and_are_bounded() {
    let e = Envelope::new([0; 16], [0; 16], NOW, 4, 3, vec![0; 40]).unwrap();
    let f: LinkFrame = link_frame::decode(&link_frame::envelope(&e)).unwrap();
    assert_eq!(link_frame::ENVELOPE, f.subtype);
    assert_eq!(e.encode(), f.envelope.unwrap().encode());
    let oe = OfferEntry {
        id: [0; 16],
        token: [0; 16],
        ciphertext_length: 40,
        expires_at: NOW,
        hops_left: 3,
    };
    let of = link_frame::decode(&link_frame::offer(&[oe.clone(), oe]).unwrap()).unwrap();
    assert_eq!(2, of.offers.len());
    assert_eq!(40, of.offers[0].ciphertext_length);
    let ack =
        link_frame::decode(&link_frame::hop_ack(&[[0; 16]], &[link_frame::ACK_DUPLICATE]).unwrap())
            .unwrap();
    assert_eq!(link_frame::ACK_DUPLICATE, ack.ack_codes[0]);
    let mut nine = ByteWriter::new();
    nine.u8(link_frame::EXT_VERSION)
        .u8(link_frame::REQUEST)
        .u8(9)
        .bytes(&[0; 9 * 16]);
    expect_any_failure(link_frame::decode(&nine.into_vec()));
    expect_any_failure(link_frame::decode(&[2, 1, 0]));
}
