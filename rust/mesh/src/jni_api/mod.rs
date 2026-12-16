// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
//! Frontera JNI: `com.neomambi.unbound.meshcore.NativeMeshNode`, `NativeMessageLog`
//! (en [`history`]), `NativeServiceRules` (en [`service`]), `NativeBleLinks` (en
//! [`ble`]) y `NativeBench`.
//!
//! Solo se compila con la característica `jni`; el núcleo no depende de ella.
//!
//! Invariantes (este módulo es el único del crate que admite `unsafe`):
//! - El único `unsafe` es `#[unsafe(no_mangle)]` sobre las exportaciones
//!   `Java_…`. Cada firma Rust coincide con la declaración `native` de
//!   NativeMeshNode.java / NativeBench.java: si cambia una, cambia la otra.
//! - Ningún pánico cruza la frontera: toda exportación pasa por [`entry`], que
//!   ejecuta la lógica dentro de `catch_unwind` (además del que ya pone
//!   `EnvUnowned::with_env`) y convierte el pánico en excepción Java.
//! - Java nunca recibe punteros: un nodo es un identificador en un registro de
//!   `Arc<MeshNode>`. Cerrar dos veces o usar un nodo cerrado lanza
//!   `IllegalStateException`; una llamada en curso conserva su `Arc`, así que
//!   cerrar desde otro hilo no libera memoria en uso.
//! - Los callbacks hacia Java (almacén, reloj, azar, enlaces y oyentes) se hacen
//!   siempre en el hilo que llamó al nodo, que ya está enlazado a la JVM. Una
//!   excepción Java en un callback se recoge, se limpia y atraviesa el núcleo
//!   como pánico con carga [`JavaThrown`] (o [`FatalUnwind`] si es un
//!   `java.lang.Error`): el núcleo la trata como meshcore trata una
//!   `RuntimeException` (o un `Error`) y al volver a Java se relanza el mismo
//!   objeto. Nunca se desenrolla a través de código del crate `jni`.
//! - Las `IOException` del almacén Java pasan al núcleo como `StoreError::Io` y
//!   se guardan por hilo para relanzarlas tal cual (constructor) o adjuntarlas
//!   como causa de `MeshException(STORAGE)`.

#[cfg(feature = "bench")]
mod bench;

use crate::node::{FatalUnwind, MeshConfig, MeshListener, MeshNode, NodeError, RuntimeKind};
use crate::store::{FileStore, PersistentStore, StoreError, StoreResult};
use crate::transport::Link;
use crate::{crypto::RandomSource, util::Clock};
use jni::errors::ThrowRuntimeExAndDefault;
use jni::objects::{JByteArray, JClass, JLongArray, JObject, JString, JThrowable, JValue};
use jni::refs::Global;
use jni::strings::JNIString;
use jni::sys::{jboolean, jint, jlong};
use jni::vm::{AttachConfig, AttachmentExceptionPolicy};
use jni::{Env, EnvUnowned, JavaVM, jni_sig, jni_str};
use std::any::Any;
use std::cell::RefCell;
use std::collections::HashMap;
use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind, panic_any};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex, Once, OnceLock};

/// Capacidad del marco local de cada callback (referencias locales).
const LOCAL_FRAME: usize = 16;

// ------------------------------------------------------------------ excepciones Java en vuelo

/// Excepción Java que atraviesa código Rust como carga de pánico.
pub(crate) struct JavaThrown(pub(crate) Global<JThrowable<'static>>);

#[derive(Clone, Copy, PartialEq, Eq)]
enum ThrowKind {
    /// `java.lang.Error`: meshcore no lo captura.
    Error,
    /// `RuntimeException`.
    Runtime,
    /// Comprobada (`IOException` del almacén).
    Checked,
}

struct Thrown {
    kind: ThrowKind,
    ex: Global<JThrowable<'static>>,
}

impl Thrown {
    /// Propaga la excepción por el núcleo como lo haría Java.
    fn unwind(self) -> ! {
        match self.kind {
            ThrowKind::Error => panic_any(FatalUnwind(Box::new(JavaThrown(self.ex)))),
            ThrowKind::Runtime | ThrowKind::Checked => panic_any(JavaThrown(self.ex)),
        }
    }
}

thread_local! {
    /// Última `IOException` del almacén Java en este hilo (ver la cabecera).
    static LAST_IO: RefCell<Option<Global<JThrowable<'static>>>> = const { RefCell::new(None) };
}

fn take_last_io() -> Option<Global<JThrowable<'static>>> {
    LAST_IO.with(|s| s.borrow_mut().take())
}

