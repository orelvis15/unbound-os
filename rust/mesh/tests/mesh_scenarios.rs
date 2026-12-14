// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
//! Port de `MeshScenarioTest`: escenarios de la especificación (§10, §13
//! MESH-01..05) sobre nodos reales y la red en memoria. A y C son contactos
//! verificados; B es un relé.

mod common;

use common::sim::{HOUR, Raw, Sim};
use common::*;
use std::sync::Arc;
use unbound_mesh::crypto;
use unbound_mesh::envelope::{Envelope, link_frame};
use unbound_mesh::neomambi::ContactUrl;
use unbound_mesh::store::{FileStore, MemoryStore};
use unbound_mesh::util::Clock;
use unbound_mesh::{
    ADD_ALREADY_KNOWN, ADD_INVALID, ADD_KEY_CHANGED, ADD_OK, ADD_SELF, MeshConfig, NodeError,
    Reason, message_state,
};

const MIB: i64 = 1024 * 1024;

fn reason(r: Result<String, NodeError>) -> Reason {
    match r {
        Err(e) => e.reason().expect("MeshException"),
        Ok(id) => panic!("aceptado: {id}"),
    }
}

// ------------------------------------------------------------------ MESH-01

#[test]
fn offline_relay_with_restarting_relay_delivers_once_with_authenticated_receipt() {
    let tmp = tempfile::tempdir().unwrap();
    let mut sim = Sim::new(1);
    let a = sim.add("A");
    let b = sim.add_with(
        "B",
        MeshConfig::default(),
        Arc::new(FileStore::open(tmp.path().join("B")).unwrap()),
    );
    let c = sim.add("C");
    sim.pair(a, c);
    sim.consent(b, 4 * MIB);
    sim.connect(a, b);
    let id = sim.send(a, c, "hola C, soy A", 6 * HOUR).unwrap();
    assert_eq!(message_state::QUEUED, sim.rec(a).states_of(&id)[0]);
    sim.settle();
    assert_eq!(
        message_state::RELAY_ACCEPTED,
        sim.state(a, &id),
        "un relé que acepta NO es entrega final"
    );
    assert_eq!(1, sim.node(b).queue_stats().unwrap().relay_items);
    // A se apaga; B reinicia desde disco (cola, consentimiento, IDs vistos).
    sim.isolate(a);
    sim.restart(b);
    assert_eq!(1, sim.node(b).queue_stats().unwrap().relay_items);
    assert!(sim.node(b).queue_stats().unwrap().relaying);
    sim.connect(b, c);
    sim.settle();
    assert_eq!(vec!["hola C, soy A"], sim.rec(c).messages());
    assert_eq!(vec![id.clone()], sim.rec(c).message_ids());
    // El recibo de C viaja de vuelta por B, que vuelve a reiniciar con él en cola.
    assert!(sim.node(b).queue_stats().unwrap().relay_items >= 2);
    sim.isolate(c);
    sim.restart(b);
    sim.connect(a, b);
    sim.settle();
    assert_eq!(message_state::DELIVERED, sim.state(a, &id));
    assert_eq!(
        vec![
            message_state::QUEUED,
            message_state::RELAY_ACCEPTED,
            message_state::DELIVERED
        ],
        sim.rec(a).states_of(&id)
    );
    assert_eq!(0, sim.node(a).queue_stats().unwrap().own_items);
    assert_eq!(1, sim.rec(c).messages().len(), "C no recibe copias extra");
}

// ------------------------------------------------------------------ §10 modelo

#[test]
fn relay_without_consent_delivers_nothing() {
    let mut sim = Sim::new(2);
    let a = sim.add("A");
    let b = sim.add("B");
    let c = sim.add("C");
    sim.pair(a, c);
    sim.connect(a, b);
    let id = sim.send(a, c, "sin permiso", 6 * HOUR).unwrap();
    sim.settle();
    assert_eq!(0, sim.node(b).queue_stats().unwrap().relay_items);
    assert_eq!(message_state::QUEUED, sim.state(a, &id));
    sim.isolate(a);
    sim.connect(b, c);
    sim.settle();
    assert_eq!(0, sim.rec(c).messages().len());
    // El consentimiento se puede revocar: borra lo retenido.
    sim.consent(b, 4 * MIB);
    sim.isolate(c);
    sim.connect(a, b);
    sim.run(90_000, 1_000);
    assert_eq!(1, sim.node(b).queue_stats().unwrap().relay_items);
    sim.node(b).allow_relay(false, 0, 0).unwrap();
    assert_eq!(0, sim.node(b).queue_stats().unwrap().relay_items);
    assert!(!sim.node(b).queue_stats().unwrap().relaying);
}

