//! Frontera JNI del control del túnel: `com.neomambi.unbound.tunnel.core.NativeCore`.
//!
//! Expone a Java las piezas puras portadas desde `apps/tunnel/.../core`:
//! la máquina de estados ([`unbound_policy::tunnel`]), la espera exponencial,
//! la atribución de UID por `/proc/net`, el texto de las causas, el JSON del
//! motor y la verificación de paquetes firmados ([`unbound_config`]).
//!
//! Reglas (las mismas que [`crate::jni_api`]):
//! - Ningún pánico cruza la frontera: cada función envuelve su lógica en
//!   `catch_unwind` y `EnvUnowned::with_env` atrapa lo que quede. Un error
//!   de JNI o un pánico se convierte en una `RuntimeException` de Java.
//! - Una excepción lanzada por el `Env` de Java detiene la operación en el
//!   mismo punto que en Java y sale tal cual de la llamada nativa.
//! - No se guarda ningún `JNIEnv` ni referencia de Java entre llamadas: el
//!   `Env` y el `DoubleSupplier` llegan en cada evento, igual que la
//!   instancia de Java los tendría en sus campos. El controlador vive en un
//!   registro por identificador; un identificador desconocido no hace nada.
//! - Las cadenas cruzan en UTF-16 exacto (vía UTF-8 modificado), sustitutos
//!   sueltos incluidos.
//! - Este módulo no contiene `unsafe`.

use std::collections::BTreeMap;
use std::ffi::CString;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use jni::errors::{Error, Result, ThrowRuntimeExAndDefault};
use jni::objects::{JByteArray, JClass, JObject, JObjectArray, JString, JValue};
use jni::strings::JNIStr;
use jni::sys::{jboolean, jdouble, jint, jlong};
use jni::{jni_sig, jni_str, Env, EnvUnowned};
use parking_lot::ReentrantMutex;
use unbound_config::bundle::{self, Bundle, TrustedKey, VerifyError};
use unbound_config::engine_config::{self, TunAddrs, VpnPeer};
use unbound_policy::jlang::{from_modified_utf8, to_modified_utf8, utf16, JavaString};
use unbound_policy::tunnel::{self, TunnelController};
use unbound_policy::{cause, procnet, Backoff};

// ---------------------------------------------------------------------------
// Conversión de cadenas y arrays.

/// Error de conversión propio (nunca debería ocurrir con datos de la JVM).
fn conversion(what: &str) -> Error {
    Error::ParseFailed(format!("conversión JNI: {what}"))
}

/// Ejecuta `f` y convierte un pánico en error (que Java recibe como
/// `RuntimeException`).
pub(crate) fn guarded<T>(f: impl FnOnce() -> Result<T>) -> Result<T> {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|_| Err(conversion("pánico en Rust")))
}

/// `String` de Java → UTF-16 exacto; `None` si es `null`.
pub(crate) fn read_string(env: &Env<'_>, s: &JString<'_>) -> Result<Option<JavaString>> {
    if s.is_null() {
        return Ok(None);
    }
    let chars = s.mutf8_chars(env)?;
    from_modified_utf8(chars.to_bytes())
        .map(Some)
        .ok_or_else(|| conversion("UTF-8 modificado"))
}

/// UTF-16 exacto → `String` de Java.
pub(crate) fn new_string<'local>(env: &mut Env<'local>, s: &[u16]) -> Result<JString<'local>> {
    let c = CString::new(to_modified_utf8(s)).map_err(|_| conversion("NUL interno"))?;
    let j = JNIStr::from_cstr(&c).ok_or_else(|| conversion("UTF-8 modificado"))?;
    JString::from_jni_str(env, j)
}

fn new_opt_string<'local>(env: &mut Env<'local>, s: Option<&[u16]>) -> Result<JString<'local>> {
    match s {
        Some(s) => new_string(env, s),
        None => Ok(JString::null()),
    }
}

/// `String[]` de Java; `None` si el array es `null`.
pub(crate) fn read_string_array(
    env: &mut Env<'_>,
    arr: &JObjectArray<'_, JString<'_>>,
) -> Result<Option<Vec<Option<JavaString>>>> {
    if arr.is_null() {
        return Ok(None);
    }
    let n = arr.len(env)?;
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let e = arr.get_element(env, i)?;
        out.push(read_string(env, &e)?);
        env.delete_local_ref(e);
    }
    Ok(Some(out))
}

