// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
//! Frontera JNI de las reglas del servicio de malla
//! (`com.neomambi.unbound.meshcore.NativeServiceRules`, [`crate::service`]).
//!
//! Funciones puras salvo la consulta de firma, que llama a un
//! `java.util.function.BooleanSupplier` solo si hace falta; si Java lanza,
//! la excepción sigue pendiente y llega tal cual al llamante.

use super::{Fault, entry, throw_new};
use crate::service;
use jni::objects::{JClass, JIntArray, JObject};
use jni::sys::{jboolean, jint, jlong};
use jni::{Env, EnvUnowned, jni_sig, jni_str};

export!(
    Java_com_neomambi_unbound_meshcore_NativeServiceRules_nCallerVerdict(
        caller_uid: jint,
        my_uid: jint,
        same_signature: JObject<'l>,
    ) -> jint,
    |env| {
        service::caller_verdict(caller_uid, my_uid, || -> Result<bool, Fault> {
            if same_signature.is_null() {
                throw_new(env, "java/lang/NullPointerException", "argumento nulo")?;
                return Err(Fault::Jni(jni::errors::Error::JavaException));
            }
            Ok(env
                .call_method(
                    &same_signature,
                    jni_str!("getAsBoolean"),
                    jni_sig!("()Z"),
                    &[],
                )?
                .z()?)
        })
    }
);

export!(
    Java_com_neomambi_unbound_meshcore_NativeServiceRules_nSendArgsValid(
        has_contact: jboolean,
        body_len: jint,
        ttl_millis: jlong,
    ) -> jboolean,
    |_env| { Ok(service::send_args_valid(has_contact, body_len, ttl_millis)) }
);

export!(
    Java_com_neomambi_unbound_meshcore_NativeServiceRules_nBattery(
        level: jint,
        scale: jint,
        status: jint,
    ) -> JIntArray<'l>,
    |env| { battery(env, level, scale, status) }
);

/// `{porcentaje, 1 si carga}` o `null` si el aviso no trae nivel.
fn battery<'l>(
    env: &mut Env<'l>,
    level: i32,
    scale: i32,
    status: i32,
) -> Result<JIntArray<'l>, Fault> {
    match service::battery(level, scale, status) {
        None => Ok(JIntArray::default()),
        Some((percent, charging)) => {
            let out = JIntArray::new(env, 2)?;
            out.set_region(env, 0, &[percent, i32::from(charging)])?;
            Ok(out)
        }
    }
}