#[test]
fn expired_envelopes_are_purged_and_never_delivered() {
    let mut sim = Sim::new(3);
    let a = sim.add("A");
    let b = sim.add("B");
    let c = sim.add("C");
    sim.pair(a, c);
    sim.consent(b, 4 * MIB);
    sim.connect(a, b);
    let id = sim.send(a, c, "caduca pronto", 60_000).unwrap();
    sim.settle();
    assert_eq!(1, sim.node(b).queue_stats().unwrap().relay_items);
    sim.isolate(a);
    sim.run(60_000, 5_000);
    assert_eq!(
        0,
        sim.node(b).queue_stats().unwrap().relay_items,
        "el relé purga al caducar"
    );
    assert_eq!(message_state::EXPIRED, sim.state(a, &id));
    sim.connect(b, c);
    sim.settle();
    assert_eq!(0, sim.rec(c).messages().len());
}

#[test]
fn hop_limit_is_enforced() {
    // Control positivo: max_hops=2 llega a distancia 2 (A→R1→C).
    let mut ok = Sim::new(4);
    let a = ok.add_with(
        "A",
        MeshConfig::default().max_hops(2).unwrap(),
        Arc::new(MemoryStore::new()),
    );
    let r1 = ok.add("R1");
    let c = ok.add("C");
    ok.pair(a, c);
    ok.consent(r1, 4 * MIB);
    ok.connect(a, r1);
    ok.send(a, c, "dos saltos", 6 * HOUR).unwrap();
    ok.settle();
    ok.isolate(a);
    ok.connect(r1, c);
    ok.settle();
    assert_eq!(1, ok.rec(c).messages().len());
    // Saltos agotados: A→R1→R2→C no llega.
    let mut far = Sim::new(5);
    let a2 = far.add_with(
        "A",
        MeshConfig::default().max_hops(2).unwrap(),
        Arc::new(MemoryStore::new()),
    );
    let s1 = far.add("R1");
    let s2 = far.add("R2");
    let c2 = far.add("C");
    far.pair(a2, c2);
    far.consent(s1, 4 * MIB);
    far.consent(s2, 4 * MIB);
    far.connect(a2, s1);
    far.settle();
    far.send(a2, c2, "tres saltos", 6 * HOUR).unwrap();
    far.settle();
    far.isolate(a2);
    far.connect(s1, s2);
    far.settle();
    assert_eq!(
        0,
        far.node(s2).queue_stats().unwrap().relay_items,
        "R2 no guarda un sobre sin saltos"
    );
    far.isolate(s1);
    far.connect(s2, c2);
    far.settle();
    assert_eq!(0, far.rec(c2).messages().len());
}

#[test]
fn duplicates_across_paths_and_replays_yield_one_copy() {
    let mut sim = Sim::new(6);
    sim.net = sim.net.clone().with_loss(0.0, 0.3);
    let a = sim.add("A");
    let b1 = sim.add("B1");
    let b2 = sim.add("B2");
    let c = sim.add("C");
    sim.pair(a, c);
    sim.consent(b1, 4 * MIB);
    sim.consent(b2, 4 * MIB);
    sim.connect(a, b1);
    sim.connect(a, b2);
    let id = sim.send(a, c, "una sola vez", 6 * HOUR).unwrap();
    sim.settle();
    assert_eq!(1, sim.node(b1).queue_stats().unwrap().relay_items);
    assert_eq!(1, sim.node(b2).queue_stats().unwrap().relay_items);
    sim.isolate(a);
    sim.connect(b1, c);
    sim.connect(b2, c);
    sim.settle();
    assert_eq!(vec!["una sola vez"], sim.rec(c).messages());
    // Reinyección directa del mismo sobre: DUPLICATE y sin segunda entrega.
    let raw = Raw::attach(&sim.node(c));
    let copy = Raw::pull(&sim.node(a), &sim).remove(0);
    assert_eq!(id, copy.id_hex());
    assert_eq!(link_frame::ACK_DUPLICATE, raw.push(&copy, &sim));
    assert_eq!(1, sim.rec(c).messages().len());
}