/// `byte[]` de Java; `None` si es `null`.
fn read_bytes(env: &Env<'_>, b: &JByteArray<'_>) -> Result<Option<Vec<u8>>> {
    if b.is_null() {
        return Ok(None);
    }
    env.convert_byte_array(b).map(Some)
}

/// Deja pendiente una `NullPointerException`, como la daría el código Java
/// con ese argumento nulo, y devuelve el error que la conserva tal cual.
pub(crate) fn null_argument(env: &mut Env<'_>) -> Error {
    match env.throw_new_void(jni_str!("java/lang/NullPointerException")) {
        Ok(()) => Error::JavaException,
        Err(e) => e,
    }
}

/// `String[]` nuevo (los `None` quedan `null`).
pub(crate) fn new_string_array<'local>(
    env: &mut Env<'local>,
    items: &[Option<JavaString>],
) -> Result<JObjectArray<'local, JString<'local>>> {
    let arr = JObjectArray::<JString>::new(env, items.len(), JString::null())?;
    for (i, item) in items.iter().enumerate() {
        if let Some(s) = item {
            let js = new_string(env, s)?;
            arr.set_element(env, i, &js)?;
            env.delete_local_ref(js);
        }
    }
    Ok(arr)
}

// ---------------------------------------------------------------------------
// Controlador.

type Shared = Arc<ReentrantMutex<TunnelController>>;
type Registry = Mutex<BTreeMap<i64, Shared>>;

fn controllers() -> &'static Registry {
    static CONTROLLERS: OnceLock<Registry> = OnceLock::new();
    CONTROLLERS.get_or_init(|| Mutex::new(BTreeMap::new()))
}

static NEXT_CONTROLLER: AtomicI64 = AtomicI64::new(1);

fn controller(handle: i64) -> Option<Shared> {
    let map = controllers().lock().unwrap_or_else(|e| e.into_inner());
    map.get(&handle).cloned()
}

/// Crea un controlador y devuelve su identificador (> 0).
pub fn controller_new() -> i64 {
    let id = NEXT_CONTROLLER.fetch_add(1, Ordering::SeqCst);
    let mut map = controllers().lock().unwrap_or_else(|e| e.into_inner());
    map.insert(id, Arc::new(ReentrantMutex::new(TunnelController::new())));
    id
}

/// Libera un controlador; tolera identificadores desconocidos.
pub fn controller_free(handle: i64) {
    let mut map = controllers().lock().unwrap_or_else(|e| e.into_inner());
    map.remove(&handle);
}

/// Número de controladores vivos (pruebas de liberación).
pub fn controllers_alive() -> usize {
    controllers()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .len()
}

/// `TunnelController.Env` y `DoubleSupplier` de Java durante una llamada.
struct JavaEnv<'a, 'local> {
    env: &'a mut Env<'local>,
    target: &'a JObject<'local>,
    random: &'a JObject<'local>,
}

