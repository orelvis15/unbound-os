//! Diagnóstico para las pruebas de paridad en la JVM:
//! `com.neomambi.unbound.tunnel.core.NativeDiagnostics` (solo en `src/test`).
//!
//! Expone las primitivas de Java portadas a Rust (números y JSON de
//! org.json, Base64, UTF-8, `Character.digit`, `HashMap`...) para compararlas
//! una a una con las originales. Solo se compila con la característica
//! `diagnostics`, que no se usa para el APK.

use jni::errors::{Result, ThrowRuntimeExAndDefault};
use jni::objects::{JByteArray, JClass, JIntArray, JObjectArray, JString};
use jni::sys::{jboolean, jdouble, jint, jlong};
use jni::{Env, EnvUnowned};
use unbound_config::json::{java_hashmap_order, string_to_value, JsonObject, Value};
use unbound_config::{base64, jnum};
use unbound_policy::jlang::{
    decode_utf8, digit, equals_ignore_case, hash_code, math_round, parse_int, parse_long,
    split_whitespace_regex, trim, utf16, JavaString,
};

use crate::jni_core::{new_string, read_string, read_string_array};

fn opt_string<'local>(env: &mut Env<'local>, s: Option<&[u16]>) -> Result<JString<'local>> {
    match s {
        Some(s) => new_string(env, s),
        None => Ok(JString::null()),
    }
}

fn int_array<'local>(env: &mut Env<'local>, v: &[i32]) -> Result<JIntArray<'local>> {
    let arr = env.new_int_array(v.len())?;
    arr.set_region(env, 0, v)?;
    Ok(arr)
}

macro_rules! diag_string_fn {
    ($name:ident, |$env:ident, $s:ident| $body:expr) => {
        #[unsafe(no_mangle)]
        pub extern "system" fn $name<'local>(
            mut env: EnvUnowned<'local>,
            _class: JClass<'local>,
            arg: JString<'local>,
        ) -> JString<'local> {
            env.with_env(|$env| -> Result<JString<'local>> {
                let $s: JavaString = read_string($env, &arg)?.unwrap_or_default();
                let out: Option<JavaString> = $body;
                opt_string($env, out.as_deref())
            })
            .resolve::<ThrowRuntimeExAndDefault>()
        }
    };
}

// `new JSONObject(text).toString()`; `null` si Java lanzaría JSONException.
diag_string_fn!(
    Java_com_neomambi_unbound_tunnel_core_NativeDiagnostics_jsonToString,
    |env, s| JsonObject::parse(&s).and_then(|o| o.to_java_string()).ok()
);

// `JSONObject.stringToValue(s)` descrito como
// `Clase|toString|longValue|intValue|numberToString` (los dos últimos
// campos, solo para números).
diag_string_fn!(
    Java_com_neomambi_unbound_tunnel_core_NativeDiagnostics_stringToValue,
    |env, s| {
        let mut out = Vec::new();
        match string_to_value(&s) {
            Value::Null => out.extend(utf16("Null|null")),
            Value::Bool(b) => out.extend(utf16(&format!("Boolean|{b}"))),
            Value::Str(v) => {
                out.extend(utf16("String|"));
                out.extend(v);
            }
            Value::Num(n) => {
                out.extend(utf16(&format!("{}|", n.java_class())));
                out.extend(n.to_java_string());
                out.extend(utf16(&format!("|{}|{}|", n.long_value(), n.int_value())));
                out.extend(n.number_to_string());
            }
            Value::Object(_) | Value::Array(_) => return Ok(JString::null()),
        }
        Some(out)
    }
);

// `Double.toString(Double.valueOf(s))`, o `null` si NumberFormatException.
diag_string_fn!(
    Java_com_neomambi_unbound_tunnel_core_NativeDiagnostics_parseDouble,
    |env, s| jnum::parse_java_double(&s).map(|d| utf16(&format!("{}", d.to_bits() as i64)))
);

// `line.trim().split("\\s+")` unido con '\u0001'.
diag_string_fn!(
    Java_com_neomambi_unbound_tunnel_core_NativeDiagnostics_trimSplit,
    |env, s| {
        let parts = split_whitespace_regex(trim(&s));
        Some(parts.join(&1u16))
    }
);

