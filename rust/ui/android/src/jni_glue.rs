//! Frontera JNI con `com.neomambi.unbound.ui.NativeUi` (apps/uihost).
//!
//! Reglas:
//! - Solo el hilo principal llama aquí. Las ventanas viven en un registro del
//!   hilo; una llamada que entra mientras otra usa la misma ventana (no debería
//!   ocurrir: el anfitrión no reenvía eventos mientras aplica un lote) se
//!   ignora en vez de aliasar el estado.
//! - Ningún pánico cruza la frontera: `with_env` lo atrapa y cada operación va
//!   además dentro de `catch_unwind`. Ante error se devuelve `null`/0.
//! - Rust solo llama a Java dentro de `layout` (medir hojas, en el mismo hilo)
//!   y desde los trabajadores para pedir `requestDrain` (que solo publica una
//!   tarea en el hilo principal).

use std::cell::RefCell;
use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;
use std::sync::Arc;

use jni::errors::LogErrorAndDefault;
use jni::objects::{JByteArray, JFloatArray, JIntArray, JObject, JValue};
use jni::refs::Global;
use jni::sys::{jboolean, jfloat, jint, jlong};
use jni::{Env, EnvUnowned, JavaVM, jni_sig, jni_str};
use unbound_ui::{App, EventKind, PlatformEvent};

use crate::layout::{Intrinsic, LeafHost, LeafSize};
use crate::window::{AnyWindow, Screen, Window, shared_executor};

thread_local! {
    static WINDOWS: RefCell<HashMap<i64, Rc<RefCell<dyn AnyWindow>>>> = RefCell::new(HashMap::new());
    static NEXT: RefCell<i64> = const { RefCell::new(1) };
}

fn lookup(handle: i64) -> Option<Rc<RefCell<dyn AnyWindow>>> {
    WINDOWS.with(|w| w.borrow().get(&handle).cloned())
}

/// Anfitrión Java visto desde Rust (medidas y búfer de salida).
struct JavaLeaves<'a, 'local> {
    env: &'a mut Env<'local>,
    host: &'a JObject<'static>,
    out: &'a JIntArray<'static>,
}

impl LeafHost for JavaLeaves<'_, '_> {
    fn measure(&mut self, id: u64, c: [i32; 4]) -> LeafSize {
        let r = self.env.call_method(
            self.host,
            jni_str!("measureLeaf"),
            jni_sig!("(JIIII)V"),
            &[
                JValue::Long(id as i64),
                JValue::Int(c[0]),
                JValue::Int(c[1]),
                JValue::Int(c[2]),
                JValue::Int(c[3]),
            ],
        );
        let mut buf = [0i32; 4];
        if r.is_err() || self.out.get_region(self.env, 0, &mut buf).is_err() {
            return LeafSize {
                width: c[0],
                height: c[2],
                first_baseline: None,
                last_baseline: None,
            };
        }
        LeafSize {
            width: buf[0],
            height: buf[1],
            first_baseline: (buf[2] >= 0).then_some(buf[2]),
            last_baseline: (buf[3] >= 0).then_some(buf[3]),
        }
    }

    fn intrinsic(&mut self, id: u64, which: Intrinsic, value: i32) -> i32 {
        self.env
            .call_method(
                self.host,
                jni_str!("leafIntrinsic"),
                jni_sig!("(JII)I"),
                &[
                    JValue::Long(id as i64),
                    JValue::Int(which as i32),
                    JValue::Int(value),
                ],
            )
            .and_then(|v| v.i())
            .unwrap_or(0)
    }
}

/// Despierta al hilo principal desde un trabajador.
fn java_waker(vm: JavaVM, host: Global<JObject<'static>>) -> Arc<dyn Fn() + Send + Sync> {
    Arc::new(move || {
        let _ = catch_unwind(AssertUnwindSafe(|| {
            vm.attach_current_thread(|env| -> jni::errors::Result<()> {
                env.call_method(
                    host.as_obj(),
                    jni_str!("requestDrain"),
                    jni_sig!("()V"),
                    &[],
                )?;
                Ok(())
            })
        }));
    })
}