/// Silencia en el gancho de pánicos las cargas que solo transportan excepciones Java.
fn install_panic_hook() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let p = info.payload();
            if p.is::<JavaThrown>() || p.is::<FatalUnwind>() {
                return;
            }
            previous(info);
        }));
    });
}

/// Recoge y limpia la excepción pendiente.
fn catch_pending(env: &mut Env) -> jni::errors::Result<Thrown> {
    let Some(t) = env.exception_occurred() else {
        return Err(jni::errors::Error::JavaException);
    };
    env.exception_clear();
    let kind = if env.is_instance_of(&t, jni_str!("java/lang/Error"))? {
        ThrowKind::Error
    } else if env.is_instance_of(&t, jni_str!("java/lang/RuntimeException"))? {
        ThrowKind::Runtime
    } else {
        ThrowKind::Checked
    };
    Ok(Thrown {
        kind,
        ex: env.new_global_ref(&t)?,
    })
}

/// Llamada a Java desde un callback del núcleo. Un fallo interno de JNI (no una
/// excepción Java) se convierte en pánico, que el núcleo trata como
/// `RuntimeException`.
fn callback<T>(
    vm: &JavaVM,
    f: impl FnOnce(&mut Env) -> jni::errors::Result<T>,
) -> Result<T, Thrown> {
    let r = vm.attach_current_thread_with_config(
        || AttachConfig::new().exceptions_policy(AttachmentExceptionPolicy::Ignore),
        Some(LOCAL_FRAME),
        |env| -> jni::errors::Result<Result<T, Thrown>> {
            match f(env) {
                Ok(v) => Ok(Ok(v)),
                Err(jni::errors::Error::JavaException) => catch_pending(env).map(Err),
                Err(e) => Err(e),
            }
        },
    );
    match r {
        Ok(v) => v,
        Err(e) => panic!("fallo de JNI en un callback: {e}"),
    }
}

fn bytes_of(env: &mut Env, obj: JObject) -> jni::errors::Result<Option<Vec<u8>>> {
    if obj.is_null() {
        return Ok(None);
    }
    let a = env.cast_local::<JByteArray>(obj)?;
    Ok(Some(env.convert_byte_array(&a)?))
}

// ------------------------------------------------------------------ puente con NativeMeshNode.Bridge

/// Objeto Java `NativeMeshNode.Bridge`: reloj, azar, almacén y oyentes.
struct Bridge {
    vm: JavaVM,
    obj: Global<JObject<'static>>,
}

impl Bridge {
    fn call<T>(&self, f: impl FnOnce(&mut Env, &JObject) -> jni::errors::Result<T>) -> T {
        callback(&self.vm, |env| f(env, self.obj.as_obj())).unwrap_or_else(|t| t.unwind())
    }

    fn store<T>(
        &self,
        f: impl FnOnce(&mut Env, &JObject) -> jni::errors::Result<T>,
    ) -> StoreResult<T> {
        match callback(&self.vm, |env| f(env, self.obj.as_obj())) {
            Ok(v) => Ok(v),
            Err(t) if t.kind == ThrowKind::Checked => {
                LAST_IO.with(|s| *s.borrow_mut() = Some(t.ex));
                Err(StoreError::Io(io::Error::other(
                    "IOException del almacén Java",
                )))
            }
            Err(t) => t.unwind(),
        }
    }
}