// ------------------------------------------------------------------ MESH-02

#[test]
fn tampered_envelopes_are_discarded_without_blocking_the_authentic_one() {
    let mut sim = Sim::new(7);
    let a = sim.add("A");
    let c = sim.add("C");
    sim.pair(a, c);
    let id = sim.send(a, c, "íntegro", 6 * HOUR).unwrap();
    let env = Raw::pull(&sim.node(a), &sim).remove(0);
    let raw = Raw::attach(&sim.node(c));
    let mut ct = env.ciphertext().to_vec();
    let mid = ct.len() / 2;
    ct[mid] ^= 0x01;
    let flipped = Envelope::new(
        env.id(),
        env.token(),
        env.expires_at,
        env.max_hops.into(),
        env.hops_left.into(),
        ct,
    )
    .unwrap();
    assert_eq!(link_frame::ACK_REJECTED_INVALID, raw.push(&flipped, &sim));
    let shifted = Envelope::new(
        env.id(),
        env.token(),
        env.expires_at + 1,
        env.max_hops.into(),
        env.hops_left.into(),
        env.ciphertext().to_vec(),
    )
    .unwrap();
    assert_eq!(
        link_frame::ACK_REJECTED_INVALID,
        raw.push(&shifted, &sim),
        "la cabecera es AD"
    );
    assert_eq!(0, sim.rec(c).messages().len());
    assert_eq!(link_frame::ACK_ACCEPTED, raw.push(&env, &sim));
    assert_eq!(vec!["íntegro"], sim.rec(c).messages());
    assert_eq!(id, sim.rec(c).message_ids()[0]);
}

#[test]
fn structurally_invalid_envelopes_are_not_stored_by_relays() {
    let mut sim = Sim::new(8);
    let b = sim.add("B");
    sim.consent(b, 4 * MIB);
    let raw = Raw::attach(&sim.node(b));
    let now = sim.clock.now_millis();
    let r = SeededRandom::new(9);
    let env = |exp: i64, max: i32, left: i32| {
        use unbound_mesh::crypto::RandomSource;
        let (id, tok, ct) = (r.bytes(16), r.bytes(16), r.bytes(200));
        Envelope::new(
            id.try_into().unwrap(),
            tok.try_into().unwrap(),
            exp,
            max,
            left,
            ct,
        )
        .unwrap()
    };
    assert_eq!(
        link_frame::ACK_REJECTED_INVALID,
        raw.push(&env(now - 1, 4, 4), &sim),
        "caducado"
    );
    assert_eq!(
        link_frame::ACK_REJECTED_INVALID,
        raw.push(&env(now + 48 * HOUR, 4, 4), &sim),
        "caducidad lejana (reloj adelantado)"
    );
    assert_eq!(
        link_frame::ACK_REJECTED_INVALID,
        raw.push(&env(now + HOUR, 2, 3), &sim),
        "hops_left > max_hops"
    );
    assert_eq!(
        link_frame::ACK_REJECTED_INVALID,
        raw.push(&env(now + HOUR, 4, 0), &sim),
        "sin saltos"
    );
    assert_eq!(
        link_frame::ACK_REJECTED_POLICY,
        raw.push(&env(now + HOUR, 4, 1), &sim),
        "último salto: solo para el destinatario"
    );
    assert_eq!(0, sim.node(b).queue_stats().unwrap().relay_items);
    // Dentro del margen de reloj (24 h + 10 min) sí se acepta.
    let skewed = env(now + 24 * HOUR + 5 * 60_000, 4, 4);
    assert_eq!(link_frame::ACK_ACCEPTED, raw.push(&skewed, &sim));
    assert_eq!(1, sim.node(b).queue_stats().unwrap().relay_items);
    assert_eq!(link_frame::ACK_DUPLICATE, raw.push(&skewed, &sim));
}

// ------------------------------------------------------------------ MESH-03