fn to_bytes<'local>(
    env: &mut Env<'local>,
    v: Option<Vec<u8>>,
) -> jni::errors::Result<JByteArray<'local>> {
    match v {
        Some(b) => env.byte_array_from_slice(&b),
        None => Ok(JByteArray::default()),
    }
}

fn read_bytes(env: &Env<'_>, a: &JByteArray<'_>) -> Option<Vec<u8>> {
    if a.is_null() {
        None
    } else {
        env.convert_byte_array(a).ok()
    }
}

/// Entorno del dispositivo que codifica `UnboundHost.deviceBytes()`:
/// `1 oscuro:u8 carpeta:cadena idioma:cadena [api:u32]`, cadenas `n:u32
/// utf8[n]`. El nivel de API va al final: sin él queda en 0.
pub fn decode_env(b: &[u8], font_scale: f32) -> unbound_ui::Env {
    fn string(b: &[u8], i: &mut usize) -> Option<String> {
        let n = u32::from_le_bytes(b.get(*i..*i + 4)?.try_into().ok()?) as usize;
        let s = std::str::from_utf8(b.get(*i + 4..*i + 4 + n)?)
            .ok()?
            .to_string();
        *i += 4 + n;
        Some(s)
    }
    let mut e = unbound_ui::Env {
        system_font_scale: font_scale,
        ..unbound_ui::Env::default()
    };
    if b.first() != Some(&1) || b.len() < 2 {
        return e;
    }
    e.system_dark = b[1] != 0;
    let mut i = 2;
    if let Some(dir) = string(b, &mut i) {
        e.files_dir = (!dir.is_empty()).then(|| dir.into());
        if let Some(locale) = string(b, &mut i) {
            e.locale = locale;
            if let Some(api) = b.get(i..i + 4) {
                e.sdk_int = u32::from_le_bytes(api.try_into().expect("4 bytes"));
            }
        }
    }
    e
}

/// `create`: arranca la app `A` y devuelve su identificador (0 si falla).
#[allow(clippy::too_many_arguments)]
pub fn create<'local, A: App>(
    mut env: EnvUnowned<'local>,
    host: JObject<'local>,
    saved: JByteArray<'local>,
    density: jfloat,
    font_scale: jfloat,
    rtl: jboolean,
    device: JByteArray<'local>,
    measure_out: JIntArray<'local>,
) -> jlong {
    env.with_env(|env| -> jni::errors::Result<jlong> {
        if host.is_null() || measure_out.is_null() {
            return Ok(0);
        }
        let saved = read_bytes(env, &saved);
        let device = decode_env(&read_bytes(env, &device).unwrap_or_default(), font_scale);
        let vm = env.get_java_vm()?;
        let global = env.new_global_ref(&host)?;
        let host_ref = env.new_global_ref(&host)?;
        let out_ref = env.new_global_ref(&measure_out)?;
        let screen = Screen {
            density,
            font_scale,
            rtl,
        };
        let r = catch_unwind(AssertUnwindSafe(move || {
            let w = Window::<A>::new(
                saved.as_deref(),
                screen,
                device,
                shared_executor(),
                java_waker(vm, global),
            );
            let id = NEXT.with(|n| {
                let mut n = n.borrow_mut();
                let id = *n;
                *n += 1;
                id
            });
            let window: Rc<RefCell<dyn AnyWindow>> = Rc::new(RefCell::new(w));
            WINDOWS.with(|m| m.borrow_mut().insert(id, window));
            HOSTS.with(|m| m.borrow_mut().insert(id, Rc::new((host_ref, out_ref))));
            id
        }));
        Ok(r.unwrap_or(0))
    })
    .resolve::<LogErrorAndDefault>()
}

type HostRefs = Rc<(Global<JObject<'static>>, Global<JIntArray<'static>>)>;

thread_local! {
    /// Referencias al anfitrión y a su búfer de medida, por ventana.
    static HOSTS: RefCell<HashMap<i64, HostRefs>> = RefCell::new(HashMap::new());
}

/// Ejecuta `f` sobre la ventana si existe y no está ocupada.
fn with_window<'local>(
    env: &mut Env<'local>,
    handle: jlong,
    f: impl FnOnce(&mut dyn AnyWindow) -> Option<Vec<u8>>,
) -> jni::errors::Result<JByteArray<'local>> {
    let Some(e) = lookup(handle) else {
        return Ok(JByteArray::default());
    };
    let Ok(mut w) = e.try_borrow_mut() else {
        return Ok(JByteArray::default());
    };
    let r = catch_unwind(AssertUnwindSafe(|| f(&mut *w))).unwrap_or(None);
    drop(w);
    to_bytes(env, r)
}