impl Clock for Bridge {
    fn now_millis(&self) -> i64 {
        self.call(|env, o| {
            env.call_method(o, jni_str!("now"), jni_sig!("()J"), &[])?
                .j()
        })
    }
}

impl RandomSource for Bridge {
    fn next_bytes(&self, out: &mut [u8]) {
        let n = i32::try_from(out.len()).unwrap_or(i32::MAX);
        let got = self.call(|env, o| {
            let a = env
                .call_method(
                    o,
                    jni_str!("randomBytes"),
                    jni_sig!("(I)[B"),
                    &[JValue::Int(n)],
                )?
                .l()?;
            bytes_of(env, a)
        });
        match got {
            Some(b) if b.len() == out.len() => out.copy_from_slice(&b),
            _ => panic!("RandomSource no devolvió {} bytes", out.len()),
        }
    }
}

impl PersistentStore for Bridge {
    fn read(&self, key: &str) -> StoreResult<Option<Vec<u8>>> {
        self.store(|env, o| {
            let k = JString::from_str(env, key)?;
            let v = env
                .call_method(
                    o,
                    jni_str!("read"),
                    jni_sig!("(Ljava/lang/String;)[B"),
                    &[JValue::Object(&k)],
                )?
                .l()?;
            bytes_of(env, v)
        })
    }

    fn write(&self, key: &str, value: &[u8]) -> StoreResult<()> {
        self.store(|env, o| {
            let k = JString::from_str(env, key)?;
            let v = env.byte_array_from_slice(value)?;
            env.call_method(
                o,
                jni_str!("write"),
                jni_sig!("(Ljava/lang/String;[B)V"),
                &[JValue::Object(&k), JValue::Object(&v)],
            )?;
            Ok(())
        })
    }

    fn delete(&self, key: &str) -> StoreResult<()> {
        self.store(|env, o| {
            let k = JString::from_str(env, key)?;
            env.call_method(
                o,
                jni_str!("delete"),
                jni_sig!("(Ljava/lang/String;)V"),
                &[JValue::Object(&k)],
            )?;
            Ok(())
        })
    }

    fn list(&self, prefix: &str) -> StoreResult<Vec<String>> {
        // Las claves solo usan [a-z0-9._-]: Java las une con '\n'.
        self.store(|env, o| {
            let p = JString::from_str(env, prefix)?;
            let v = env
                .call_method(
                    o,
                    jni_str!("list"),
                    jni_sig!("(Ljava/lang/String;)Ljava/lang/String;"),
                    &[JValue::Object(&p)],
                )?
                .l()?;
            let s = env.cast_local::<JString>(v)?.try_to_string(env)?;
            Ok(if s.is_empty() {
                Vec::new()
            } else {
                s.split('\n').map(str::to_string).collect()
            })
        })
    }
}

impl MeshListener for Bridge {
    fn on_message(&self, contact_id: &str, message_id: &str, body: &[u8], sent_at: i64) {
        self.call(|env, o| {
            let c = JString::from_str(env, contact_id)?;
            let m = JString::from_str(env, message_id)?;
            let b = env.byte_array_from_slice(body)?;
            env.call_method(
                o,
                jni_str!("onMessage"),
                jni_sig!("(Ljava/lang/String;Ljava/lang/String;[BJ)V"),
                &[
                    JValue::Object(&c),
                    JValue::Object(&m),
                    JValue::Object(&b),
                    JValue::Long(sent_at),
                ],
            )?;
            Ok(())
        })
    }

    fn on_message_state(&self, message_id: &str, state: i32) {
        self.call(|env, o| {
            let m = JString::from_str(env, message_id)?;
            env.call_method(
                o,
                jni_str!("onMessageState"),
                jni_sig!("(Ljava/lang/String;I)V"),
                &[JValue::Object(&m), JValue::Int(state)],
            )?;
            Ok(())
        })
    }