#[test]
fn queue_limits_are_respected() {
    let mut sim = Sim::new(10);
    let a = sim.add_with(
        "A",
        MeshConfig::default().profile_queue_bytes(100_000),
        Arc::new(MemoryStore::new()),
    );
    let b = sim.add_with(
        "B",
        MeshConfig::default()
            .neighbour_queue_bytes(40_000)
            .profile_queue_bytes(50_000),
        Arc::new(MemoryStore::new()),
    );
    let c = sim.add("C");
    sim.pair(a, c);
    sim.pair(b, c);
    sim.consent(b, 4 * MIB);
    let big = "x".repeat(15_000);
    let mut ids = Vec::new();
    for _ in 0..6 {
        ids.push(sim.send(a, c, &big, 6 * HOUR).unwrap());
    }
    assert_eq!(
        Reason::QueueFull,
        reason(sim.send(a, c, &big, 6 * HOUR)),
        "la cola propia de 100 kB admitió 7 sobres"
    );
    sim.connect(a, b);
    sim.settle();
    let bs = sim.node(b).queue_stats().unwrap();
    assert_eq!(
        2, bs.relay_items,
        "límite por vecino (2 MiB por defecto, aquí 40 kB)"
    );
    assert!(bs.relay_bytes <= 40_000);
    let accepted = ids
        .iter()
        .filter(|id| sim.state(a, id) == message_state::RELAY_ACCEPTED)
        .count();
    assert_eq!(2, accepted);
    // Lo propio tiene prioridad: B desplaza sobres ajenos para sus mensajes, nunca al revés.
    sim.send(b, c, &big, 6 * HOUR).unwrap();
    sim.send(b, c, &big, 6 * HOUR).unwrap();
    let bs = sim.node(b).queue_stats().unwrap();
    assert_eq!(2, bs.own_items);
    assert_eq!(1, bs.relay_items);
    assert!(bs.total_bytes <= 50_000);
    sim.send(b, c, &big, 6 * HOUR).unwrap();
    assert_eq!(0, sim.node(b).queue_stats().unwrap().relay_items);
    assert_eq!(
        Reason::QueueFull,
        reason(sim.send(b, c, &big, 6 * HOUR)),
        "perfil de 50 kB con 4 sobres propios"
    );
    // Cuota de consentimiento: con 20 kB solo cabe un sobre ajeno.
    let q = sim.add("Q");
    sim.consent(q, 20_000);
    sim.connect(a, q);
    sim.settle();
    assert_eq!(1, sim.node(q).queue_stats().unwrap().relay_items);
    // Bajar la cuota descarta lo que sobra.
    sim.consent(q, 1_000);
    assert_eq!(0, sim.node(q).queue_stats().unwrap().relay_items);
}

#[test]
fn low_battery_stops_relaying_and_resumes_when_charged() {
    let mut sim = Sim::new(11);
    let a = sim.add("A");
    let b = sim.add("B");
    let c = sim.add("C");
    sim.pair(a, c);
    sim.consent(b, 4 * MIB);
    sim.node(b).set_battery_level(15, false).unwrap();
    assert!(!sim.node(b).queue_stats().unwrap().relaying);
    sim.connect(a, b);
    let id = sim.send(a, c, "batería", 6 * HOUR).unwrap();
    sim.settle();
    assert_eq!(0, sim.node(b).queue_stats().unwrap().relay_items);
    assert_eq!(message_state::QUEUED, sim.state(a, &id));
    sim.node(b).set_battery_level(60, false).unwrap();
    sim.run(70_000, 1_000); // reintento tras el rechazo por política
    assert_eq!(1, sim.node(b).queue_stats().unwrap().relay_items);
    assert_eq!(message_state::RELAY_ACCEPTED, sim.state(a, &id));
    sim.isolate(a);
    sim.node(b).set_battery_level(19, false).unwrap();
    sim.connect(b, c);
    sim.settle();
    assert_eq!(
        0,
        sim.rec(c).messages().len(),
        "con batería baja no se reenvía"
    );
    sim.node(b).set_battery_level(19, true).unwrap();
    sim.settle();
    assert_eq!(1, sim.rec(c).messages().len());
}

// ------------------------------------------------------------------ MESH-05

