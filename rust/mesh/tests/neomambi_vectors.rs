// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
//! Port de `NeoMambiVectorsTest`: vectores dorados emitidos por freedom-mesh 0.1.0
//! (`vectors/neomambi-v2.json`). Cada caso decodifica, verifica y vuelve a
//! codificar exactamente los mismos bytes; la sesión Noise se completa con los
//! mensajes que produjo el lado Kotlin.

mod common;

use common::*;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;
use unbound_mesh::crypto::{self, RandomSource, X25519KeyPair};
use unbound_mesh::neomambi::{
    Announcement, ContactUrl, FilePacket, FragmentPayload, FragmentReassembler, NoisePayload,
    NoiseSession, Packet, PeerId, PrivateMessage, codec, compression, fragmenter, message_type,
    packet_flags, protocol, relay_rule, signing, tlv,
};
use unbound_mesh::noise::{HandshakePattern, HandshakeState};
use unbound_mesh::util::bytes::{from_utf8, utf8};
use unbound_mesh::util::hex;

struct Vectors {
    root: Value,
    by_name: HashMap<String, Value>,
    by_peer: HashMap<String, Value>,
}

fn load() -> Vectors {
    let root = resource("/vectors/neomambi-v2.json");
    let mut by_name = HashMap::new();
    let mut by_peer = HashMap::new();
    for id in list(&root, "identities") {
        by_name.insert(str(id, "name").to_string(), id.clone());
        by_peer.insert(str(id, "peer_id").to_string(), id.clone());
    }
    assert_eq!(2, by_name.len());
    Vectors {
        root,
        by_name,
        by_peer,
    }
}

fn no_rng() -> Option<Arc<dyn RandomSource>> {
    Some(Arc::new(NoRandom))
}

fn kp(v: &Value, k: &str) -> X25519KeyPair {
    X25519KeyPair::from_private(&arr32(v, k))
}

/// Decodifica con y sin extensiones, compara cada campo y exige re-codificación idéntica.
fn check_packet(pv: &Value) -> Packet {
    let name = str(pv, "name");
    let wire = hexv(pv, "wire");
    let p = codec::decode(&wire, false).unwrap();
    assert_eq!(p, codec::decode(&wire, true).unwrap(), "{name}");
    assert_eq!(num(pv, "version"), i64::from(p.version), "{name}");
    assert_eq!(num(pv, "type"), i64::from(p.ty), "{name}");
    assert_eq!(num(pv, "ttl"), i64::from(p.ttl), "{name}");
    assert_eq!(num(pv, "timestamp"), p.timestamp, "{name}");
    assert_eq!(num(pv, "wire_flags"), i64::from(wire[11]), "{name}"); // offset de flags en v1 y v2
    assert_eq!(
        pv["compressed"].as_bool().unwrap(),
        wire[11] & packet_flags::IS_COMPRESSED != 0,
        "{name}"
    );
    assert_eq!(str(pv, "sender"), p.sender.hex(), "{name}");
    assert_eq!(
        pv["recipient"].as_str().map(str::to_string),
        p.recipient.map(|r| r.hex()),
        "{name}"
    );
    assert_eq!(hexv(pv, "payload"), p.payload(), "{name}");
    assert_eq!(
        opt_hex(pv, "signature"),
        p.signature().map(|s| s.to_vec()),
        "{name}"
    );
    assert_eq!(str(pv, "packet_id"), hex::encode(&p.packet_id()), "{name}");
    assert_eq!(wire, codec::encode(&p).unwrap(), "{name} re-codificado");
    p
}

#[test]
fn identities_derive_like_kotlin() {
    let v = load();
    for id in v.by_name.values() {
        let noise_pub = arr32(id, "noise_public");
        assert_eq!(noise_pub, kp(id, "noise_private").public_key());
        assert_eq!(
            hexv(id, "signing_public"),
            crypto::ed25519_public_key(&arr32(id, "signing_seed")).to_vec()
        );
        assert_eq!(str(id, "peer_id"), PeerId::from_noise_key(&noise_pub).hex());
        assert_eq!(
            str(id, "fingerprint"),
            hex::encode(&PeerId::fingerprint(&noise_pub))
        );
    }
}

