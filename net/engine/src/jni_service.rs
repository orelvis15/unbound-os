//! Frontera JNI de las reglas de los servicios del túnel
//! ([`unbound_policy::service`]): `NativeCore.svc*`, que usa
//! `apps/tunnel/.../core/NativeServiceRules.java`.
//!
//! Mismas reglas que [`crate::jni_core`]: ningún pánico cruza la frontera,
//! una excepción de un cierre de Java corta la decisión en el mismo punto y
//! sale tal cual, no se guarda nada de Java entre llamadas (el estado del
//! permiso de cambio de modo y del vigía vive en arrays de Java que se leen
//! y se escriben en cada llamada) y no hay `unsafe`.
//!
//! Los argumentos que Java no admite (un array con otra longitud, una
//! semilla corta) los rechaza `NativeServiceRules` antes de llegar aquí; si
//! llegaran, se devuelve `null` o se deja una `NullPointerException`.

use std::collections::VecDeque;

use jni::errors::{Result, ThrowRuntimeExAndDefault};
use jni::objects::{
    JByteArray, JClass, JIntArray, JLongArray, JObject, JObjectArray, JString, JValue,
};
use jni::sys::{jboolean, jint, jlong};
use jni::{jni_sig, jni_str, Env, EnvUnowned};
use unbound_policy::bridges;
use unbound_policy::jlang::{utf16, JavaString};
use unbound_policy::service::{self, ModeEnv, ModeGate};

use crate::jni_core::{guarded, new_string, new_string_array, null_argument, read_string};

/// `long[2]` de Java → permiso de cambio de modo; `None` si no es válido.
fn read_gate(env: &mut Env<'_>, gate: &JLongArray<'_>) -> Result<Option<ModeGate>> {
    if gate.is_null() {
        return Err(null_argument(env));
    }
    if gate.len(env)? != 2 {
        return Ok(None);
    }
    let mut buf = [0i64; 2];
    gate.get_region(env, 0, &mut buf)?;
    Ok(Some(ModeGate {
        nonce: buf[0],
        expires: buf[1],
    }))
}