#[test]
fn key_change_warns_requires_verification_and_never_reveals_content() {
    let mut sim = Sim::new(12);
    let a = sim.add("A");
    let b = sim.add("B");
    let c = sim.add_with(
        "C",
        MeshConfig::default().nickname("Carmen"),
        Arc::new(MemoryStore::new()),
    );
    sim.pair(a, c);
    let cid = sim.contact_id_of(a, c);
    sim.consent(b, 4 * MIB);
    // C reinstala: identidad nueva con el mismo nombre. Conoce a A de nuevo.
    sim.isolate(c);
    let c2 = sim.add_with(
        "C2",
        MeshConfig::default().nickname("Carmen"),
        Arc::new(MemoryStore::new()),
    );
    assert_eq!(
        ADD_OK,
        sim.node(c2)
            .add_contact(&sim.node(a).get_identity_url())
            .unwrap()
    );
    sim.connect(a, b);
    let old = sim.send(a, c, "sobre antiguo", 6 * HOUR).unwrap();
    sim.settle();
    sim.isolate(a);
    sim.connect(b, c2);
    sim.settle();
    assert_eq!(
        0,
        sim.rec(c2).messages().len(),
        "otra identidad no puede leerlo"
    );
    // A escanea la tarjeta nueva: aviso, pendientes cancelados, envíos bloqueados.
    assert_eq!(
        ADD_KEY_CHANGED,
        sim.node(a)
            .add_contact(&sim.node(c2).get_identity_url())
            .unwrap()
    );
    assert_eq!(vec![cid.clone()], sim.rec(a).identity_changes());
    assert_eq!(message_state::REJECTED, sim.state(a, &old));
    assert_eq!(
        Reason::IdentityChanged,
        reason(sim.node(a).send_local(&cid, Some(b"bloqueado"), HOUR))
    );
    let json = sim.node(a).list_contacts_json().unwrap();
    assert!(json.contains("\"status\":\"IDENTITY_CHANGED\""), "{json}");
    assert!(
        json.contains(&format!(
            "\"pendingFingerprint\":\"{}\"",
            sim.node(c2).fingerprint()
        )),
        "{json}"
    );
    // Nueva verificación explícita: a partir de aquí se cifra para la clave nueva.
    assert!(sim.node(a).confirm_identity_change(&cid).unwrap());
    assert_eq!(cid, sim.contact_id_of(a, c2));
    sim.isolate(b);
    sim.connect(a, c2);
    sim.node(a)
        .send_local(&cid, Some(b"tras verificar"), HOUR)
        .unwrap();
    sim.settle();
    assert_eq!(vec!["tras verificar"], sim.rec(c2).messages());
}

#[test]
fn partial_key_match_is_a_key_change_and_same_name_can_be_forced_as_new() {
    let mut sim = Sim::new(13);
    let a = sim.add("A");
    let c = sim.add_with(
        "C",
        MeshConfig::default().nickname("Luis"),
        Arc::new(MemoryStore::new()),
    );
    sim.pair(a, c);
    let real = ContactUrl::parse_verified(&sim.node(c).get_identity_url()).unwrap();
    let other_signing = crypto::ed25519_public_key(&[0; 32]);
    let forged = ContactUrl::of(
        &real.noise_key().unwrap(),
        Some(&other_signing),
        Some("Luis"),
    )
    .encode();
    assert_eq!(ADD_KEY_CHANGED, sim.node(a).add_contact(&forged).unwrap());
    assert_eq!(1, sim.rec(a).identity_changes().len());
    // Escanear de nuevo la tarjeta auténtica restablece la verificación.
    assert_eq!(
        ADD_ALREADY_KNOWN,
        sim.node(a)
            .add_contact(&sim.node(c).get_identity_url())
            .unwrap()
    );
    assert!(
        sim.node(a)
            .list_contacts_json()
            .unwrap()
            .contains("\"status\":\"VERIFIED\"")
    );
    let other_luis = sim.add_with(
        "L2",
        MeshConfig::default().nickname("Luis"),
        Arc::new(MemoryStore::new()),
    );
    assert_eq!(
        ADD_OK,
        sim.node(a)
            .add_contact_as_new(&sim.node(other_luis).get_identity_url())
            .unwrap()
    );
    assert_eq!(2, sim.node(a).list_contacts().unwrap().len());
    assert_eq!(
        ADD_SELF,
        sim.node(a)
            .add_contact(&sim.node(a).get_identity_url())
            .unwrap()
    );
    assert_eq!(
        ADD_INVALID,
        sim.node(a).add_contact("neomambi://contact?p=00").unwrap()
    );
}