impl<'local> tunnel::Env for JavaEnv<'_, 'local> {
    type Config = JObject<'local>;
    type Error = Error;

    fn establish_tun(&mut self, mode: i32) -> Result<bool> {
        self.env
            .call_method(
                self.target,
                jni_str!("establishTun"),
                jni_sig!("(I)Z"),
                &[JValue::Int(mode)],
            )?
            .z()
    }

    fn engine_config(&mut self, mode: i32, generation: i64) -> Result<Option<JObject<'local>>> {
        let v = self
            .env
            .call_method(
                self.target,
                jni_str!("engineConfig"),
                jni_sig!("(IJ)Ljava/lang/String;"),
                &[JValue::Int(mode), JValue::Long(generation)],
            )?
            .l()?;
        Ok(if v.is_null() { None } else { Some(v) })
    }

    fn no_config_cause(&mut self) -> Result<JavaString> {
        let v = self
            .env
            .call_method(
                self.target,
                jni_str!("noConfigCause"),
                jni_sig!("()Ljava/lang/String;"),
                &[],
            )?
            .l()?;
        let s = self.env.cast_local::<JString>(v)?;
        Ok(read_string(self.env, &s)?.unwrap_or_else(|| utf16(tunnel::NO_CONFIG)))
    }

    fn start_engine(&mut self, config: &JObject<'local>, generation: i64) -> Result<i64> {
        self.env
            .call_method(
                self.target,
                jni_str!("startEngine"),
                jni_sig!("(Ljava/lang/String;J)J"),
                &[JValue::Object(config), JValue::Long(generation)],
            )?
            .j()
    }

    fn stop_engine(&mut self, handle: i64) -> Result<()> {
        self.env.call_method(
            self.target,
            jni_str!("stopEngine"),
            jni_sig!("(J)V"),
            &[JValue::Long(handle)],
        )?;
        Ok(())
    }

    fn schedule_retry(&mut self, delay_millis: i64) -> Result<()> {
        self.env.call_method(
            self.target,
            jni_str!("scheduleRetry"),
            jni_sig!("(J)V"),
            &[JValue::Long(delay_millis)],
        )?;
        Ok(())
    }

    fn cancel_retry(&mut self) -> Result<()> {
        self.env
            .call_method(self.target, jni_str!("cancelRetry"), jni_sig!("()V"), &[])?;
        Ok(())
    }

    fn on_state_changed(&mut self, state: i32, cause: &[u16], generation: i64) -> Result<()> {
        let c = new_string(self.env, cause)?;
        let r = self.env.call_method(
            self.target,
            jni_str!("onStateChanged"),
            jni_sig!("(ILjava/lang/String;J)V"),
            &[
                JValue::Int(state),
                JValue::Object(&c),
                JValue::Long(generation),
            ],
        );
        self.env.delete_local_ref(c);
        r.map(|_| ())
    }

    fn random(&mut self) -> Result<f64> {
        self.env
            .call_method(self.random, jni_str!("getAsDouble"), jni_sig!("()D"), &[])?
            .d()
    }
}

/// Eventos sin argumentos de `ctlEvent` (mismo orden que `NativeCore.EV_*`).
pub mod event {
    /// `onNetworkAvailable()`.
    pub const NETWORK_AVAILABLE: i32 = 0;
    /// `onNetworkLost()`.
    pub const NETWORK_LOST: i32 = 1;
    /// `onNetworkChanged()`.
    pub const NETWORK_CHANGED: i32 = 2;
    /// `onRevoked()`.
    pub const REVOKED: i32 = 3;
    /// `onRetry()`.
    pub const RETRY: i32 = 4;
    /// `onEngineDied()`.
    pub const ENGINE_DIED: i32 = 5;
}

/// Campos numéricos de `ctlLong` (mismo orden que `NativeCore.F_*`).
pub mod field {
    /// `requestedMode()`.
    pub const REQUESTED_MODE: i32 = 0;
    /// `state()`.
    pub const STATE: i32 = 1;
    /// `generation()`.
    pub const GENERATION: i32 = 2;
    /// `lateEvents()`.
    pub const LATE_EVENTS: i32 = 3;
    /// `engineHandle()`.
    pub const ENGINE_HANDLE: i32 = 4;
    /// Intentos contados por la espera exponencial.
    pub const BACKOFF_ATTEMPTS: i32 = 5;
    /// `cause()` (en `ctlText`).
    pub const CAUSE: i32 = 0;
    /// `lastFailure()` (en `ctlText`).
    pub const LAST_FAILURE: i32 = 1;
}