pub fn take<'local>(mut env: EnvUnowned<'local>, handle: jlong) -> JByteArray<'local> {
    env.with_env(|env| with_window(env, handle, |w| w.take()))
        .resolve::<LogErrorAndDefault>()
}

pub fn event<'local>(
    mut env: EnvUnowned<'local>,
    handle: jlong,
    target: jlong,
    kind: jint,
    value: jboolean,
) -> JByteArray<'local> {
    env.with_env(|env| {
        let kind = match kind {
            1 => EventKind::Click,
            2 => EventKind::Toggle(value),
            3 => EventKind::ImeAction,
            4 => EventKind::DismissRequest,
            5 => EventKind::LongClick,
            6 => EventKind::Back,
            _ => return Ok(JByteArray::default()),
        };
        with_window(env, handle, |w| w.event(target as u64, kind))
    })
    .resolve::<LogErrorAndDefault>()
}

/// Texto nuevo de un campo, en UTF-8 (el anfitrión lo convierte desde
/// UTF-16; un sustituto suelto llega como U+FFFD).
pub fn text_changed<'local>(
    mut env: EnvUnowned<'local>,
    handle: jlong,
    target: jlong,
    text: JByteArray<'local>,
) -> JByteArray<'local> {
    env.with_env(|env| {
        let Some(text) = read_bytes(env, &text).and_then(|b| String::from_utf8(b).ok()) else {
            return Ok(JByteArray::default());
        };
        with_window(env, handle, |w| {
            w.event(target as u64, EventKind::TextChanged(text))
        })
    })
    .resolve::<LogErrorAndDefault>()
}

pub fn platform<'local>(
    mut env: EnvUnowned<'local>,
    handle: jlong,
    subscription: jlong,
    kind: jint,
    data: JByteArray<'local>,
) -> JByteArray<'local> {
    env.with_env(|env| {
        let ev = match kind {
            1 => PlatformEvent::Data(read_bytes(env, &data).unwrap_or_default()),
            2 => PlatformEvent::Lost,
            _ => return Ok(JByteArray::default()),
        };
        with_window(env, handle, |w| w.platform(subscription as u64, ev))
    })
    .resolve::<LogErrorAndDefault>()
}

/// Respuesta a una orden: `ok` 1 con `data`, 0 si la capacidad no estaba.
pub fn call_result<'local>(
    mut env: EnvUnowned<'local>,
    handle: jlong,
    id: jlong,
    ok: jint,
    data: JByteArray<'local>,
) -> JByteArray<'local> {
    env.with_env(|env| {
        let result = if ok == 1 {
            unbound_ui::CallResult::Ok(read_bytes(env, &data).unwrap_or_default())
        } else {
            unbound_ui::CallResult::Unavailable
        };
        with_window(env, handle, |w| w.call_result(id as u64, result))
    })
    .resolve::<LogErrorAndDefault>()
}

pub fn drain<'local>(mut env: EnvUnowned<'local>, handle: jlong) -> JByteArray<'local> {
    env.with_env(|env| with_window(env, handle, |w| w.drain()))
        .resolve::<LogErrorAndDefault>()
}

pub fn save<'local>(mut env: EnvUnowned<'local>, handle: jlong) -> JByteArray<'local> {
    env.with_env(|env| {
        let Some(e) = lookup(handle) else {
            return Ok(JByteArray::default());
        };
        let Ok(w) = e.try_borrow() else {
            return Ok(JByteArray::default());
        };
        let r = catch_unwind(AssertUnwindSafe(|| w.save())).unwrap_or(None);
        drop(w);
        to_bytes(env, r)
    })
    .resolve::<LogErrorAndDefault>()
}

