// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
//! Frontera JNI de los enlaces Bluetooth LE
//! (`com.neomambi.unbound.meshcore.NativeBleLinks`, [`crate::ble`]).
//!
//! Un evento entra con los campos de `BleEvent` y salen, en una sola llamada,
//! el plazo siguiente y las órdenes (formato en `NativeBleLinks.on`). Mismas
//! invariantes que el módulo padre.

use super::{Fault, entry, opt_bytes, opt_string};
use crate::ble::{BleLinks, Command, Event};
use crate::util::bytes::ByteWriter;
use jni::objects::{JByteArray, JClass, JString};
use jni::sys::{jboolean, jint, jlong};
use jni::{Env, EnvUnowned};
use std::collections::HashMap;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

type Shared = Arc<Mutex<BleLinks>>;

fn tables() -> &'static Mutex<HashMap<i64, Shared>> {
    static TABLES: OnceLock<Mutex<HashMap<i64, Shared>>> = OnceLock::new();
    TABLES.get_or_init(|| Mutex::new(HashMap::new()))
}

static NEXT: AtomicI64 = AtomicI64::new(1);

export!(
    Java_com_neomambi_unbound_meshcore_NativeBleLinks_nOpen() -> jlong,
    |_env| {
        let handle = NEXT.fetch_add(1, Ordering::SeqCst);
        tables()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(handle, Arc::new(Mutex::new(BleLinks::new())));
        Ok(handle)
    }
);

export!(
    Java_com_neomambi_unbound_meshcore_NativeBleLinks_nClose(h: jlong) -> (),
    |_env| {
        let removed = tables()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&h);
        drop(removed);
        Ok(())
    }
);

export!(
    Java_com_neomambi_unbound_meshcore_NativeBleLinks_nEvent(
        h: jlong,
        kind: jint,
        conn: jlong,
        addr: JString<'l>,
        value: jint,
        ok: jboolean,
        frame: JByteArray<'l>,
        now: jlong,
    ) -> JByteArray<'l>,
    |env| {
        let shared = tables()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&h)
            .cloned()
            .ok_or(Fault::BleClosed)?;
        let addr = opt_string(env, &addr)?.unwrap_or_default();
        let frame = opt_bytes(env, &frame)?.unwrap_or_default();
        let mut links = shared.lock().unwrap_or_else(|e| e.into_inner());
        let commands = match event(kind, conn, &addr, value, ok, &frame) {
            Some(e) => links.on(e, now),
            None => Vec::new(),
        };
        let bytes = encode(links.deadline(), &commands);
        Ok(env.byte_array_from_slice(&bytes)?)
    }
);

/// Los números de `BleEvent.java`.
fn event<'a>(
    kind: i32,
    conn: i64,
    addr: &'a str,
    value: i32,
    ok: bool,
    frame: &'a [u8],
) -> Option<Event<'a>> {
    Some(match kind {
        1 => Event::Start { ready: ok },
        2 => Event::Stop,
        3 => Event::Radio { ready: ok },
        4 => Event::Opened {
            ok,
            scanning: value != 0,
        },
        5 => Event::ScanHit { addr },
        6 => Event::ClientState {
            conn,
            connected: ok,
        },
        7 => Event::Services { conn, ok },
        8 => Event::ClientMtu {
            conn,
            mtu: value,
            ok,
        },
        9 => Event::Subscribed { conn, ok },
        10 => Event::Written { conn, ok },
        11 => Event::ClientFrame { conn, frame },
        12 => Event::ServerGone { addr },
        13 => Event::ServerMtu { addr, mtu: value },
        14 => Event::ServerSubscribed { addr, enable: ok },
        15 => Event::ServerFrame { addr, frame },
        16 => Event::Notified,
        17 => Event::Send { link: addr, frame },
        18 => Event::Tick,
        _ => return None,
    })
}

/// Formato en `NativeBleLinks.on`; los números, en `BleCommand.java`.
fn encode(deadline: Option<i64>, commands: &[Command]) -> Vec<u8> {
    let mut w = ByteWriter::new();
    w.u64(deadline.unwrap_or(-1)).u32(commands.len() as u32);
    for c in commands {
        match c {
            Command::Open => put(&mut w, 1, 0, 0, None, None),
            Command::Close => put(&mut w, 2, 0, 0, None, None),
            Command::RestartScan => put(&mut w, 3, 0, 0, None, None),
            Command::Connect { conn, addr } => put(&mut w, 4, *conn, 0, Some(addr), None),
            Command::Discover { conn } => put(&mut w, 5, *conn, 0, None, None),
            Command::RequestMtu { conn, mtu } => put(&mut w, 6, *conn, *mtu, None, None),
            Command::Subscribe { conn } => put(&mut w, 7, *conn, 0, None, None),
            Command::Write { conn, frame } => put(&mut w, 8, *conn, 0, None, Some(frame)),
            Command::Disconnect { conn } => put(&mut w, 9, *conn, 0, None, None),
            Command::Notify { addr, frame } => put(&mut w, 10, 0, 0, Some(addr), Some(frame)),
            Command::LinkUp {
                conn,
                id,
                max_frame,
            } => put(&mut w, 11, *conn, *max_frame, Some(id), None),
            Command::LinkDown { id } => put(&mut w, 12, 0, 0, Some(id), None),
            Command::LinkMtu { id, max_frame } => put(&mut w, 13, 0, *max_frame, Some(id), None),
            Command::Frame { id, frame } => put(&mut w, 14, 0, 0, Some(id), Some(frame)),
        }
    }
    w.into_vec()
}

fn put(
    w: &mut ByteWriter,
    op: u8,
    conn: i64,
    value: i32,
    id: Option<&String>,
    frame: Option<&Vec<u8>>,
) {
    w.u8(op).u64(conn).u32(value as u32);
    for part in [id.map(|s| s.as_bytes()), frame.map(Vec::as_slice)] {
        match part {
            None => w.u32(0),
            Some(b) => w.u32(b.len() as u32 + 1).bytes(b),
        };
    }
}