/// Ejecuta un evento sobre el controlador `handle` con el `Env` de Java.
fn with_controller<'local>(
    env: &mut Env<'local>,
    handle: i64,
    target: &JObject<'local>,
    random: &JObject<'local>,
    f: impl FnOnce(&TunnelController, &mut JavaEnv<'_, 'local>) -> Result<()>,
) -> Result<()> {
    let Some(shared) = controller(handle) else {
        return Ok(());
    };
    if target.is_null() || random.is_null() {
        return Err(null_argument(env));
    }
    // Reentrante: el Env puede leer el estado (o lanzar otro evento) desde
    // dentro de la llamada, en el mismo hilo, como con `synchronized`.
    let guard = shared.lock();
    let mut je = JavaEnv {
        env,
        target,
        random,
    };
    guarded(|| f(&guard, &mut je))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_neomambi_unbound_tunnel_core_NativeCore_ctlNew<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
) -> jlong {
    env.with_env(|_env| guarded(|| Ok(controller_new())))
        .resolve::<ThrowRuntimeExAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_neomambi_unbound_tunnel_core_NativeCore_ctlFree<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    handle: jlong,
) {
    env.with_env(|_env| {
        guarded(|| {
            controller_free(handle);
            Ok(())
        })
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_neomambi_unbound_tunnel_core_NativeCore_ctlStart<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    handle: jlong,
    target: JObject<'local>,
    random: JObject<'local>,
    saved_mode: jint,
    network_up: jboolean,
) {
    env.with_env(|env| {
        with_controller(env, handle, &target, &random, |c, je| {
            c.start(je, saved_mode, network_up)
        })
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_neomambi_unbound_tunnel_core_NativeCore_ctlSetMode<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    handle: jlong,
    target: JObject<'local>,
    random: JObject<'local>,
    mode: jint,
) {
    env.with_env(|env| with_controller(env, handle, &target, &random, |c, je| c.set_mode(je, mode)))
        .resolve::<ThrowRuntimeExAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_neomambi_unbound_tunnel_core_NativeCore_ctlEvent<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    handle: jlong,
    target: JObject<'local>,
    random: JObject<'local>,
    which: jint,
) {
    env.with_env(|env| {
        with_controller(env, handle, &target, &random, |c, je| match which {
            event::NETWORK_AVAILABLE => c.on_network_available(je),
            event::NETWORK_LOST => c.on_network_lost(je),
            event::NETWORK_CHANGED => c.on_network_changed(je),
            event::REVOKED => c.on_revoked(je),
            event::RETRY => c.on_retry(je),
            event::ENGINE_DIED => c.on_engine_died(je),
            _ => Err(conversion("evento desconocido")),
        })
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_neomambi_unbound_tunnel_core_NativeCore_ctlEngineState<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    handle: jlong,
    target: JObject<'local>,
    random: JObject<'local>,
    generation: jlong,
    state: jint,
    engine_cause: JString<'local>,
) {
    env.with_env(|env| {
        let c = read_string(env, &engine_cause)?;
        with_controller(env, handle, &target, &random, |ctl, je| {
            ctl.on_engine_state(je, generation, state, c.as_deref())
        })
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_neomambi_unbound_tunnel_core_NativeCore_ctlLong<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    handle: jlong,
    which: jint,
) -> jlong {
    env.with_env(|_env| {
        guarded(|| {
            let Some(shared) = controller(handle) else {
                return Ok(0);
            };
            let c = shared.lock();
            Ok(match which {
                field::REQUESTED_MODE => i64::from(c.requested_mode()),
                field::STATE => i64::from(c.state()),
                field::GENERATION => c.generation(),
                field::LATE_EVENTS => c.late_events(),
                field::ENGINE_HANDLE => c.engine_handle(),
                field::BACKOFF_ATTEMPTS => i64::from(c.backoff_attempts()),
                _ => return Err(conversion("campo desconocido")),
            })
        })
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_neomambi_unbound_tunnel_core_NativeCore_ctlText<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    handle: jlong,
    which: jint,
) -> JString<'local> {
    env.with_env(|env| -> Result<JString<'local>> {
        let text = guarded(|| {
            let Some(shared) = controller(handle) else {
                return Ok(None);
            };
            let c = shared.lock();
            Ok(Some(match which {
                field::CAUSE => c.cause(),
                field::LAST_FAILURE => c.last_failure(),
                _ => return Err(conversion("campo desconocido")),
            }))
        })?;
        new_opt_string(env, text.as_deref())
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

// ---------------------------------------------------------------------------
// Espera exponencial.

/// Espera del intento `attempt` (contado desde 0) con la variación `random`.
pub fn backoff_delay(attempt: i32, random: f64) -> i64 {
    Backoff::delay_for(Backoff::nominal_millis(attempt), random)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_neomambi_unbound_tunnel_core_NativeCore_backoffDelay<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    attempt: jint,
    random: jdouble,
) -> jlong {
    env.with_env(|_env| guarded(|| Ok(backoff_delay(attempt, random))))
        .resolve::<ThrowRuntimeExAndDefault>()
}

// ---------------------------------------------------------------------------
// JSON del motor.

/// `{ipv4, ipv6, dns_v4, dns_v6}` de `NativeEngineConfig.tun`. Java nunca lo
/// pasa nulo ni corto (antes fallaría con NullPointerException), pero si
/// llegara así se lanza la misma excepción.
fn read_tun(env: &mut Env<'_>, arr: &JObjectArray<'_, JString<'_>>) -> Result<TunAddrs> {
    match read_string_array(env, arr)? {
        Some(v) if v.len() == 4 => {
            let mut it = v.into_iter();
            let mut next = || it.next().flatten();
            Ok(TunAddrs {
                ipv4: next(),
                ipv6: next(),
                dns_v4: next(),
                dns_v6: next(),
            })
        }
        _ => Err(null_argument(env)),
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_neomambi_unbound_tunnel_core_NativeCore_engineConfigTor<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    generation: jlong,
    state_dir: JString<'local>,
    cache_dir: JString<'local>,
    bridges: JObjectArray<'local, JString<'local>>,
    use_bridges: jboolean,
    low_memory: jboolean,
    tun: JObjectArray<'local, JString<'local>>,
    mesh_egress: jboolean,
) -> JString<'local> {
    env.with_env(|env| -> Result<JString<'local>> {
        let state_dir = read_string(env, &state_dir)?;
        let cache_dir = read_string(env, &cache_dir)?;
        let bridges = read_string_array(env, &bridges)?;
        let tun = read_tun(env, &tun)?;
        let out = guarded(|| {
            Ok(engine_config::tor(
                generation,
                state_dir.as_deref(),
                cache_dir.as_deref(),
                bridges.as_deref(),
                use_bridges,
                low_memory,
                &tun,
                mesh_egress,
            ))
        })?;
        new_opt_string(env, out.as_deref())
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn Java_com_neomambi_unbound_tunnel_core_NativeCore_engineConfigVpn<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    generation: jlong,
    has_provider: jboolean,
    public_key: JString<'local>,
    preshared_key: JString<'local>,
    endpoint: JString<'local>,
    addresses: JObjectArray<'local, JString<'local>>,
    dns: JObjectArray<'local, JString<'local>>,
    allowed_ips: JObjectArray<'local, JString<'local>>,
    persistent_keepalive: jint,
    private_key: JString<'local>,
    state_dir: JString<'local>,
    cache_dir: JString<'local>,
    tun: JObjectArray<'local, JString<'local>>,
) -> JString<'local> {
    env.with_env(|env| -> Result<JString<'local>> {
        let tun = read_tun(env, &tun)?;
        let peer = VpnPeer {
            public_key: read_string(env, &public_key)?,
            preshared_key: read_string(env, &preshared_key)?,
            endpoint: read_string(env, &endpoint)?,
            addresses: read_string_array(env, &addresses)?,
            dns: read_string_array(env, &dns)?,
            allowed_ips: read_string_array(env, &allowed_ips)?,
            persistent_keepalive,
        };
        let private_key = zeroize::Zeroizing::new(read_string(env, &private_key)?);
        let state_dir = read_string(env, &state_dir)?;
        let cache_dir = read_string(env, &cache_dir)?;
        let out = guarded(|| {
            Ok(engine_config::vpn(
                generation,
                has_provider.then_some(&peer),
                private_key.as_deref(),
                state_dir.as_deref(),
                cache_dir.as_deref(),
                &tun,
            ))
        })?;
        let out = zeroize::Zeroizing::new(out);
        new_opt_string(env, out.as_deref())
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

// ---------------------------------------------------------------------------
// Paquetes firmados.

/// Estado de `bundleVerify`: aceptado.
pub const VERIFY_OK: &str = "OK";
/// Estado de `bundleVerify`: el `NullPointerException` de Java.
pub const VERIFY_NPE: &str = "NPE";

fn num(v: impl ToString) -> Option<JavaString> {
    Some(utf16(&v.to_string()))
}

/// Resultado de [`bundle::verify`] aplanado en un `String[]` para Java.
///
/// - rechazo: `["E<ordinal>", mensaje]`; sin claves: `["NPE"]`;
/// - aceptado: `["OK", keyId, issuedAt, expiresAt, torUseBridges, n,
///   puentes..., m, proveedores...]`, cada proveedor como `name, endpoint,
///   publicKey, presharedKey|null, labPrivateKey|null, mtu, keepalive` y
///   después `addresses`, `dns` y `allowedIps`, cada lista precedida de su
///   longitud.
pub fn encode_verify(
    result: &core::result::Result<Bundle, VerifyError>,
) -> Vec<Option<JavaString>> {
    let b = match result {
        Err(VerifyError::NullTrusted) => return vec![Some(utf16(VERIFY_NPE))],
        Err(VerifyError::Bundle(e)) => {
            return vec![num(format!("E{}", e.error as i32)), Some(utf16(e.message))];
        }
        Ok(b) => b,
    };
    let mut out = vec![
        Some(utf16(VERIFY_OK)),
        Some(b.key_id.clone()),
        num(b.issued_at),
        num(b.expires_at),
        num(b.tor_use_bridges),
    ];
    let list = |out: &mut Vec<Option<JavaString>>, items: &[JavaString]| {
        out.push(num(items.len()));
        out.extend(items.iter().cloned().map(Some));
    };
    list(&mut out, &b.tor_bridges);
    out.push(num(b.wireguard.len()));
    for p in &b.wireguard {
        out.push(Some(p.name.clone()));
        out.push(Some(p.endpoint.clone()));
        out.push(Some(p.public_key.clone()));
        out.push(p.preshared_key.clone());
        out.push(p.lab_private_key.clone());
        out.push(num(p.mtu));
        out.push(num(p.persistent_keepalive));
        list(&mut out, &p.addresses);
        list(&mut out, &p.dns);
        list(&mut out, &p.allowed_ips);
    }
    out
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_neomambi_unbound_tunnel_core_NativeCore_bundleVerify<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    raw: JByteArray<'local>,
    ids: JObjectArray<'local, JString<'local>>,
    keys: JObjectArray<'local, JByteArray<'local>>,
    now_seconds: jlong,
) -> JObjectArray<'local, JString<'local>> {
    env.with_env(|env| -> Result<JObjectArray<'local, JString<'local>>> {
        let raw = read_bytes(env, &raw)?;
        let trusted = match read_string_array(env, &ids)? {
            None => None,
            Some(ids) => {
                let mut out = Vec::with_capacity(ids.len());
                for (i, id) in ids.into_iter().enumerate() {
                    let k = keys.get_element(env, i)?;
                    let spki = read_bytes(env, &k)?;
                    env.delete_local_ref(k);
                    // Entradas sin clave o sin nombre: Map.get nunca las devolvería.
                    if let (Some(id), Some(spki)) = (id, spki) {
                        out.push(TrustedKey { id, spki });
                    }
                }
                Some(out)
            }
        };
        let encoded = guarded(|| {
            let r = bundle::verify(raw.as_deref(), trusted.as_deref(), now_seconds);
            Ok(encode_verify(&r))
        })?;
        new_string_array(env, &encoded)
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_neomambi_unbound_tunnel_core_NativeCore_bundleParseTrustedKeys<
    'local,
>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    entries: JObjectArray<'local, JString<'local>>,
) -> JObjectArray<'local, JObject<'local>> {
    env.with_env(|env| -> Result<JObjectArray<'local, JObject<'local>>> {
        let entries = read_string_array(env, &entries)?;
        let parsed = guarded(|| Ok(bundle::parse_trusted_keys(entries.as_deref())))?;
        let Ok(keys) = parsed else {
            // Entrada nula: Java lanzaría NullPointerException.
            return Ok(JObjectArray::<JObject>::null());
        };
        let arr = JObjectArray::<JObject>::new(env, keys.len() * 2, JObject::null())?;
        for (i, k) in keys.iter().enumerate() {
            let id = new_string(env, &k.id)?;
            arr.set_element(env, 2 * i, &id)?;
            env.delete_local_ref(id);
            let der = env.byte_array_from_slice(&k.spki)?;
            arr.set_element(env, 2 * i + 1, &der)?;
            env.delete_local_ref(der);
        }
        Ok(arr)
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

// ---------------------------------------------------------------------------
// /proc/net.

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn Java_com_neomambi_unbound_tunnel_core_NativeCore_procNetFind<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    text: JString<'local>,
    local: JByteArray<'local>,
    local_port: jint,
    remote: JByteArray<'local>,
    remote_port: jint,
    allow_unconnected: jboolean,
) -> jint {
    env.with_env(|env| -> Result<jint> {
        let text = read_string(env, &text)?.ok_or_else(|| null_argument(env))?;
        let local = read_bytes(env, &local)?.ok_or_else(|| null_argument(env))?;
        let remote = read_bytes(env, &remote)?.ok_or_else(|| null_argument(env))?;
        guarded(|| {
            Ok(procnet::find(
                &text,
                &local,
                local_port,
                &remote,
                remote_port,
                allow_unconnected,
            ))
        })
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn Java_com_neomambi_unbound_tunnel_core_NativeCore_procNetLookup<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    root: JString<'local>,
    ip_protocol: jint,
    local: JByteArray<'local>,
    local_port: jint,
    remote: JByteArray<'local>,
    remote_port: jint,
) -> jint {
    env.with_env(|env| -> Result<jint> {
        // Mismo orden que ProcNetOwner.lookup: protocolo desconocido → -1 sin
        // mirar las direcciones; después NPE por la primera dirección nula.
        if ip_protocol != procnet::PROTO_TCP && ip_protocol != procnet::PROTO_UDP {
            return Ok(-1);
        }
        // Java concatena `root + "proc/net/tcp"`: una raíz nula es "null".
        let root = read_string(env, &root)?.unwrap_or_else(|| utf16("null"));
        let local = read_bytes(env, &local)?.ok_or_else(|| null_argument(env))?;
        let remote = read_bytes(env, &remote)?.ok_or_else(|| null_argument(env))?;
        let root = String::from_utf16(&root).map_err(|_| conversion("ruta"))?;
        guarded(|| {
            Ok(procnet::lookup(
                Path::new(&root),
                ip_protocol,
                &local,
                local_port,
                &remote,
                remote_port,
            ))
        })
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_neomambi_unbound_tunnel_core_NativeCore_procNetAddress<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    field: JString<'local>,
) -> JByteArray<'local> {
    env.with_env(|env| -> Result<JByteArray<'local>> {
        let field = read_string(env, &field)?.ok_or_else(|| null_argument(env))?;
        match guarded(|| Ok(procnet::address(&field)))? {
            Some(a) => env.byte_array_from_slice(&a),
            // Java: IllegalArgumentException (la lanza NativeProcNetOwner).
            None => Ok(JByteArray::null()),
        }
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

/// Valor de `procNetPort` cuando Java lanzaría IllegalArgumentException.
pub const PORT_INVALID: i64 = i64::MIN;

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_neomambi_unbound_tunnel_core_NativeCore_procNetPort<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    field: JString<'local>,
) -> jlong {
    env.with_env(|env| -> Result<jlong> {
        let field = read_string(env, &field)?.ok_or_else(|| null_argument(env))?;
        guarded(|| Ok(procnet::port(&field).map_or(PORT_INVALID, i64::from)))
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

// ---------------------------------------------------------------------------
// Texto de las causas.

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_neomambi_unbound_tunnel_core_NativeCore_describeCause<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    c: JString<'local>,
) -> JString<'local> {
    env.with_env(|env| -> Result<JString<'local>> {
        let c = read_string(env, &c)?;
        let out = guarded(|| Ok(cause::describe_cause(c.as_deref())))?;
        new_string(env, &out)
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_neomambi_unbound_tunnel_core_NativeCore_describeWithLastFailure<
    'local,
>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    state: jint,
    c: JString<'local>,
    last_failure: JString<'local>,
) -> JString<'local> {
    env.with_env(|env| -> Result<JString<'local>> {
        let c = read_string(env, &c)?;
        let last = read_string(env, &last_failure)?;
        let out = guarded(|| {
            Ok(cause::describe_with_last_failure(
                state,
                c.as_deref(),
                last.as_deref(),
            ))
        })?;
        new_string(env, &out)
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_frees_controllers() {
        let before = controllers_alive();
        let a = controller_new();
        let b = controller_new();
        assert!(a > 0 && b > a);
        assert_eq!(controllers_alive(), before + 2);
        controller_free(a);
        controller_free(a);
        controller_free(b);
        assert_eq!(controllers_alive(), before);
        assert!(controller(a).is_none());
    }

    #[test]
    fn backoff_delay_is_the_java_formula() {
        assert_eq!(backoff_delay(0, 0.5), 1000);
        assert_eq!(backoff_delay(6, 0.5), 60000);
        assert_eq!(backoff_delay(i32::MIN, 0.0), 1000);
    }

    #[test]
    fn verify_result_encoding() {
        let npe = encode_verify(&Err(VerifyError::NullTrusted));
        assert_eq!(npe, vec![Some(utf16(VERIFY_NPE))]);
        let e = encode_verify(&bundle::verify(Some(b"x"), Some(&[]), 0));
        assert_eq!(
            e,
            vec![Some(utf16("E0")), Some(utf16("paquete mal formado"))]
        );
    }
}
