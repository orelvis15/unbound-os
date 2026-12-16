//! Frontera JNI: `com.neomambi.unbound.tunnel.engine.NativeEngine`.
//!
//! Reglas:
//! - Ningún pánico cruza la frontera: `EnvUnowned::with_env` ya lo atrapa y
//!   además cada función envuelve su lógica en `catch_unwind`. Ante error se
//!   devuelve el valor neutro (0, `ROUTE_BLOCK`, `null` o `"{}"`).
//! - No se registra nada con destinos o nombres; solo contadores.
//! - El descriptor TUN no se cierra nunca (ver [`crate::io::TunFd`]).

use std::collections::BTreeMap;
use std::net::{IpAddr, SocketAddr};
use std::os::fd::RawFd;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use jni::errors::LogErrorAndDefault;
use jni::objects::{JClass, JObject, JString, JValue};
use jni::refs::Global;
use jni::sys::{jboolean, jint, jlong};
use jni::{jni_sig, jni_str, EnvUnowned, JavaVM};
use unbound_policy::State;

use crate::callbacks::Callbacks;
use crate::engine::{self, EngineHandle, StartOptions};
use crate::io::TunFd;

/// Códigos de error de `start` (≤ 0).
pub mod start_error {
    /// Pánico interno.
    pub const PANIC: i64 = 0;
    /// Descriptor inválido.
    pub const BAD_FD: i64 = -1;
    /// Argumentos nulos o ilegibles.
    pub const BAD_ARGS: i64 = -2;
    /// No se pudo crear el runtime o los hilos.
    pub const RUNTIME: i64 = -3;
}

/// Hueco de un motor: `None` cuando ya se detuvo.
type Slot = Arc<Mutex<Option<EngineHandle>>>;
/// Motores vivos por identificador.
type Registry = Mutex<BTreeMap<i64, Slot>>;

fn engines() -> &'static Registry {
    static ENGINES: OnceLock<Registry> = OnceLock::new();
    ENGINES.get_or_init(|| Mutex::new(BTreeMap::new()))
}

static NEXT_HANDLE: AtomicI64 = AtomicI64::new(1);

fn lookup(handle: i64) -> Option<Slot> {
    let map = engines().lock().unwrap_or_else(|e| e.into_inner());
    map.get(&handle).cloned()
}

/// Llamadas hacia `EngineCallbacks` desde hilos nativos.
struct JniCallbacks {
    vm: JavaVM,
    obj: Global<JObject<'static>>,
}

impl Callbacks for JniCallbacks {
    fn protect(&self, fd: RawFd) -> bool {
        let r = catch_unwind(AssertUnwindSafe(|| {
            self.vm
                .attach_current_thread(|env| -> jni::errors::Result<bool> {
                    env.call_method(
                        self.obj.as_obj(),
                        jni_str!("protect"),
                        jni_sig!("(I)Z"),
                        &[JValue::Int(fd)],
                    )?
                    .z()
                })
        }));
        matches!(r, Ok(Ok(true)))
    }

    fn resolve(&self, host: &str) -> Vec<IpAddr> {
        let r = catch_unwind(AssertUnwindSafe(|| {
            self.vm
                .attach_current_thread(|env| -> jni::errors::Result<String> {
                    let h = env.new_string(host)?;
                    let out = env
                        .call_method(
                            self.obj.as_obj(),
                            jni_str!("resolve"),
                            jni_sig!("(Ljava/lang/String;)Ljava/lang/String;"),
                            &[JValue::Object(&h)],
                        )?
                        .l()?;
                    if out.is_null() {
                        return Ok(String::new());
                    }
                    env.cast_local::<JString>(out)?.try_to_string(env)
                })
        }));
        match r {
            Ok(Ok(text)) => text
                .split_whitespace()
                .filter_map(|a| a.parse().ok())
                .collect(),
            _ => Vec::new(),
        }
    }

    fn owner_uid(&self, ip_protocol: u8, src: SocketAddr, dst: SocketAddr) -> i32 {
        let r = catch_unwind(AssertUnwindSafe(|| {
            self.vm
                .attach_current_thread(|env| -> jni::errors::Result<i32> {
                    let s = env.new_string(src.ip().to_string())?;
                    let d = env.new_string(dst.ip().to_string())?;
                    env.call_method(
                        self.obj.as_obj(),
                        jni_str!("ownerUid"),
                        jni_sig!("(ILjava/lang/String;ILjava/lang/String;I)I"),
                        &[
                            JValue::Int(i32::from(ip_protocol)),
                            JValue::Object(&s),
                            JValue::Int(i32::from(src.port())),
                            JValue::Object(&d),
                            JValue::Int(i32::from(dst.port())),
                        ],
                    )?
                    .i()
                })
        }));
        match r {
            Ok(Ok(uid)) => uid,
            _ => -1,
        }
    }

