// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
//! Operaciones de referencia para `NativeBench` (comparación con meshcore en la
//! JVM, ver rust/mesh/README.md). Cada operación repite `iterations` veces lo
//! mismo que `MeshBenchmark.java` hace con las clases Java, con el mismo azar
//! (`java.util.Random`), y devuelve una suma de control para que nada se descarte.

use crate::crypto::{RandomSource, X25519KeyPair};
use crate::envelope::{Envelope, sealing};
use crate::neomambi::{
    FragmentPayload, FragmentReassembler, NoiseSession, Packet, PeerId, codec, fragmenter,
    message_type, signing,
};
use crate::store::{FileStore, PersistentStore};
use crate::util::java::JavaRandom;
use std::sync::{Arc, Mutex};

const NOW: i64 = 1_800_000_000_000;

/// `SeededRandom` de las pruebas Java.
struct Seeded(Mutex<JavaRandom>);

impl RandomSource for Seeded {
    fn next_bytes(&self, out: &mut [u8]) {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .next_bytes(out);
    }
}

fn seeded(seed: i64) -> Arc<Seeded> {
    Arc::new(Seeded(Mutex::new(JavaRandom::new(seed))))
}

pub fn run(op: &str, iterations: i32, dir: Option<&str>) -> Result<i64, String> {
    let n = iterations.max(0);
    let r = seeded(1);
    let mut acc: i64 = 0;
    match op {
        "packet" => {
            let seed: [u8; 32] = r.bytes(32).try_into().map_err(|_| "azar")?;
            let sender = PeerId::from_noise_key(&X25519KeyPair::generate(&*r).public_key());
            let p = signing::sign(
                &Packet::broadcast(message_type::MESSAGE, sender, r.bytes(200), 7, NOW),
                &seed,
            );
            for _ in 0..n {
                let wire = codec::encode(&p).map_err(|e| e.to_string())?;
                let q = codec::decode(&wire, false).map_err(|e| e.to_string())?;
                acc += (wire.len() + q.payload().len()) as i64;
            }
        }
        "noise" => {
            let a = X25519KeyPair::generate(&*r);
            let b = X25519KeyPair::generate(&*r);
            let msg = r.bytes(100);
            let rnd: Arc<dyn RandomSource> = r.clone();
            for _ in 0..n {
                let mut alice = NoiseSession::new(a.clone(), Some(rnd.clone()));
                let mut bob = NoiseSession::new(b.clone(), Some(rnd.clone()));
                let m1 = alice.initiate().map_err(|e| e.to_string())?;
                let m2 = bob.process(&m1).outgoing.ok_or("msg2")?;
                let m3 = alice.process(&m2).outgoing.ok_or("msg3")?;
                if !bob.process(&m3).established {
                    return Err("handshake".into());
                }
                for _ in 0..1000 {
                    let ct = alice.encrypt(&msg).map_err(|e| e.to_string())?;
                    acc += bob.decrypt(&ct).map_err(|e| e.to_string())?.len() as i64;
                }
            }
        }
        "envelope" => {
            let alice = X25519KeyPair::generate(&*r);
            let carol = X25519KeyPair::generate(&*r);
            let id: [u8; 16] = r.bytes(16).try_into().map_err(|_| "azar")?;
            let token: [u8; 16] = r.bytes(16).try_into().map_err(|_| "azar")?;
            let header = Envelope::header_of(&id, &token, NOW + 3_600_000, 4);
            let payload =
                sealing::message_payload(NOW, &r.bytes(1024)).map_err(|e| e.to_string())?;
            let rnd: Arc<dyn RandomSource> = r.clone();
            for _ in 0..n {
                let ct = sealing::seal(&alice, &carol.public_key(), &header, &payload, rnd.clone())
                    .map_err(|e| e.to_string())?;
                let env = Envelope::new(id, token, NOW + 3_600_000, 4, 4, ct)
                    .map_err(|e| e.to_string())?;
                let o = sealing::open(&carol, &env).map_err(|e| e.to_string())?;
                acc += o.body.map_or(0, |b| b.len()) as i64;
            }
        }
        "fragment" => {
            let sender = PeerId::from_noise_key(&X25519KeyPair::generate(&*r).public_key());
            let p = Packet::broadcast(
                message_type::FILE_TRANSFER,
                sender,
                r.bytes(64 * 1024),
                7,
                NOW,
            );
            for _ in 0..n {
                let frames = fragmenter::wire_frames(&p, 512, &*r).map_err(|e| e.to_string())?;
                let mut re = FragmentReassembler::default();
                let mut done = None;
                for f in &frames {
                    let fp = codec::decode(f, false).map_err(|e| e.to_string())?;
                    let fr =
                        FragmentPayload::decode(fp.payload(), false).map_err(|e| e.to_string())?;
                    done = re.accept(&fp.sender, &fr, NOW);
                }
                acc += done.ok_or("reensamblado")?.encoded.len() as i64;
            }
        }
        "store" => {
            let s =
                FileStore::open(dir.ok_or("falta el directorio")?).map_err(|e| e.to_string())?;
            let value = r.bytes(4096);
            for i in 0..n {
                let key = format!("b.{}", i % 64);
                s.write(&key, &value).map_err(|e| e.to_string())?;
                acc += s
                    .read(&key)
                    .map_err(|e| e.to_string())?
                    .map_or(0, |v| v.len()) as i64;
            }
        }
        other => return Err(format!("operación desconocida: {other}")),
    }
    Ok(acc)
}