fn write_gate(env: &Env<'_>, gate: &JLongArray<'_>, g: ModeGate) -> Result<()> {
    gate.set_region(env, 0, &[g.nonce, g.expires])
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_neomambi_unbound_tunnel_core_NativeCore_svcCallerVerdict<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    caller_uid: jint,
    my_uid: jint,
    same_signature: JObject<'local>,
) -> jint {
    env.with_env(|env| -> Result<jint> {
        guarded(|| {
            service::caller_verdict(caller_uid, my_uid, || {
                if same_signature.is_null() {
                    return Err(null_argument(env));
                }
                env.call_method(
                    &same_signature,
                    jni_str!("getAsBoolean"),
                    jni_sig!("()Z"),
                    &[],
                )?
                .z()
            })
        })
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_neomambi_unbound_tunnel_core_NativeCore_svcGateIssue<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    gate: JLongArray<'local>,
    now: jlong,
    random: JObject<'local>,
) -> jlong {
    env.with_env(|env| -> Result<jlong> {
        let Some(mut g) = read_gate(env, &gate)? else {
            return Ok(0);
        };
        if random.is_null() {
            return Err(null_argument(env));
        }
        let n = guarded(|| {
            g.issue(now, || {
                env.call_method(&random, jni_str!("getAsLong"), jni_sig!("()J"), &[])?
                    .j()
            })
        })?;
        write_gate(env, &gate, g)?;
        Ok(n)
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_neomambi_unbound_tunnel_core_NativeCore_svcGateConsume<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    gate: JLongArray<'local>,
    candidate: jlong,
    now: jlong,
) -> jboolean {
    env.with_env(|env| -> Result<jboolean> {
        let Some(mut g) = read_gate(env, &gate)? else {
            return Ok(false);
        };
        let valid = guarded(|| Ok(g.consume(candidate, now)))?;
        write_gate(env, &gate, g)?;
        Ok(valid)
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

/// `ServiceRuleSet.ModeEnv` de Java durante una llamada.
struct JavaModeEnv<'a, 'local> {
    env: &'a mut Env<'local>,
    target: &'a JObject<'local>,
}

impl ModeEnv for JavaModeEnv<'_, '_> {
    type Error = jni::errors::Error;

    fn needs_consent(&mut self) -> Result<bool> {
        self.env
            .call_method(self.target, jni_str!("needsConsent"), jni_sig!("()Z"), &[])?
            .z()
    }

    fn vpn_configured(&mut self) -> Result<bool> {
        self.env
            .call_method(self.target, jni_str!("vpnConfigured"), jni_sig!("()Z"), &[])?
            .z()
    }

    fn apply(&mut self, mode: i32) -> Result<()> {
        self.env.call_method(
            self.target,
            jni_str!("apply"),
            jni_sig!("(I)V"),
            &[JValue::Int(mode)],
        )?;
        Ok(())
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_neomambi_unbound_tunnel_core_NativeCore_svcModeChange<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    nonce_valid: jboolean,
    mode: jint,
    target: JObject<'local>,
) -> jint {
    env.with_env(|env| -> Result<jint> {
        guarded(|| {
            // Java solo toca el entorno a partir de la consulta de
            // consentimiento: con un permiso o un modo no válidos, un
            // entorno nulo no se nota.
            let needs_env = nonce_valid
                && matches!(
                    mode,
                    service::MODE_BLOCK
                        | service::MODE_TOR
                        | service::MODE_VPN
                        | service::MODE_LOCAL
                );
            if needs_env && target.is_null() {
                return Err(null_argument(env));
            }
            let mut je = JavaModeEnv {
                env,
                target: &target,
            };
            service::mode_change(nonce_valid, mode, &mut je)
        })
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_neomambi_unbound_tunnel_core_NativeCore_svcImportResult<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    error: jint,
) -> jint {
    env.with_env(|_env| guarded(|| Ok(service::import_result(error))))
        .resolve::<ThrowRuntimeExAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_neomambi_unbound_tunnel_core_NativeCore_svcConfiguredModes<
    'local,
>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    vpn_configured: jboolean,
) -> jint {
    env.with_env(|_env| guarded(|| Ok(service::configured_modes(vpn_configured))))
        .resolve::<ThrowRuntimeExAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_neomambi_unbound_tunnel_core_NativeCore_svcStoppedCause<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    has_consent: jboolean,
) -> JString<'local> {
    env.with_env(|env| -> Result<JString<'local>> {
        let cause = guarded(|| Ok(utf16(service::stopped_cause(has_consent))))?;
        new_string(env, &cause)
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_neomambi_unbound_tunnel_core_NativeCore_svcRestartDelay<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    recent: JLongArray<'local>,
    now: jlong,
) -> JLongArray<'local> {
    env.with_env(|env| -> Result<JLongArray<'local>> {
        if recent.is_null() {
            return Err(null_argument(env));
        }
        let mut buf = vec![0i64; recent.len(env)?];
        recent.get_region(env, 0, &mut buf)?;
        let mut q: VecDeque<i64> = buf.into();
        let delay = guarded(|| Ok(service::restart_delay(&mut q, now)))?;
        let mut out = Vec::with_capacity(q.len() + 1);
        out.push(delay);
        out.extend(q);
        let arr = JLongArray::new(env, out.len())?;
        arr.set_region(env, 0, &out)?;
        Ok(arr)
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_neomambi_unbound_tunnel_core_NativeCore_svcTunAddresses<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    seed: JByteArray<'local>,
) -> JObjectArray<'local, JString<'local>> {
    env.with_env(|env| -> Result<JObjectArray<'local, JString<'local>>> {
        if seed.is_null() {
            return Ok(JObjectArray::<JString>::null());
        }
        let seed = env.convert_byte_array(&seed)?;
        match guarded(|| Ok(service::tun_addresses(&seed)))? {
            Some(a) => {
                let items: Vec<Option<JavaString>> = [&a.ipv4, &a.ipv6, &a.dns_v4, &a.dns_v6]
                    .into_iter()
                    .map(|s| Some(utf16(s)))
                    .collect();
                new_string_array(env, &items)
            }
            // Java: IllegalArgumentException (la lanza NativeServiceRules).
            None => Ok(JObjectArray::<JString>::null()),
        }
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_neomambi_unbound_tunnel_core_NativeCore_svcOwnerRestrictions<
    'local,
>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    sdk: jint,
) -> JObjectArray<'local, JString<'local>> {
    env.with_env(|env| -> Result<JObjectArray<'local, JString<'local>>> {
        let items: Vec<Option<JavaString>> = guarded(|| {
            Ok(service::owner_restrictions(sdk)
                .into_iter()
                .map(|s| Some(utf16(s)))
                .collect())
        })?;
        new_string_array(env, &items)
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_neomambi_unbound_tunnel_core_NativeCore_svcLowMemory<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    profile: JString<'local>,
    has_activity_manager: jboolean,
    low_ram_device: jboolean,
    total_mem: jlong,
) -> jboolean {
    env.with_env(|env| -> Result<jboolean> {
        let profile = read_string(env, &profile)?;
        guarded(|| {
            Ok(service::low_memory(
                profile.as_deref(),
                has_activity_manager,
                low_ram_device,
                total_mem,
            ))
        })
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_neomambi_unbound_tunnel_core_NativeCore_svcIsSystemBoot<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    action: JString<'local>,
) -> jboolean {
    env.with_env(|env| -> Result<jboolean> {
        let action = read_string(env, &action)?;
        guarded(|| Ok(service::is_system_boot(action.as_deref())))
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_neomambi_unbound_tunnel_core_NativeCore_svcPrivateDnsWanted<
    'local,
>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    sdk: jint,
    current: JString<'local>,
) -> JString<'local> {
    env.with_env(|env| -> Result<JString<'local>> {
        let current = read_string(env, &current)?;
        match guarded(|| Ok(service::private_dns_wanted(sdk, current.as_deref())))? {
            Some(v) => new_string(env, &utf16(v)),
            None => Ok(JString::null()),
        }
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_neomambi_unbound_tunnel_core_NativeCore_svcUseLabKey<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    debug_build: jboolean,
    has_lab_key: jboolean,
) -> jboolean {
    env.with_env(|_env| guarded(|| Ok(service::use_lab_key(debug_build, has_lab_key))))
        .resolve::<ThrowRuntimeExAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_neomambi_unbound_tunnel_core_NativeCore_svcParseBridges<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    text: JString<'local>,
    error: JIntArray<'local>,
) -> JObjectArray<'local, JString<'local>> {
    env.with_env(|env| -> Result<JObjectArray<'local, JString<'local>>> {
        let Some(text) = read_string(env, &text)? else {
            return Err(null_argument(env));
        };
        match guarded(|| Ok(bridges::parse(&text)))? {
            Ok(lines) => {
                let items: Vec<Option<JavaString>> = lines.iter().map(|l| Some(utf16(l))).collect();
                new_string_array(env, &items)
            }
            Err(r) => {
                error.set_region(env, 0, &[r.reason, r.line])?;
                Ok(JObjectArray::<JString>::null())
            }
        }
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_neomambi_unbound_tunnel_core_NativeCore_svcBridgePlan<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    readable: jboolean,
    remembered: jint,
    own: jboolean,
    bundle: jint,
) -> JIntArray<'local> {
    env.with_env(|env| -> Result<JIntArray<'local>> {
        let (plan, remember) = guarded(|| Ok(bridges::plan(readable, remembered, own, bundle)))?;
        let arr = JIntArray::new(env, 2)?;
        arr.set_region(env, 0, &[plan, remember])?;
        Ok(arr)
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_neomambi_unbound_tunnel_core_NativeCore_svcBridgePlanCause<
    'local,
>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    plan: jint,
) -> JString<'local> {
    env.with_env(|env| -> Result<JString<'local>> {
        match guarded(|| Ok(bridges::plan_cause(plan)))? {
            Some(c) => new_string(env, &utf16(c)),
            None => Ok(JString::null()),
        }
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}