pub fn layout<'local>(
    mut env: EnvUnowned<'local>,
    handle: jlong,
    root: jlong,
    min_w: jint,
    max_w: jint,
    min_h: jint,
    max_h: jint,
) -> JIntArray<'local> {
    env.with_env(|env| -> jni::errors::Result<JIntArray<'local>> {
        let Some(e) = lookup(handle) else {
            return Ok(JIntArray::default());
        };
        let Some(refs) = HOSTS.with(|m| m.borrow().get(&handle).cloned()) else {
            return Ok(JIntArray::default());
        };
        let (host, out) = &*refs;
        let Ok(mut w) = e.try_borrow_mut() else {
            return Ok(JIntArray::default());
        };
        let result = {
            let mut leaves = JavaLeaves {
                env,
                host: host.as_obj(),
                out,
            };
            catch_unwind(AssertUnwindSafe(|| {
                w.layout(root as u64, [min_w, max_w, min_h, max_h], &mut leaves)
            }))
            .unwrap_or_default()
        };
        drop(w);
        if result.is_empty() {
            return Ok(JIntArray::default());
        }
        let arr = JIntArray::new(env, result.len())?;
        arr.set_region(env, 0, &result)?;
        Ok(arr)
    })
    .resolve::<LogErrorAndDefault>()
}

/// Desplaza una lista perezosa en la siguiente colocación.
pub fn scroll(mut env: EnvUnowned<'_>, handle: jlong, node: jlong, delta: jfloat) {
    env.with_env(|_env| -> jni::errors::Result<()> {
        if let Some(e) = lookup(handle)
            && let Ok(mut w) = e.try_borrow_mut()
        {
            let _ = catch_unwind(AssertUnwindSafe(|| w.scroll(node as u64, delta)));
        }
        Ok(())
    })
    .resolve::<LogErrorAndDefault>()
}

/// Lleva una lista perezosa a un elemento en la siguiente colocación.
pub fn scroll_to_item(
    mut env: EnvUnowned<'_>,
    handle: jlong,
    node: jlong,
    index: jint,
    offset: jint,
) {
    env.with_env(|_env| -> jni::errors::Result<()> {
        if index >= 0
            && let Some(e) = lookup(handle)
            && let Ok(mut w) = e.try_borrow_mut()
        {
            let _ = catch_unwind(AssertUnwindSafe(|| {
                w.scroll_to_item(node as u64, index as usize, offset)
            }));
        }
        Ok(())
    })
    .resolve::<LogErrorAndDefault>()
}

/// Estado de una lista tras la última colocación: `[consumido, atrás (0/1),
/// adelante (0/1), primer índice, su desplazamiento, elementos, valor y
/// máximo de ScrollAxisRange, alto visible]`. Vacío si no es una lista.
pub fn list_info<'local>(
    mut env: EnvUnowned<'local>,
    handle: jlong,
    node: jlong,
) -> JFloatArray<'local> {
    env.with_env(|env| -> jni::errors::Result<JFloatArray<'local>> {
        let info = lookup(handle).and_then(|e| {
            let mut w = e.try_borrow_mut().ok()?;
            catch_unwind(AssertUnwindSafe(|| w.list_info(node as u64)))
                .ok()
                .flatten()
        });
        let Some(i) = info else {
            return Ok(JFloatArray::default());
        };
        let v = [
            i.consumed,
            i.can_scroll_backward as u8 as f32,
            i.can_scroll_forward as u8 as f32,
            i.first_visible_item_index as f32,
            i.first_visible_item_scroll_offset as f32,
            i.item_count as f32,
            i.scroll_value,
            i.scroll_max_value,
            i.viewport_length,
        ];
        let arr = JFloatArray::new(env, v.len())?;
        arr.set_region(env, 0, &v)?;
        Ok(arr)
    })
    .resolve::<LogErrorAndDefault>()
}

pub fn destroy(mut env: EnvUnowned<'_>, handle: jlong) {
    env.with_env(|_env| -> jni::errors::Result<()> {
        let e = WINDOWS.with(|m| m.borrow_mut().remove(&handle));
        HOSTS.with(|m| m.borrow_mut().remove(&handle));
        if let Some(e) = e
            && let Ok(mut w) = e.try_borrow_mut()
        {
            let _ = catch_unwind(AssertUnwindSafe(|| w.destroy()));
        }
        Ok(())
    })
    .resolve::<LogErrorAndDefault>()
}