// Ida y vuelta por UTF-8 modificado.
diag_string_fn!(
    Java_com_neomambi_unbound_tunnel_core_NativeDiagnostics_echo,
    |env, s| Some(s)
);

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_neomambi_unbound_tunnel_core_NativeDiagnostics_doubleToString<
    'local,
>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    d: jdouble,
) -> JString<'local> {
    env.with_env(|env| -> Result<JString<'local>> {
        new_string(env, &utf16(&jnum::java_double_to_string(d)))
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_neomambi_unbound_tunnel_core_NativeDiagnostics_parseInteger<
    'local,
>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    s: JString<'local>,
    radix: jint,
    long: jboolean,
) -> JString<'local> {
    env.with_env(|env| -> Result<JString<'local>> {
        let s = read_string(env, &s)?.unwrap_or_default();
        let out = if long {
            parse_long(&s, radix as u32).map(|v| v.to_string())
        } else {
            parse_int(&s, radix as u32).map(|v| v.to_string())
        };
        opt_string(env, out.map(|v| utf16(&v)).as_deref())
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_neomambi_unbound_tunnel_core_NativeDiagnostics_base64Decode<
    'local,
>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    s: JString<'local>,
) -> JByteArray<'local> {
    env.with_env(|env| -> Result<JByteArray<'local>> {
        let s = read_string(env, &s)?.unwrap_or_default();
        match base64::decode(&s) {
            Some(b) => env.byte_array_from_slice(&b),
            None => Ok(JByteArray::null()),
        }
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_neomambi_unbound_tunnel_core_NativeDiagnostics_utf8Decode<
    'local,
>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    b: JByteArray<'local>,
) -> JString<'local> {
    env.with_env(|env| -> Result<JString<'local>> {
        let b = env.convert_byte_array(&b)?;
        new_string(env, &decode_utf8(&b))
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_neomambi_unbound_tunnel_core_NativeDiagnostics_digits<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    radix: jint,
) -> JIntArray<'local> {
    env.with_env(|env| -> Result<JIntArray<'local>> {
        let table: Vec<i32> = (0..=u16::MAX).map(|c| digit(c, radix as u32)).collect();
        int_array(env, &table)
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_neomambi_unbound_tunnel_core_NativeDiagnostics_hashMapOrder<
    'local,
>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    keys: JObjectArray<'local, JString<'local>>,
) -> JIntArray<'local> {
    env.with_env(|env| -> Result<JIntArray<'local>> {
        let keys: Vec<JavaString> = read_string_array(env, &keys)?
            .unwrap_or_default()
            .into_iter()
            .map(Option::unwrap_or_default)
            .collect();
        let slices: Vec<&[u16]> = keys.iter().map(Vec::as_slice).collect();
        match java_hashmap_order(&slices) {
            Some(order) => {
                let order: Vec<i32> = order.into_iter().map(|i| i as i32).collect();
                int_array(env, &order)
            }
            None => Ok(JIntArray::null()),
        }
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_neomambi_unbound_tunnel_core_NativeDiagnostics_hashCode<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    s: JString<'local>,
) -> jint {
    env.with_env(|env| -> Result<jint> {
        Ok(hash_code(&read_string(env, &s)?.unwrap_or_default()))
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_neomambi_unbound_tunnel_core_NativeDiagnostics_mathRound<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    d: jdouble,
) -> jlong {
    env.with_env(|_env| -> Result<jlong> { Ok(math_round(d)) })
        .resolve::<ThrowRuntimeExAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_neomambi_unbound_tunnel_core_NativeDiagnostics_equalsIgnoreCase<
    'local,
>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    s: JString<'local>,
    word: JString<'local>,
) -> jboolean {
    env.with_env(|env| -> Result<jboolean> {
        let s = read_string(env, &s)?.unwrap_or_default();
        let word = read_string(env, &word)?.unwrap_or_default();
        Ok(equals_ignore_case(&s, &String::from_utf16_lossy(&word)))
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}