    fn on_identity_changed(&self, contact_id: &str) {
        self.call(|env, o| {
            let c = JString::from_str(env, contact_id)?;
            env.call_method(
                o,
                jni_str!("onIdentityChanged"),
                jni_sig!("(Ljava/lang/String;)V"),
                &[JValue::Object(&c)],
            )?;
            Ok(())
        })
    }

    fn on_public_message(&self, sender: &str, nickname: Option<&str>, text: &str) {
        self.call(|env, o| {
            let s = JString::from_str(env, sender)?;
            let n = match nickname {
                Some(n) => JString::from_str(env, n)?,
                None => JString::null(),
            };
            let t = JString::from_str(env, text)?;
            env.call_method(
                o,
                jni_str!("onPublicMessage"),
                jni_sig!("(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)V"),
                &[JValue::Object(&s), JValue::Object(&n), JValue::Object(&t)],
            )?;
            Ok(())
        })
    }
}

/// `transport.Link` de Java. `id()` se lee una vez al subir el enlace (meshcore lo
/// usa como clave de mapa: es constante por contrato).
struct JavaLink {
    vm: JavaVM,
    obj: Global<JObject<'static>>,
    id: String,
}

impl Link for JavaLink {
    fn id(&self) -> String {
        self.id.clone()
    }

    fn max_frame_size(&self) -> i32 {
        callback(&self.vm, |env| {
            env.call_method(
                self.obj.as_obj(),
                jni_str!("maxFrameSize"),
                jni_sig!("()I"),
                &[],
            )?
            .i()
        })
        .unwrap_or_else(|t| t.unwind())
    }

    fn send(&self, frame: &[u8]) -> bool {
        callback(&self.vm, |env| {
            let f = env.byte_array_from_slice(frame)?;
            env.call_method(
                self.obj.as_obj(),
                jni_str!("send"),
                jni_sig!("([B)Z"),
                &[JValue::Object(&f)],
            )?
            .z()
        })
        .unwrap_or_else(|t| t.unwind())
    }
}

// ------------------------------------------------------------------ registro de nodos

type Registry = Mutex<HashMap<i64, Arc<MeshNode>>>;

fn registry() -> &'static Registry {
    static NODES: OnceLock<Registry> = OnceLock::new();
    NODES.get_or_init(|| Mutex::new(HashMap::new()))
}

static NEXT_HANDLE: AtomicI64 = AtomicI64::new(1);

fn node(handle: i64) -> Result<Arc<MeshNode>, Fault> {
    let map = registry().lock().unwrap_or_else(|e| e.into_inner());
    map.get(&handle).cloned().ok_or(Fault::Closed)
}

// ------------------------------------------------------------------ entrada y errores

/// Fallo de una exportación, que se convierte en la excepción Java equivalente.
enum Fault {
    Node(NodeError),
    Closed,
    /// Historial cerrado (`NativeMessageLog`).
    LogClosed,
    /// Enlaces Bluetooth cerrados (`NativeBleLinks`).
    BleClosed,
    /// Salida por la malla cerrada (`NativeEgress`).
    EgressClosed,
    Jni(jni::errors::Error),
    Io(io::Error),
}

impl From<NodeError> for Fault {
    fn from(e: NodeError) -> Self {
        Fault::Node(e)
    }
}

impl From<jni::errors::Error> for Fault {
    fn from(e: jni::errors::Error) -> Self {
        Fault::Jni(e)
    }
}

