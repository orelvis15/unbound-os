// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
//! Frontera JNI del historial de conversaciones
//! (`com.neomambi.unbound.meshcore.NativeMessageLog`, [`crate::history`]).
//!
//! Mismas invariantes que el módulo padre: Java solo ve un identificador en
//! un registro, todo pasa por `entry` (sin pánicos hacia la JVM) y cerrar
//! dos veces no hace nada. Las llamadas a un mismo historial se ordenan con
//! su cerrojo; `NativeMessageLog` además las sincroniza.

use super::{Fault, entry, opt_bytes, opt_string, throw_new};
use crate::history::MessageLog;
use jni::objects::{JByteArray, JClass, JString};
use jni::sys::{jboolean, jint, jlong};
use jni::{Env, EnvUnowned};
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

type Shared = Arc<Mutex<MessageLog>>;

fn logs() -> &'static Mutex<HashMap<i64, Shared>> {
    static LOGS: OnceLock<Mutex<HashMap<i64, Shared>>> = OnceLock::new();
    LOGS.get_or_init(|| Mutex::new(HashMap::new()))
}

static NEXT_LOG: AtomicI64 = AtomicI64::new(1);

fn log(handle: i64) -> Result<Shared, Fault> {
    let map = logs().lock().unwrap_or_else(|e| e.into_inner());
    map.get(&handle).cloned().ok_or(Fault::LogClosed)
}

fn locked(shared: &Shared) -> MutexGuard<'_, MessageLog> {
    shared.lock().unwrap_or_else(|e| e.into_inner())
}

/// Argumento que `NativeMessageLog` ya comprueba; si llegara nulo, la misma
/// `NullPointerException` que lanzaría Java.
fn required(env: &mut Env, s: &JString) -> Result<String, Fault> {
    match opt_string(env, s)? {
        Some(v) => Ok(v),
        None => {
            throw_new(env, "java/lang/NullPointerException", "argumento nulo")?;
            Err(Fault::Jni(jni::errors::Error::JavaException))
        }
    }
}

export!(
    Java_com_neomambi_unbound_meshcore_NativeMessageLog_nOpen(dir: JString<'l>) -> jlong,
    |env| {
        let dir = required(env, &dir)?;
        let opened = MessageLog::open(Path::new(&dir)).map_err(Fault::Io)?;
        let handle = NEXT_LOG.fetch_add(1, Ordering::SeqCst);
        logs()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(handle, Arc::new(Mutex::new(opened)));
        Ok(handle)
    }
);

export!(
    Java_com_neomambi_unbound_meshcore_NativeMessageLog_nClose(h: jlong) -> (),
    |_env| {
        let removed = logs().lock().unwrap_or_else(|e| e.into_inner()).remove(&h);
        drop(removed);
        Ok(())
    }
);

export!(
    Java_com_neomambi_unbound_meshcore_NativeMessageLog_nJson(
        h: jlong,
        contact: JString<'l>,
    ) -> JString<'l>,
    |env| {
        let shared = log(h)?;
        // Sin contacto no hay historial (Java: "[]").
        let json = match opt_string(env, &contact)? {
            Some(c) => locked(&shared).json(&c),
            None => "[]".to_string(),
        };
        Ok(JString::from_str(env, &json)?)
    }
);

export!(
    Java_com_neomambi_unbound_meshcore_NativeMessageLog_nIncoming(
        h: jlong,
        contact: JString<'l>,
        id: JString<'l>,
        body: JByteArray<'l>,
        at: jlong,
    ) -> jboolean,
    |env| {
        let shared = log(h)?;
        let (contact, id) = (required(env, &contact)?, required(env, &id)?);
        let body = opt_bytes(env, &body)?.unwrap_or_default();
        Ok(locked(&shared).incoming(&contact, &id, &body, at))
    }
);

export!(
    Java_com_neomambi_unbound_meshcore_NativeMessageLog_nOutgoing(
        h: jlong,
        contact: JString<'l>,
        id: JString<'l>,
        body: JByteArray<'l>,
        at: jlong,
    ) -> jboolean,
    |env| {
        let shared = log(h)?;
        let (contact, id) = (required(env, &contact)?, required(env, &id)?);
        let body = opt_bytes(env, &body)?.unwrap_or_default();
        Ok(locked(&shared).outgoing(&contact, &id, &body, at))
    }
);

export!(
    Java_com_neomambi_unbound_meshcore_NativeMessageLog_nState(
        h: jlong,
        id: JString<'l>,
        state: jint,
    ) -> jboolean,
    |env| {
        let shared = log(h)?;
        let id = required(env, &id)?;
        Ok(locked(&shared).state(&id, state))
    }
);

export!(
    Java_com_neomambi_unbound_meshcore_NativeMessageLog_nForget(
        h: jlong,
        contact: JString<'l>,
    ) -> (),
    |env| {
        let shared = log(h)?;
        let contact = required(env, &contact)?;
        locked(&shared).forget(&contact);
        Ok(())
    }
);