/// Exporta las funciones JNI de `NativeUi` para la app `$app` (un tipo que
/// implementa [`unbound_ui::App`]). Una sola vez por biblioteca.
#[macro_export]
macro_rules! export_app {
    ($app:ty) => {
        #[unsafe(no_mangle)]
        pub extern "system" fn Java_com_neomambi_unbound_ui_NativeUi_create<'local>(
            env: $crate::jni::EnvUnowned<'local>,
            _class: $crate::jni::objects::JClass<'local>,
            host: $crate::jni::objects::JObject<'local>,
            saved: $crate::jni::objects::JByteArray<'local>,
            density: $crate::jni::sys::jfloat,
            font_scale: $crate::jni::sys::jfloat,
            rtl: $crate::jni::sys::jboolean,
            device: $crate::jni::objects::JByteArray<'local>,
            measure_out: $crate::jni::objects::JIntArray<'local>,
        ) -> $crate::jni::sys::jlong {
            $crate::glue::create::<$app>(
                env,
                host,
                saved,
                density,
                font_scale,
                rtl,
                device,
                measure_out,
            )
        }

        #[unsafe(no_mangle)]
        pub extern "system" fn Java_com_neomambi_unbound_ui_NativeUi_take<'local>(
            env: $crate::jni::EnvUnowned<'local>,
            _class: $crate::jni::objects::JClass<'local>,
            handle: $crate::jni::sys::jlong,
        ) -> $crate::jni::objects::JByteArray<'local> {
            $crate::glue::take(env, handle)
        }

        #[unsafe(no_mangle)]
        pub extern "system" fn Java_com_neomambi_unbound_ui_NativeUi_textChanged<'local>(
            env: $crate::jni::EnvUnowned<'local>,
            _class: $crate::jni::objects::JClass<'local>,
            handle: $crate::jni::sys::jlong,
            target: $crate::jni::sys::jlong,
            text: $crate::jni::objects::JByteArray<'local>,
        ) -> $crate::jni::objects::JByteArray<'local> {
            $crate::glue::text_changed(env, handle, target, text)
        }

        #[unsafe(no_mangle)]
        pub extern "system" fn Java_com_neomambi_unbound_ui_NativeUi_event<'local>(
            env: $crate::jni::EnvUnowned<'local>,
            _class: $crate::jni::objects::JClass<'local>,
            handle: $crate::jni::sys::jlong,
            target: $crate::jni::sys::jlong,
            kind: $crate::jni::sys::jint,
            value: $crate::jni::sys::jboolean,
        ) -> $crate::jni::objects::JByteArray<'local> {
            $crate::glue::event(env, handle, target, kind, value)
        }

        #[unsafe(no_mangle)]
        pub extern "system" fn Java_com_neomambi_unbound_ui_NativeUi_platform<'local>(
            env: $crate::jni::EnvUnowned<'local>,
            _class: $crate::jni::objects::JClass<'local>,
            handle: $crate::jni::sys::jlong,
            subscription: $crate::jni::sys::jlong,
            kind: $crate::jni::sys::jint,
            data: $crate::jni::objects::JByteArray<'local>,
        ) -> $crate::jni::objects::JByteArray<'local> {
            $crate::glue::platform(env, handle, subscription, kind, data)
        }

        #[unsafe(no_mangle)]
        pub extern "system" fn Java_com_neomambi_unbound_ui_NativeUi_callResult<'local>(
            env: $crate::jni::EnvUnowned<'local>,
            _class: $crate::jni::objects::JClass<'local>,
            handle: $crate::jni::sys::jlong,
            id: $crate::jni::sys::jlong,
            ok: $crate::jni::sys::jint,
            data: $crate::jni::objects::JByteArray<'local>,
        ) -> $crate::jni::objects::JByteArray<'local> {
            $crate::glue::call_result(env, handle, id, ok, data)
        }

        #[unsafe(no_mangle)]
        pub extern "system" fn Java_com_neomambi_unbound_ui_NativeUi_drain<'local>(
            env: $crate::jni::EnvUnowned<'local>,
            _class: $crate::jni::objects::JClass<'local>,
            handle: $crate::jni::sys::jlong,
        ) -> $crate::jni::objects::JByteArray<'local> {
            $crate::glue::drain(env, handle)
        }

        #[unsafe(no_mangle)]
        pub extern "system" fn Java_com_neomambi_unbound_ui_NativeUi_layout<'local>(
            env: $crate::jni::EnvUnowned<'local>,
            _class: $crate::jni::objects::JClass<'local>,
            handle: $crate::jni::sys::jlong,
            root: $crate::jni::sys::jlong,
            min_w: $crate::jni::sys::jint,
            max_w: $crate::jni::sys::jint,
            min_h: $crate::jni::sys::jint,
            max_h: $crate::jni::sys::jint,
        ) -> $crate::jni::objects::JIntArray<'local> {
            $crate::glue::layout(env, handle, root, min_w, max_w, min_h, max_h)
        }

        #[unsafe(no_mangle)]
        pub extern "system" fn Java_com_neomambi_unbound_ui_NativeUi_save<'local>(
            env: $crate::jni::EnvUnowned<'local>,
            _class: $crate::jni::objects::JClass<'local>,
            handle: $crate::jni::sys::jlong,
        ) -> $crate::jni::objects::JByteArray<'local> {
            $crate::glue::save(env, handle)
        }

        #[unsafe(no_mangle)]
        pub extern "system" fn Java_com_neomambi_unbound_ui_NativeUi_scroll<'local>(
            env: $crate::jni::EnvUnowned<'local>,
            _class: $crate::jni::objects::JClass<'local>,
            handle: $crate::jni::sys::jlong,
            node: $crate::jni::sys::jlong,
            delta: $crate::jni::sys::jfloat,
        ) {
            $crate::glue::scroll(env, handle, node, delta)
        }

        #[unsafe(no_mangle)]
        pub extern "system" fn Java_com_neomambi_unbound_ui_NativeUi_scrollToItem<'local>(
            env: $crate::jni::EnvUnowned<'local>,
            _class: $crate::jni::objects::JClass<'local>,
            handle: $crate::jni::sys::jlong,
            node: $crate::jni::sys::jlong,
            index: $crate::jni::sys::jint,
            offset: $crate::jni::sys::jint,
        ) {
            $crate::glue::scroll_to_item(env, handle, node, index, offset)
        }

        #[unsafe(no_mangle)]
        pub extern "system" fn Java_com_neomambi_unbound_ui_NativeUi_listInfo<'local>(
            env: $crate::jni::EnvUnowned<'local>,
            _class: $crate::jni::objects::JClass<'local>,
            handle: $crate::jni::sys::jlong,
            node: $crate::jni::sys::jlong,
        ) -> $crate::jni::objects::JFloatArray<'local> {
            $crate::glue::list_info(env, handle, node)
        }

        #[unsafe(no_mangle)]
        pub extern "system" fn Java_com_neomambi_unbound_ui_NativeUi_destroy<'local>(
            env: $crate::jni::EnvUnowned<'local>,
            _class: $crate::jni::objects::JClass<'local>,
            handle: $crate::jni::sys::jlong,
        ) {
            $crate::glue::destroy(env, handle)
        }
    };
}

#[cfg(test)]
mod env_tests {
    use super::decode_env;

    #[test]
    fn decodes_the_java_encoding_and_tolerates_garbage() {
        let mut b = vec![1, 1];
        b.extend_from_slice(&11u32.to_le_bytes());
        b.extend_from_slice(b"/data/files");
        b.extend_from_slice(&5u32.to_le_bytes());
        b.extend_from_slice(b"es-ES");
        let e = decode_env(&b, 1.3);
        assert!(e.system_dark);
        assert_eq!(
            e.files_dir.as_deref(),
            Some(std::path::Path::new("/data/files"))
        );
        assert_eq!(e.locale, "es-ES");
        assert_eq!(e.system_font_scale, 1.3);
        assert_eq!(e.sdk_int, 0, "sin nivel de API");
        let mut with_api = b.clone();
        with_api.extend_from_slice(&35u32.to_le_bytes());
        assert_eq!(decode_env(&with_api, 1.0).sdk_int, 35);
        let e = decode_env(&[9, 9, 9], 1.0);
        assert_eq!(e.files_dir, None);
        assert!(!e.system_dark);
        let e = decode_env(&b[..8], 1.0);
        assert_eq!(e.files_dir, None, "cadena truncada");
    }
}