/// Envoltorio común: sin pánicos hacia la JVM y cada fallo como su excepción.
fn entry<'l, T, F>(env: &mut EnvUnowned<'l>, class: &JClass<'l>, f: F) -> T
where
    T: Default,
    F: FnOnce(&mut Env<'l>) -> Result<T, Fault>,
{
    install_panic_hook();
    env.with_env(|env| -> jni::errors::Result<T> {
        take_last_io();
        let r = catch_unwind(AssertUnwindSafe(|| f(env)));
        let raised = match r {
            Ok(Ok(v)) => return Ok(v),
            Ok(Err(fault)) => raise_fault(env, class, fault),
            Err(payload) => raise_panic(env, payload),
        };
        take_last_io();
        match raised {
            Ok(()) | Err(jni::errors::Error::JavaException) => Ok(T::default()),
            Err(e) => Err(e),
        }
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

fn throw_new(env: &mut Env, class: &str, msg: &str) -> jni::errors::Result<()> {
    env.throw_new(JNIString::new(class), JNIString::new(msg))
}

fn raise_fault(env: &mut Env, class: &JClass, fault: Fault) -> jni::errors::Result<()> {
    match fault {
        Fault::Jni(jni::errors::Error::JavaException) => Ok(()),
        Fault::Jni(e) => throw_new(env, "java/lang/IllegalStateException", &format!("JNI: {e}")),
        Fault::Closed => throw_new(
            env,
            "java/lang/IllegalStateException",
            "NativeMeshNode cerrado",
        ),
        Fault::LogClosed => throw_new(
            env,
            "java/lang/IllegalStateException",
            "NativeMessageLog cerrado",
        ),
        Fault::BleClosed => throw_new(
            env,
            "java/lang/IllegalStateException",
            "NativeBleLinks cerrado",
        ),
        Fault::EgressClosed => throw_new(
            env,
            "java/lang/IllegalStateException",
            "NativeEgress cerrado",
        ),
        Fault::Io(e) => throw_new(env, "java/io/IOException", &e.to_string()),
        Fault::Node(NodeError::Mesh(m)) => {
            let reason = JString::from_str(env, m.reason.name())?;
            let msg = JString::from_str(env, &m.message)?;
            let cause = take_last_io();
            let null = JObject::null();
            let cause_obj: &JObject = match &cause {
                Some(g) => g.as_obj(),
                None => &null,
            };
            let ex = env
                .call_static_method(
                    class,
                    jni_str!("meshException"),
                    jni_sig!(
                        "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/Throwable;)Lcom/neomambi/unbound/meshcore/MeshException;"
                    ),
                    &[
                        JValue::Object(&reason),
                        JValue::Object(&msg),
                        JValue::Object(cause_obj),
                    ],
                )?
                .l()?;
            let ex = env.cast_local::<JThrowable>(ex)?;
            env.throw(&ex)
        }
        Fault::Node(NodeError::Io(msg)) => match take_last_io() {
            Some(original) => env.throw(&original),
            None => throw_new(env, "java/io/IOException", &msg),
        },
        Fault::Node(NodeError::Runtime { kind, message }) => {
            let class = match kind {
                RuntimeKind::IllegalArgument => "java/lang/IllegalArgumentException",
                RuntimeKind::IllegalState => "java/lang/IllegalStateException",
                RuntimeKind::WireFormat => "com/neomambi/unbound/meshcore/util/WireFormatException",
                RuntimeKind::Other => "java/lang/RuntimeException",
            };
            throw_new(env, class, &message)
        }
    }
}

fn panic_message(p: &(dyn Any + Send)) -> String {
    if let Some(s) = p.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = p.downcast_ref::<String>() {
        s.clone()
    } else {
        "pánico sin mensaje".to_string()
    }
}

fn raise_panic(env: &mut Env, payload: Box<dyn Any + Send>) -> jni::errors::Result<()> {
    let payload = match payload.downcast::<FatalUnwind>() {
        Ok(f) => f.0,
        Err(p) => p,
    };
    match payload.downcast::<JavaThrown>() {
        Ok(t) => env.throw(&t.0),
        Err(p) => throw_new(
            env,
            "java/lang/IllegalStateException",
            &format!("pánico en unbound-mesh: {}", panic_message(&*p)),
        ),
    }
}

fn opt_string(env: &mut Env, s: &JString) -> jni::errors::Result<Option<String>> {
    if s.is_null() {
        Ok(None)
    } else {
        s.try_to_string(env).map(Some)
    }
}

/// Las cadenas nulas se leen como "" (nunca coinciden con un identificador real:
/// meshcore devuelve lo mismo al buscar `null` en sus mapas).
fn string(env: &mut Env, s: &JString) -> jni::errors::Result<String> {
    Ok(opt_string(env, s)?.unwrap_or_default())
}

fn opt_bytes(env: &mut Env, a: &JByteArray) -> jni::errors::Result<Option<Vec<u8>>> {
    if a.is_null() {
        Ok(None)
    } else {
        env.convert_byte_array(a).map(Some)
    }
}

// ------------------------------------------------------------------ configuración

/// Orden de `NativeMeshNode.configValues`.
fn config_from(nickname: Option<String>, v: &[i64]) -> Result<MeshConfig, Fault> {
    if v.len() != 15 {
        return Err(Fault::Node(NodeError::Runtime {
            kind: RuntimeKind::IllegalArgument,
            message: "configuración incompleta".into(),
        }));
    }
    Ok(MeshConfig {
        nickname,
        unbound_extensions: v[0] != 0,
        live_noise_delivery: v[1] != 0,
        max_hops: v[2] as i32,
        profile_queue_bytes: v[3],
        neighbour_queue_bytes: v[4],
        low_battery_percent: v[5] as i32,
        relay_on_low_battery: v[6] != 0,
        offer_retry_ms: v[7],
        policy_retry_ms: v[8],
        announce_interval_ms: v[9],
        fragment_threshold: v[10] as i32,
        max_clock_skew_ms: v[11],
        max_seen_ids: v[12] as i32,
        state_retention_ms: v[13],
        receipt_lifetime_ms: v[14],
    })
}

// ------------------------------------------------------------------ exportaciones

macro_rules! export {
    ($name:ident ( $($arg:ident : $ty:ty),* $(,)? ) -> $ret:ty, |$env:ident| { $($body:tt)* } $(,)?) => {
        #[unsafe(no_mangle)]
        pub extern "system" fn $name<'l>(
            mut unowned: EnvUnowned<'l>,
            class: JClass<'l>,
            $($arg: $ty),*
        ) -> $ret {
            entry(&mut unowned, &class, |$env: &mut Env<'l>| -> Result<$ret, Fault> { $($body)* })
        }
    };
}

export!(
    Java_com_neomambi_unbound_meshcore_NativeMeshNode_nOpen(
        bridge: JObject<'l>,
        nickname: JString<'l>,
        cfg: JLongArray<'l>,
        file_store_dir: JString<'l>,
    ) -> jlong,
    |env| {
        let nickname = opt_string(env, &nickname)?;
        let len = cfg.len(env)?;
        let mut values = vec![0i64; len];
        cfg.get_region(env, 0, &mut values)?;
        let config = config_from(nickname, &values)?;
        let vm = env.get_java_vm()?;
        let bridge = Arc::new(Bridge {
            vm,
            obj: env.new_global_ref(&bridge)?,
        });
        let store: Arc<dyn PersistentStore> = match opt_string(env, &file_store_dir)? {
            // Mismo directorio que el FileStore Java recibido: el formato en disco es el mismo.
            Some(dir) => Arc::new(FileStore::open(dir).map_err(Fault::Io)?),
            None => bridge.clone(),
        };
        let node = MeshNode::new(config, store, bridge.clone(), bridge.clone())?;
        node.add_listener(bridge);
        let handle = NEXT_HANDLE.fetch_add(1, Ordering::SeqCst);
        registry()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(handle, Arc::new(node));
        Ok(handle)
    }
);

export!(
    Java_com_neomambi_unbound_meshcore_NativeMeshNode_nClose(h: jlong) -> (),
    |_env| {
        let removed = registry()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&h);
        // Se suelta fuera del cerrojo del registro: libera referencias globales.
        drop(removed);
        Ok(())
    }
);

export!(
    Java_com_neomambi_unbound_meshcore_NativeMeshNode_nPeerIdHex(h: jlong) -> JString<'l>,
    |env| { Ok(JString::from_str(env, node(h)?.peer_id_hex())?) }
);

export!(
    Java_com_neomambi_unbound_meshcore_NativeMeshNode_nIdentityUrl(h: jlong) -> JString<'l>,
    |env| { Ok(JString::from_str(env, node(h)?.get_identity_url())?) }
);

export!(
    Java_com_neomambi_unbound_meshcore_NativeMeshNode_nFingerprint(h: jlong) -> JString<'l>,
    |env| { Ok(JString::from_str(env, node(h)?.fingerprint())?) }
);

export!(
    Java_com_neomambi_unbound_meshcore_NativeMeshNode_nSendLocal(
        h: jlong,
        contact_id: JString<'l>,
        body: JByteArray<'l>,
        ttl: jlong,
    ) -> JString<'l>,
    |env| {
        let n = node(h)?;
        let contact_id = string(env, &contact_id)?;
        let body = opt_bytes(env, &body)?;
        let id = n.send_local(&contact_id, body.as_deref(), ttl)?;
        Ok(JString::from_str(env, id)?)
    }
);

export!(
    Java_com_neomambi_unbound_meshcore_NativeMeshNode_nMessageState(
        h: jlong,
        id: JString<'l>,
    ) -> jint,
    |env| {
        let n = node(h)?;
        let id = string(env, &id)?;
        Ok(n.get_message_state(&id)?)
    }
);

export!(
    Java_com_neomambi_unbound_meshcore_NativeMeshNode_nAllowRelay(
        h: jlong,
        enabled: jboolean,
        quota: jlong,
        expires_at: jlong,
    ) -> (),
    |_env| { Ok(node(h)?.allow_relay(enabled, quota, expires_at)?) }
);

export!(
    Java_com_neomambi_unbound_meshcore_NativeMeshNode_nSetBatteryLevel(
        h: jlong,
        percent: jint,
        charging: jboolean,
    ) -> (),
    |_env| { Ok(node(h)?.set_battery_level(percent, charging)?) }
);

export!(
    Java_com_neomambi_unbound_meshcore_NativeMeshNode_nRevokePeer(
        h: jlong,
        id: JString<'l>,
    ) -> jboolean,
    |env| {
        let n = node(h)?;
        let id = string(env, &id)?;
        Ok(n.revoke_peer(&id)?)
    }
);

export!(
    Java_com_neomambi_unbound_meshcore_NativeMeshNode_nSetDiscoveryEnabled(
        h: jlong,
        enabled: jboolean,
        until: jlong,
    ) -> (),
    |_env| { Ok(node(h)?.set_discovery_enabled(enabled, until)?) }
);

export!(
    Java_com_neomambi_unbound_meshcore_NativeMeshNode_nIsDiscoveryActive(h: jlong) -> jboolean,
    |_env| { Ok(node(h)?.is_discovery_active()?) }
);

export!(
    Java_com_neomambi_unbound_meshcore_NativeMeshNode_nAddContact(
        h: jlong,
        url: JString<'l>,
        as_new: jboolean,
    ) -> jint,
    |env| {
        let n = node(h)?;
        let url = string(env, &url)?;
        Ok(if as_new {
            n.add_contact_as_new(&url)?
        } else {
            n.add_contact(&url)?
        })
    }
);

export!(
    Java_com_neomambi_unbound_meshcore_NativeMeshNode_nConfirmIdentityChange(
        h: jlong,
        id: JString<'l>,
    ) -> jboolean,
    |env| {
        let n = node(h)?;
        let id = string(env, &id)?;
        Ok(n.confirm_identity_change(&id)?)
    }
);

export!(
    Java_com_neomambi_unbound_meshcore_NativeMeshNode_nListContacts(h: jlong) -> JByteArray<'l>,
    |env| {
        // Registros de Contact.encode() con prefijo u32 de longitud.
        let mut out = Vec::new();
        for c in node(h)?.list_contacts()? {
            let b = c.encode().map_err(|e| {
                Fault::Node(NodeError::Runtime {
                    kind: RuntimeKind::IllegalState,
                    message: e.to_string(),
                })
            })?;
            out.extend_from_slice(&(b.len() as u32).to_be_bytes());
            out.extend_from_slice(&b);
        }
        Ok(env.byte_array_from_slice(&out)?)
    }
);

export!(
    Java_com_neomambi_unbound_meshcore_NativeMeshNode_nListContactsJson(h: jlong) -> JString<'l>,
    |env| { Ok(JString::from_str(env, node(h)?.list_contacts_json()?)?) }
);

export!(
    Java_com_neomambi_unbound_meshcore_NativeMeshNode_nPurgeQueue(h: jlong) -> (),
    |_env| { Ok(node(h)?.purge_queue()?) }
);

export!(
    Java_com_neomambi_unbound_meshcore_NativeMeshNode_nTick(h: jlong) -> (),
    |_env| { Ok(node(h)?.tick()?) }
);

export!(
    Java_com_neomambi_unbound_meshcore_NativeMeshNode_nShutdown(h: jlong) -> (),
    |_env| { Ok(node(h)?.shutdown()?) }
);

export!(
    Java_com_neomambi_unbound_meshcore_NativeMeshNode_nQueueStats(h: jlong) -> JLongArray<'l>,
    |env| {
        let q = node(h)?.queue_stats()?;
        let v = [
            i64::from(q.own_items),
            i64::from(q.relay_items),
            q.total_bytes,
            q.relay_bytes,
            i64::from(q.seen_ids),
            i64::from(q.relaying),
            q.storage_errors,
            q.frame_errors,
        ];
        let a = env.new_long_array(v.len())?;
        a.set_region(env, 0, &v)?;
        Ok(a)
    }
);

export!(
    Java_com_neomambi_unbound_meshcore_NativeMeshNode_nQueueStatsJson(h: jlong) -> JString<'l>,
    |env| { Ok(JString::from_str(env, node(h)?.queue_stats_json()?)?) }
);

export!(
    Java_com_neomambi_unbound_meshcore_NativeMeshNode_nLinkUp(
        h: jlong,
        link: JObject<'l>,
        id: JString<'l>,
    ) -> (),
    |env| {
        let n = node(h)?;
        let id = string(env, &id)?;
        let link = JavaLink {
            vm: env.get_java_vm()?,
            obj: env.new_global_ref(&link)?,
            id,
        };
        Ok(n.handle_link_up(Arc::new(link))?)
    }
);

export!(
    Java_com_neomambi_unbound_meshcore_NativeMeshNode_nLinkDown(h: jlong, id: JString<'l>) -> (),
    |env| {
        let n = node(h)?;
        let id = string(env, &id)?;
        Ok(n.handle_link_down(&id)?)
    }
);

export!(
    Java_com_neomambi_unbound_meshcore_NativeMeshNode_nFrame(
        h: jlong,
        id: JString<'l>,
        frame: JByteArray<'l>,
    ) -> (),
    |env| {
        let n = node(h)?;
        let id = string(env, &id)?;
        match opt_bytes(env, &frame)? {
            Some(f) => Ok(n.handle_frame(&id, &f)?),
            None => Ok(n.handle_null_frame()?),
        }
    }
);

// Solo para MeshBenchmark (pruebas de la JVM): no entra en el .so de Android.
#[cfg(feature = "bench")]
export!(
    Java_com_neomambi_unbound_meshcore_NativeBench_run(
        op: JString<'l>,
        iterations: jint,
        dir: JString<'l>,
    ) -> jlong,
    |env| {
        let op = string(env, &op)?;
        let dir = opt_string(env, &dir)?;
        bench::run(&op, iterations, dir.as_deref()).map_err(|m| {
            Fault::Node(NodeError::Runtime {
                kind: RuntimeKind::IllegalArgument,
                message: m,
            })
        })
    }
);

// Enlaces Bluetooth (NativeBleLinks), historial (NativeMessageLog) y reglas del
// servicio (NativeServiceRules); usan `export!` de arriba.
mod ble;
#[cfg(unix)]
mod egress;
mod history;
mod service;