#[test]
fn contact_url_is_byte_identical_and_verifies() {
    let v = load();
    for id in v.by_name.values() {
        let url = ContactUrl::of(
            &arr32(id, "noise_public"),
            Some(&arr32(id, "signing_public")),
            Some(str(id, "nickname")),
        )
        .encode();
        assert_eq!(str(id, "contact_url"), url);
        let parsed = ContactUrl::parse_verified(str(id, "contact_url")).expect("verificada");
        assert_eq!(str(id, "peer_id"), parsed.peer_id_hex);
        assert_eq!(str(id, "fingerprint"), parsed.fingerprint_hex);
        assert_eq!(str(id, "nickname"), parsed.nickname);
        assert_eq!(Some(arr32(id, "noise_public")), parsed.noise_key());
        assert_eq!(Some(arr32(id, "signing_public")), parsed.signing_key());
    }
}

#[test]
fn every_packet_decodes_verifies_and_reencodes_identically() {
    let v = load();
    let (mut signed, mut compressed, mut v1) = (0, 0, 0);
    for pv in list(&v.root, "packets") {
        let p = check_packet(pv);
        if p.signature().is_some() {
            signed += 1;
            let id = &v.by_peer[str(pv, "sender")];
            assert_eq!(
                hexv(pv, "signing_preimage"),
                signing::preimage(&p),
                "{}",
                str(pv, "name")
            );
            assert_eq!(
                pv["signature_valid"].as_bool().unwrap(),
                signing::verify(&p, &hexv(id, "signing_public"))
            );
            // Ed25519 es determinista: firmar de nuevo da la misma firma.
            let unsigned = p.with_signature(None);
            assert_eq!(
                p.signature(),
                signing::sign(&unsigned, &arr32(id, "signing_seed")).signature()
            );
            let other = if str(id, "name") == "alice" {
                "bob"
            } else {
                "alice"
            };
            assert!(!signing::verify(
                &p.with_ttl(p.ttl),
                &hexv(&v.by_name[other], "signing_public")
            ));
        }
        if pv["compressed"].as_bool().unwrap() {
            compressed += 1;
        }
        if p.version == 1 {
            v1 += 1;
        }
        if p.ty == message_type::ANNOUNCE {
            let a = Announcement::decode(p.payload()).unwrap();
            assert_eq!(p.sender, PeerId::from_noise_key(&a.noise_key()));
            assert_eq!(p.payload(), a.encode());
        }
    }
    assert!(signed >= 6);
    assert_eq!(2, compressed);
    assert_eq!(2, v1);
}

fn packet<'a>(v: &'a Vectors, name: &str) -> &'a Value {
    list(&v.root, "packets")
        .iter()
        .find(|p| str(p, "name") == name)
        .expect(name)
}

#[test]
fn ttl_is_not_covered_by_signature() {
    let v = load();
    let pv = packet(&v, "announce_signed");
    let p = codec::decode(&hexv(pv, "wire"), false).unwrap();
    let id = &v.by_peer[str(pv, "sender")];
    assert!(signing::verify(
        &relay_rule::decrement(&p),
        &hexv(id, "signing_public")
    ));
    let mut wire = hexv(pv, "wire");
    let n = wire.len();
    wire[n - 70] ^= 0x01; // un byte del payload firmado
    let tampered = codec::try_decode(&wire, false);
    assert!(tampered.is_none_or(|t| !signing::verify(&t, &hexv(id, "signing_public"))));
}

#[test]
fn compression_matches_kotlin() {
    let v = load();
    let c = &v.root["compression"];
    assert!(c["compressed"].as_bool().unwrap());
    let input = hexv(c, "input");
    assert_eq!(Some(hexv(c, "output")), compression::maybe_compress(&input));
    assert_eq!(
        input,
        compression::decompress(
            &hexv(c, "output"),
            message_type::max_payload(message_type::MESSAGE)
        )
        .unwrap()
    );
}

#[test]
fn tlv_split_matches_kotlin() {
    let v = load();
    let t = &v.root["tlv8_split"];
    let value = hexv(t, "value");
    let ty = num(t, "type") as u8;
    let entries = [
        tlv::Entry::new(ty, value.clone()),
        tlv::Entry::new(2, vec![]),
        tlv::Entry::new(3, vec![9]),
    ];
    assert_eq!(hexv(t, "encoded"), tlv::encode8(&entries));
    let back = tlv::decode8(&hexv(t, "encoded")).unwrap();
    assert_eq!(Some(value.as_slice()), back.get(ty));
    assert_eq!(Some(&[][..]), back.get(2));
    assert_eq!(Some(&[9u8][..]), back.get(3));
}

