// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
//! Port de `ThreeNodeSimulationTest`. Objetivo §8: A y C nunca coinciden. Fase 1
//! solo enlace A–B, A se apaga; fase 2 solo enlace B–C. 100 mensajes con pérdida
//! y duplicación de tramas: ≥ 95 entregados y ninguno dos veces.

mod common;

use common::sim::{HOUR, Sim};
use std::collections::HashSet;
use std::sync::Arc;
use unbound_mesh::store::{FileStore, MemoryStore, PersistentStore};
use unbound_mesh::{MeshConfig, message_state};

#[test]
fn hundred_messages_through_an_intermittent_relay() {
    let tmp = tempfile::tempdir().unwrap();
    for seed in [21, 22, 23] {
        run_once(seed, seed == 22, tmp.path());
    }
}

fn run_once(seed: i64, restart_relay: bool, tmp: &std::path::Path) {
    let mut sim = Sim::new(seed);
    sim.net = sim.net.clone().with_loss(0.05, 0.05);
    let a = sim.add("A");
    let store: Arc<dyn PersistentStore> = if restart_relay {
        Arc::new(FileStore::open(tmp.join(format!("B{seed}"))).unwrap())
    } else {
        Arc::new(MemoryStore::new())
    };
    let b = sim.add_with("B", MeshConfig::default(), store);
    let c = sim.add("C");
    sim.pair(a, c);
    sim.consent(b, 8 * 1024 * 1024);
    sim.connect(a, b);
    let mut ids = Vec::new();
    for i in 0..100 {
        ids.push(
            sim.send(
                a,
                c,
                &format!("mensaje {i} {}", "·".repeat(i % 40)),
                12 * HOUR,
            )
            .unwrap(),
        );
        if i % 10 == 9 {
            sim.run(2_000, 500);
        }
    }
    sim.run(120_000, 1_000);
    let accepted = ids
        .iter()
        .filter(|id| sim.state(a, id) == message_state::RELAY_ACCEPTED)
        .count();
    sim.isolate(a);
    if restart_relay {
        sim.restart(b);
    }
    sim.connect(b, c);
    sim.run(180_000, 1_000);
    let delivered = sim.rec(c).message_ids();
    let unique: HashSet<&String> = delivered.iter().collect();
    assert_eq!(
        unique.len(),
        delivered.len(),
        "seed {seed}: duplicados visibles"
    );
    assert!(
        unique.len() >= 95,
        "seed {seed}: entregados {}",
        unique.len()
    );
    assert!(unique.iter().all(|u| ids.contains(u)));
    assert!(accepted >= 95, "seed {seed}: aceptados por B {accepted}");
    for m in sim.rec(c).messages() {
        assert!(m.starts_with("mensaje "));
    }
    for p in &sim.peers {
        let s = p.node.queue_stats().unwrap();
        assert_eq!(0, s.frame_errors, "{}: tramas con error interno", p.name);
        assert_eq!(0, s.storage_errors, "{}: errores de almacenamiento", p.name);
    }
    println!(
        "simulación seed={seed} reinicio={restart_relay}: aceptados por B={accepted}, entregados a C={}, tramas perdidas={}",
        unique.len(),
        sim.net.dropped_frames()
    );
}