    fn egress_dial(&self, target: SocketAddr) -> Option<RawFd> {
        let r = catch_unwind(AssertUnwindSafe(|| {
            self.vm
                .attach_current_thread(|env| -> jni::errors::Result<i32> {
                    let ip = env.new_string(target.ip().to_string())?;
                    env.call_method(
                        self.obj.as_obj(),
                        jni_str!("egressDial"),
                        jni_sig!("(Ljava/lang/String;I)I"),
                        &[JValue::Object(&ip), JValue::Int(i32::from(target.port()))],
                    )?
                    .i()
                })
        }));
        match r {
            Ok(Ok(fd)) if fd >= 0 => Some(fd),
            _ => None,
        }
    }

    fn on_state(&self, generation: u64, state: State, cause: &str) {
        let _ = catch_unwind(AssertUnwindSafe(|| {
            self.vm
                .attach_current_thread(|env| -> jni::errors::Result<()> {
                    let c = env.new_string(cause)?;
                    env.call_method(
                        self.obj.as_obj(),
                        jni_str!("onState"),
                        jni_sig!("(JILjava/lang/String;)V"),
                        &[
                            JValue::Long(generation as i64),
                            JValue::Int(state.code()),
                            JValue::Object(&c),
                        ],
                    )?;
                    Ok(())
                })
        }));
    }
}

// ---------------------------------------------------------------------------
// Lógica independiente de JNI (también usada por las pruebas).

/// `version()`.
pub fn version_json() -> String {
    serde_json::json!({
        "engine": env!("CARGO_PKG_VERSION"),
        "policy": "unbound-policy",
        "wireguard": "gotatun 0.11 (ring)",
        "tor": "arti-client 0.49 (rustls/ring, sin pt-client)",
        "tls": "rustls 0.23 + ring",
        "tcpip": "ipstack 1.1",
    })
    .to_string()
}

fn register(h: EngineHandle) -> i64 {
    let id = NEXT_HANDLE.fetch_add(1, Ordering::SeqCst);
    let mut map = engines().lock().unwrap_or_else(|e| e.into_inner());
    map.insert(id, Arc::new(Mutex::new(Some(h))));
    id
}

/// `stop(handle)`: tolera identificadores desconocidos o ya parados.
pub fn stop_handle(handle: i64) {
    let entry = {
        let mut map = engines().lock().unwrap_or_else(|e| e.into_inner());
        map.remove(&handle)
    };
    if let Some(entry) = entry {
        let h = entry.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(h) = h {
            h.stop();
        }
    }
}

/// `stats(handle)`: `"{}"` si el identificador no existe.
pub fn stats_handle(handle: i64) -> String {
    match lookup(handle) {
        Some(e) => match e.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            Some(h) => h.stats_json(),
            None => "{}".to_string(),
        },
        None => "{}".to_string(),
    }
}

/// `networkChanged(handle)`: no hace nada si no existe.
pub fn network_changed_handle(handle: i64) {
    if let Some(e) = lookup(handle) {
        if let Some(h) = e.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            h.network_changed();
        }
    }
}

/// `relayEgress(handle, fd, ip, port)`: el descriptor pasa a ser del motor
/// en todos los casos. Bloquea hasta saber si conectó con el relé
/// (códigos de [`crate::tor::egress::code`]).
pub fn relay_egress_handle(handle: i64, fd: std::os::fd::OwnedFd, target: SocketAddr) -> u8 {
    // El hueco no se retiene mientras se conecta: stop y stats no esperan.
    let ctx = lookup(handle).and_then(|e| {
        e.lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .and_then(|h| h.relay_context())
    });
    match ctx {
        Some(ctx) => ctx.relay(fd, target),
        None => crate::tor::egress::code::NO_TOR,
    }
}