#[test]
fn fragmentation_matches_kotlin_and_reassembles() {
    let v = load();
    let f = &v.root["fragmentation"];
    let original = hexv(f, "original_wire");
    let op = codec::decode(&original, false).unwrap();
    assert_eq!(original, codec::encode(&op).unwrap());
    let fid: [u8; 8] = hexv(f, "fragment_id").try_into().unwrap();
    let frames = fragmenter::wire_frames_with_id(&op, protocol::FRAGMENT_THRESHOLD, &fid).unwrap();
    let expected = list(f, "fragments");
    assert_eq!(expected.len(), frames.len());
    for (i, fv) in expected.iter().enumerate() {
        assert_eq!(hexv(fv, "wire"), frames[i], "{}", str(fv, "name"));
        check_packet(fv);
    }
    let mut r = FragmentReassembler::default();
    let mut done = None;
    for o in expected.iter().rev() {
        let fp = codec::decode(&hexv(o, "wire"), false).unwrap();
        assert!(done.is_none());
        done = r.accept(
            &fp.sender,
            &FragmentPayload::decode(fp.payload(), false).unwrap(),
            fp.timestamp,
        );
    }
    let done = done.expect("reensamblado");
    assert_eq!(op.ty, done.original_type);
    assert_eq!(original, done.encoded);
    let file = FilePacket::decode(codec::decode(&done.encoded, false).unwrap().payload()).unwrap();
    assert_eq!(op.payload(), file.encode().unwrap());
}

#[test]
fn noise_xx_handshake_and_transport_match_kotlin() {
    let v = load();
    let n = &v.root["noise_xx"];
    assert_eq!(HandshakePattern::XX.protocol_name(), str(n, "protocol"));
    let (is, ie, rs, re) = (
        kp(n, "initiator_static"),
        kp(n, "initiator_ephemeral"),
        kp(n, "responder_static"),
        kp(n, "responder_ephemeral"),
    );
    // Estado de bajo nivel: hash del handshake (prólogo vacío mezclado).
    let mut hi = HandshakeState::initiator(HandshakePattern::XX, &[], is.clone(), None, no_rng())
        .unwrap()
        .with_fixed_ephemeral(ie.clone());
    let mut hr = HandshakeState::responder(HandshakePattern::XX, &[], rs.clone(), no_rng())
        .unwrap()
        .with_fixed_ephemeral(re.clone());
    hr.read_message(&hi.write_message(&[]).unwrap()).unwrap();
    hi.read_message(&hr.write_message(&[]).unwrap()).unwrap();
    hr.read_message(&hi.write_message(&[]).unwrap()).unwrap();
    assert_eq!(hexv(n, "handshake_hash"), hi.handshake_hash().to_vec());
    // Sesión Neo Mambí: tamaños 32/96/64 y mensajes idénticos.
    let mut alice = NoiseSession::new(is.clone(), no_rng()).with_fixed_ephemeral(ie);
    let mut bob = NoiseSession::new(rs.clone(), no_rng()).with_fixed_ephemeral(re);
    let m1 = alice.initiate().unwrap();
    assert_eq!(32, m1.len());
    assert_eq!(hexv(n, "msg1"), m1);
    let s2 = bob.process(&m1);
    let o2 = s2.outgoing.unwrap();
    assert_eq!(96, o2.len());
    assert_eq!(hexv(n, "msg2"), o2);
    let s3 = alice.process(&o2);
    assert!(s3.established);
    let o3 = s3.outgoing.unwrap();
    assert_eq!(64, o3.len());
    assert_eq!(hexv(n, "msg3"), o3);
    let s4 = bob.process(&o3);
    assert!(s4.established);
    assert!(s4.outgoing.is_none());
    assert_eq!(Some(is.public_key()), bob.remote_static());
    assert_eq!(Some(rs.public_key()), alice.remote_static());
    let mut pm = 0;
    for t in list(n, "transport") {
        let i2r = str(t, "dir") == "i2r";
        let pt = hexv(t, "plaintext");
        let ct = if i2r {
            alice.encrypt(&pt)
        } else {
            bob.encrypt(&pt)
        }
        .unwrap();
        assert_eq!(hexv(t, "ciphertext"), ct);
        assert_eq!(
            pt,
            if i2r {
                bob.decrypt(&ct)
            } else {
                alice.decrypt(&ct)
            }
            .unwrap()
        );
        let np = NoisePayload::decode(&pt).unwrap();
        assert_eq!(pt, np.encode());
        if np.ty == NoisePayload::PRIVATE_MESSAGE {
            let m = PrivateMessage::decode(np.body()).unwrap();
            assert_eq!(np.body(), m.encode());
            pm += 1;
        } else if np.ty == NoisePayload::FILE_TRANSFER {
            assert_eq!(
                np.body(),
                FilePacket::decode(np.body()).unwrap().encode().unwrap()
            );
        }
    }
    assert_eq!(2, pm);
    let names = ["msg1", "msg2", "msg3"];
    let hp = list(n, "handshake_packets");
    assert_eq!(3, hp.len());
    for i in 0..3 {
        let p = check_packet(&hp[i]);
        assert_eq!(message_type::NOISE_HANDSHAKE, p.ty);
        assert_eq!(hexv(n, names[i]), p.payload());
    }
}

