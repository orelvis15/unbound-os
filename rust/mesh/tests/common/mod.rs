// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
//! Utilidades de prueba compartidas (equivalentes a `testutil` de meshcore).
#![allow(dead_code)]

pub mod sim;

use serde_json::Value;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicI64, Ordering};
use unbound_mesh::crypto::RandomSource;
use unbound_mesh::util::Clock;
use unbound_mesh::util::hex;
use unbound_mesh::util::java::JavaRandom;

/// Recursos de prueba de meshcore, leídos en su sitio (no se copian).
pub fn resource_path(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../apps/meshcore/src/test/resources")
        .join(rel.trim_start_matches('/'))
}

pub fn resource(rel: &str) -> Value {
    let p = resource_path(rel);
    let text = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    serde_json::from_str(&text).expect("JSON válido")
}

pub fn str<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or_else(|| panic!("falta {k}"))
}

pub fn opt_hex(v: &Value, k: &str) -> Option<Vec<u8>> {
    v.get(k)
        .and_then(|x| x.as_str())
        .map(|s| hex::decode(s).expect("hex"))
}

pub fn hexv(v: &Value, k: &str) -> Vec<u8> {
    opt_hex(v, k).unwrap_or_else(|| panic!("falta {k}"))
}

pub fn arr32(v: &Value, k: &str) -> [u8; 32] {
    hexv(v, k).try_into().expect("32 bytes")
}

pub fn num(v: &Value, k: &str) -> i64 {
    v[k].as_i64().unwrap_or_else(|| panic!("falta {k}"))
}

pub fn list<'a>(v: &'a Value, k: &str) -> &'a Vec<Value> {
    v[k].as_array().unwrap_or_else(|| panic!("falta {k}"))
}

pub fn h(s: &str) -> Vec<u8> {
    hex::decode(s).expect("hex")
}

/// `SeededRandom`: `java.util.Random` con semilla, solo para pruebas.
pub struct SeededRandom(Mutex<JavaRandom>);

impl SeededRandom {
    pub fn new(seed: i64) -> Self {
        SeededRandom(Mutex::new(JavaRandom::new(seed)))
    }
}

impl RandomSource for SeededRandom {
    fn next_bytes(&self, out: &mut [u8]) {
        self.0.lock().unwrap().next_bytes(out);
    }
}

/// Fuente que falla si se usa: comprueba que un camino no consume aleatoriedad.
pub struct NoRandom;

impl RandomSource for NoRandom {
    fn next_bytes(&self, _out: &mut [u8]) {
        panic!("no se esperaba consumir aleatoriedad");
    }
}

/// `TestClock`: reloj manual.
pub struct TestClock(AtomicI64);

impl TestClock {
    pub fn new(start: i64) -> Self {
        TestClock(AtomicI64::new(start))
    }

    pub fn set(&self, t: i64) {
        self.0.store(t, Ordering::SeqCst);
    }

    pub fn advance(&self, ms: i64) {
        self.0.fetch_add(ms, Ordering::SeqCst);
    }
}

impl Clock for TestClock {
    fn now_millis(&self) -> i64 {
        self.0.load(Ordering::SeqCst)
    }
}