// ---------------------------------------------------------------------------
// Exportaciones JNI.

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_neomambi_unbound_tunnel_engine_NativeEngine_version<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
) -> JString<'local> {
    env.with_env(|env| -> jni::errors::Result<JString<'local>> {
        let s = catch_unwind(version_json).unwrap_or_else(|_| "{}".to_string());
        JString::from_str(env, s)
    })
    .resolve::<LogErrorAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_neomambi_unbound_tunnel_engine_NativeEngine_start<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    tun_fd: jint,
    config_json: JString<'local>,
    callbacks: JObject<'local>,
) -> jlong {
    env.with_env(|env| -> jni::errors::Result<jlong> {
        if tun_fd < 0 {
            return Ok(start_error::BAD_FD);
        }
        if config_json.is_null() || callbacks.is_null() {
            return Ok(start_error::BAD_ARGS);
        }
        let Ok(json) = config_json.try_to_string(env) else {
            return Ok(start_error::BAD_ARGS);
        };
        let vm = env.get_java_vm()?;
        let obj = env.new_global_ref(&callbacks)?;
        if obj.is_null() {
            return Ok(start_error::BAD_ARGS);
        }
        let cb: Arc<dyn Callbacks> = Arc::new(JniCallbacks { vm, obj });
        let r = catch_unwind(AssertUnwindSafe(move || -> i64 {
            let io = match TunFd::new(tun_fd) {
                Ok(io) => io,
                Err(_) => return start_error::BAD_FD,
            };
            match engine::start(io, &json, cb, StartOptions::default()) {
                Ok(h) => register(h),
                Err(_) => start_error::RUNTIME,
            }
        }));
        Ok(r.unwrap_or(start_error::PANIC))
    })
    .resolve::<LogErrorAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_neomambi_unbound_tunnel_engine_NativeEngine_stop<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    handle: jlong,
) {
    env.with_env(|_env| -> jni::errors::Result<()> {
        let _ = catch_unwind(|| stop_handle(handle));
        Ok(())
    })
    .resolve::<LogErrorAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_neomambi_unbound_tunnel_engine_NativeEngine_stats<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    handle: jlong,
) -> JString<'local> {
    env.with_env(|env| -> jni::errors::Result<JString<'local>> {
        let s = catch_unwind(|| stats_handle(handle)).unwrap_or_else(|_| "{}".to_string());
        JString::from_str(env, s)
    })
    .resolve::<LogErrorAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_neomambi_unbound_tunnel_engine_NativeEngine_networkChanged<
    'local,
>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    handle: jlong,
) {
    env.with_env(|_env| -> jni::errors::Result<()> {
        let _ = catch_unwind(|| network_changed_handle(handle));
        Ok(())
    })
    .resolve::<LogErrorAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_neomambi_unbound_tunnel_engine_NativeEngine_relayEgress<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    handle: jlong,
    fd: jint,
    ip: JString<'local>,
    port: jint,
) -> jint {
    env.with_env(|env| -> jni::errors::Result<jint> {
        if fd < 0 {
            return Ok(jint::from(crate::tor::egress::code::UNREACHABLE));
        }
        // SAFETY: Java entrega el descriptor (ParcelFileDescriptor.detachFd).
        #[allow(unsafe_code)]
        let owned = unsafe { <std::os::fd::OwnedFd as std::os::fd::FromRawFd>::from_raw_fd(fd) };
        let target = if ip.is_null() {
            None
        } else {
            ip.try_to_string(env)
                .ok()
                .and_then(|s| s.parse::<IpAddr>().ok())
                .zip(u16::try_from(port).ok().filter(|p| *p != 0))
                .map(|(ip, port)| SocketAddr::new(ip, port))
        };
        let Some(target) = target else {
            return Ok(jint::from(crate::tor::egress::code::NOT_RELAY));
        };
        let r = catch_unwind(AssertUnwindSafe(|| {
            relay_egress_handle(handle, owned, target)
        }));
        Ok(jint::from(r.unwrap_or(crate::tor::egress::code::NO_TOR)))
    })
    .resolve::<LogErrorAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_neomambi_unbound_tunnel_engine_NativeEngine_route<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    requested_mode: jint,
    active_mode: jint,
    verified: jboolean,
    proto: jint,
) -> jint {
    env.with_env(|_env| -> jni::errors::Result<jint> {
        let r = catch_unwind(|| {
            unbound_policy::route_codes(requested_mode, active_mode, verified, proto)
        });
        Ok(r.unwrap_or(unbound_policy::Route::Block.code()))
    })
    .resolve::<LogErrorAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_neomambi_unbound_tunnel_engine_NativeEngine_wgKeypair<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
) -> JString<'local> {
    env.with_env(|env| -> jni::errors::Result<JString<'local>> {
        match catch_unwind(crate::keys::keypair_json) {
            Ok(Some(s)) => {
                let s = zeroize::Zeroizing::new(s);
                JString::from_str(env, s.as_str())
            }
            _ => Ok(JString::null()),
        }
    })
    .resolve::<LogErrorAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_neomambi_unbound_tunnel_engine_NativeEngine_wgPublicKey<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    private_key_b64: JString<'local>,
) -> JString<'local> {
    env.with_env(|env| -> jni::errors::Result<JString<'local>> {
        if private_key_b64.is_null() {
            return Ok(JString::null());
        }
        let Ok(input) = private_key_b64.try_to_string(env) else {
            return Ok(JString::null());
        };
        let input = zeroize::Zeroizing::new(input);
        match catch_unwind(|| crate::keys::public_key_of(&input)) {
            Ok(Some(public)) => JString::from_str(env, public),
            _ => Ok(JString::null()),
        }
    })
    .resolve::<LogErrorAndDefault>()
}