#[test]
fn mesh_service_transcript_interoperates() {
    let v = load();
    let tr = &v.root["meshservice_transcript"];
    let frames = list(tr, "frames");
    let a = &v.by_name["alice"];
    let b = &v.by_name["bob"];
    let alice_peer = PeerId::from_hex(str(a, "peer_id")).unwrap();
    let bob_peer = PeerId::from_hex(str(b, "peer_id")).unwrap();
    let first_id = String::from_utf8(hexv(tr, "private_message_id")).unwrap();
    let mut originals: HashMap<String, Packet> = HashMap::new();
    let mut packets = Vec::new();
    let mut ephemerals = Vec::new();
    let mut relays = 0;
    for f in frames {
        let wire = hexv(f, "wire");
        let p = codec::decode(&wire, false).unwrap();
        assert_eq!(wire, codec::encode(&p).unwrap());
        assert!(protocol::MAX_TTL >= p.ttl);
        let pid = hex::encode(&p.packet_id());
        let owner = str(&v.by_peer[&p.sender.hex()], "name");
        if owner != str(f, "from") {
            // Reenvío: mismo paquete con TTL−1 y firma intacta.
            let orig = originals.get(&pid).expect("reenvío sin original");
            assert_eq!(wire, codec::encode(&relay_rule::decrement(orig)).unwrap());
            let relayer = PeerId::from_hex(str(&v.by_name[str(f, "from")], "peer_id")).unwrap();
            assert!(relay_rule::should_relay(orig, &relayer));
            relays += 1;
            continue;
        }
        originals.insert(pid, p.clone());
        if p.ty == message_type::ANNOUNCE {
            let an = Announcement::decode(p.payload()).unwrap();
            assert_eq!(p.sender, PeerId::from_noise_key(&an.noise_key()));
            assert!(signing::verify(&p, &an.signing_key()));
            assert_eq!(
                Announcement::CAP_SIGNED_PUBLIC,
                an.capabilities & Announcement::CAP_SIGNED_PUBLIC
            );
        }
        if p.ty == message_type::LEAVE || p.ty == message_type::MESSAGE && p.is_broadcast() {
            assert!(signing::verify(
                &p,
                &hexv(&v.by_peer[&p.sender.hex()], "signing_public")
            ));
        }
        packets.push(p);
        ephemerals.push(opt_hex(f, "sender_ephemeral_private"));
    }
    assert!(relays >= 3);
    // Handshake: Rust-Bob responde a la Alice Kotlin y Rust-Alice inicia como la Kotlin.
    let hs: Vec<usize> = (0..packets.len())
        .filter(|&i| packets[i].ty == message_type::NOISE_HANDSHAKE)
        .collect();
    assert_eq!(3, hs.len());
    let (h1, h2, h3) = (&packets[hs[0]], &packets[hs[1]], &packets[hs[2]]);
    assert_eq!(alice_peer, h1.sender);
    assert_eq!(Some(bob_peer), h1.recipient);
    let alice_static = kp(a, "noise_private");
    let bob_static = kp(b, "noise_private");
    let eph =
        |i: usize| X25519KeyPair::from_private(&ephemerals[i].clone().unwrap().try_into().unwrap());
    let mut rust_bob = NoiseSession::new(bob_static, no_rng()).with_fixed_ephemeral(eph(hs[1]));
    let r2 = rust_bob.process(h1.payload());
    let r2o = r2.outgoing.unwrap();
    assert_eq!(h2.payload(), r2o.as_slice());
    assert_eq!(
        codec::encode(h2).unwrap(),
        codec::encode(&Packet::directed(
            message_type::NOISE_HANDSHAKE,
            bob_peer,
            alice_peer,
            r2o,
            h2.ttl,
            h2.timestamp
        ))
        .unwrap()
    );
    assert!(rust_bob.process(h3.payload()).established);
    assert_eq!(Some(alice_static.public_key()), rust_bob.remote_static());
    let mut rust_alice = NoiseSession::new(alice_static, no_rng()).with_fixed_ephemeral(eph(hs[0]));
    assert_eq!(h1.payload(), rust_alice.initiate().unwrap().as_slice());
    let a3 = rust_alice.process(h2.payload());
    assert!(a3.established);
    assert_eq!(h3.payload(), a3.outgoing.unwrap().as_slice());
    // Tráfico cifrado (incluido el PRIVATE_MESSAGE fragmentado) en orden.
    let mut reassembler = FragmentReassembler::default();
    let mut events: Vec<String> = Vec::new();
    let mut fragment_wires: Vec<Vec<u8>> = Vec::new();
    for packet in packets.iter().skip(hs[2] + 1) {
        let mut p = packet.clone();
        if p.ty == message_type::FRAGMENT {
            fragment_wires.push(codec::encode(&p).unwrap());
            let r = reassembler.accept(
                &p.sender,
                &FragmentPayload::decode(p.payload(), false).unwrap(),
                p.timestamp,
            );
            let Some(r) = r else { continue };
            let orig = codec::decode(&r.encoded, false).unwrap();
            // Rust fragmenta igual que Kotlin con el mismo fragmentID.
            let first = codec::decode(&fragment_wires[0], false).unwrap();
            let fid = FragmentPayload::decode(first.payload(), false)
                .unwrap()
                .fragment_id();
            let again =
                fragmenter::wire_frames_with_id(&orig, protocol::FRAGMENT_THRESHOLD, &fid).unwrap();
            assert_eq!(fragment_wires, again);
            p = orig;
        }
        if p.ty != message_type::NOISE_ENCRYPTED {
            continue;
        }
        let from_alice = p.sender == alice_peer;
        let pt = if from_alice {
            rust_bob.decrypt(p.payload())
        } else {
            rust_alice.decrypt(p.payload())
        }
        .unwrap();
        let re_ct = if from_alice {
            rust_alice.encrypt(&pt)
        } else {
            rust_bob.encrypt(&pt)
        }
        .unwrap();
        assert_eq!(p.payload(), re_ct.as_slice());
        let to = if from_alice { bob_peer } else { alice_peer };
        assert_eq!(
            codec::encode(&p).unwrap(),
            codec::encode(&Packet::directed(
                message_type::NOISE_ENCRYPTED,
                p.sender,
                to,
                p.payload().to_vec(),
                p.ttl,
                p.timestamp
            ))
            .unwrap()
        );
        let np = NoisePayload::decode(&pt).unwrap();
        match np.ty {
            NoisePayload::PRIVATE_MESSAGE => {
                let m = PrivateMessage::decode(np.body()).unwrap();
                assert_eq!(np.body(), m.encode());
                events.push(format!(
                    "PM:{}:{}",
                    m.message_id,
                    m.content.encode_utf16().count()
                ));
            }
            NoisePayload::DELIVERED => {
                events.push(format!("DELIVERED:{}", from_utf8(np.body())));
                assert_eq!(
                    pt,
                    NoisePayload::new(NoisePayload::DELIVERED, np.body().to_vec()).encode()
                );
            }
            NoisePayload::READ_RECEIPT => events.push(format!("READ:{}", from_utf8(np.body()))),
            t => events.push(format!("OTHER:{t}")),
        }
    }
    assert_eq!(5, events.len());
    assert!(
        events[0].starts_with(&format!("PM:{first_id}:")),
        "{}",
        events[0]
    );
    assert_eq!(format!("DELIVERED:{first_id}"), events[1]);
    assert_eq!(format!("READ:{first_id}"), events[2]);
    // Segundo mensaje: texto largo (40 líneas) que viajó fragmentado.
    let second_id = hex::encode(&utf8("Unbound-vector-2"));
    assert!(
        events[3].starts_with(&format!("PM:{second_id}:")),
        "{}",
        events[3]
    );
    let len: usize = events[3].rsplit(':').next().unwrap().parse().unwrap();
    assert!(len > 1000, "{}", events[3]);
    assert_eq!(format!("DELIVERED:{second_id}"), events[4]);
    assert_eq!(13, fragment_wires.len());
}