// ------------------------------------------------------------------ revocación y en vivo

#[test]
fn revoke_peer_cancels_and_purges() {
    let mut sim = Sim::new(14);
    let a = sim.add("A");
    let c = sim.add("C");
    sim.pair(a, c);
    let cid = sim.contact_id_of(a, c);
    let id = sim.send(a, c, "pendiente", 6 * HOUR).unwrap();
    assert_eq!(1, sim.node(a).queue_stats().unwrap().own_items);
    assert!(sim.node(a).revoke_peer(&cid).unwrap());
    assert_eq!(message_state::REJECTED, sim.state(a, &id));
    assert_eq!(0, sim.node(a).queue_stats().unwrap().own_items);
    assert!(sim.node(a).list_contacts().unwrap().is_empty());
    assert_eq!(
        Reason::UnknownContact,
        reason(sim.node(a).send_local(&cid, Some(b"x"), HOUR))
    );
    sim.connect(a, c);
    sim.settle();
    assert_eq!(0, sim.rec(c).messages().len());
}

#[test]
fn live_delivery_over_noise_xx_is_exactly_once() {
    let mut sim = Sim::new(15);
    let a = sim.add("A");
    let c = sim.add("C");
    sim.pair(a, c);
    let until = sim.clock.now_millis() + HOUR;
    sim.node(a).set_discovery_enabled(true, until).unwrap();
    sim.node(c).set_discovery_enabled(true, until).unwrap();
    sim.connect(a, c);
    sim.run(12_000, 1_000);
    assert!(
        sim.node(a)
            .list_contacts_json()
            .unwrap()
            .contains("\"present\":true")
    );
    let id = sim.send(a, c, "en vivo", HOUR).unwrap();
    sim.run(5_000, 500);
    assert_eq!(vec!["en vivo"], sim.rec(c).messages());
    assert_eq!(message_state::DELIVERED, sim.state(a, &id));
    assert_eq!(0, sim.node(a).queue_stats().unwrap().own_items);
    // Sin extensión 0x30 (como un nodo Neo Mambí) sigue funcionando por Noise.
    let mut nm = Sim::new(16);
    let x = nm.add_with(
        "X",
        MeshConfig::default().unbound_extensions(false),
        Arc::new(MemoryStore::new()),
    );
    let y = nm.add_with(
        "Y",
        MeshConfig::default().unbound_extensions(false),
        Arc::new(MemoryStore::new()),
    );
    nm.pair(x, y);
    nm.node(x).set_discovery_enabled(true, until).unwrap();
    nm.node(y).set_discovery_enabled(true, until).unwrap();
    nm.connect(x, y);
    nm.run(12_000, 1_000);
    let id2 = nm.send(x, y, "solo Noise", HOUR).unwrap();
    nm.run(5_000, 500);
    assert_eq!(vec!["solo Noise"], nm.rec(y).messages());
    assert_eq!(message_state::DELIVERED, nm.state(x, &id2));
}

#[test]
fn invalid_arguments_are_refused() {
    let mut sim = Sim::new(17);
    let a = sim.add("A");
    let c = sim.add("C");
    sim.pair(a, c);
    let cid = sim.contact_id_of(a, c);
    for ttl in [0, -1, 24 * HOUR + 1] {
        assert_eq!(
            Reason::InvalidArgument,
            reason(sim.node(a).send_local(&cid, Some(b"x"), ttl)),
            "ttl {ttl}"
        );
    }
    assert_eq!(
        Reason::InvalidArgument,
        reason(sim.node(a).send_local(&cid, Some(&[0; 20_000]), HOUR)),
        "cuerpo > 16 KiB"
    );
    assert_eq!(
        Reason::InvalidArgument,
        reason(sim.node(a).send_local(&cid, None, HOUR)),
        "cuerpo nulo"
    );
    assert_eq!(
        message_state::UNKNOWN,
        sim.node(a).get_message_state(&"00".repeat(16)).unwrap()
    );
    sim.send(a, c, "a purgar", HOUR).unwrap();
    sim.node(a).purge_queue().unwrap();
    assert_eq!(0, sim.node(a).queue_stats().unwrap().own_items);
}
