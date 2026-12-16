// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
//! Frontera JNI de la salida por la malla
//! (`com.neomambi.unbound.meshcore.NativeEgress`, [`crate::egress::driver`]).
//!
//! El conductor tiene sus propios hilos: las llamadas a `NativeEgress.Host`
//! (enviar una trama, pedir al túnel que conecte con un relé) llegan desde ellos,
//! enlazados a la JVM para cada llamada. Una excepción Java en el anfitrión se
//! limpia y cuenta como fallo de esa trama o de esa conexión. Mismas invariantes
//! que el módulo padre en lo demás.

use super::{Fault, callback, entry, node, opt_bytes, opt_string};
use crate::crypto::OsRandom;
use crate::egress::driver::{Driver, Host};
use crate::egress::{Egress, Share, code};
use crate::util::SystemClock;
use jni::objects::{JByteArray, JClass, JObject, JString, JValue};
use jni::refs::Global;
use jni::sys::{jboolean, jint, jlong};
use jni::{Env, EnvUnowned, JavaVM, jni_sig, jni_str};
use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::os::fd::{IntoRawFd, OwnedFd};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

fn drivers() -> &'static Mutex<HashMap<i64, Arc<Driver>>> {
    static DRIVERS: OnceLock<Mutex<HashMap<i64, Arc<Driver>>>> = OnceLock::new();
    DRIVERS.get_or_init(|| Mutex::new(HashMap::new()))
}

static NEXT: AtomicI64 = AtomicI64::new(1);

fn driver(h: i64) -> Result<Arc<Driver>, Fault> {
    drivers()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&h)
        .cloned()
        .ok_or(Fault::EgressClosed)
}

/// `NativeEgress.Host` de Java.
struct JavaHost {
    vm: JavaVM,
    obj: Global<JObject<'static>>,
}

impl Host for JavaHost {
    fn send(&self, link: &str, frame: Vec<u8>) {
        let _ = catch_unwind(AssertUnwindSafe(|| {
            callback(&self.vm, |env| {
                let l = env.new_string(link)?;
                let f = env.byte_array_from_slice(&frame)?;
                env.call_method(
                    self.obj.as_obj(),
                    jni_str!("send"),
                    jni_sig!("(Ljava/lang/String;[B)V"),
                    &[JValue::Object(&l), JValue::Object(&f)],
                )?;
                Ok(())
            })
        }));
    }

    fn relay(&self, fd: OwnedFd, target: SocketAddr) -> u8 {
        let r = catch_unwind(AssertUnwindSafe(|| {
            callback(&self.vm, |env| {
                let ip = env.new_string(target.ip().to_string())?;
                // Desde aquí el descriptor es de Java (ParcelFileDescriptor.adoptFd).
                let raw = fd.into_raw_fd();
                env.call_method(
                    self.obj.as_obj(),
                    jni_str!("relay"),
                    jni_sig!("(ILjava/lang/String;I)I"),
                    &[
                        JValue::Int(raw),
                        JValue::Object(&ip),
                        JValue::Int(i32::from(target.port())),
                    ],
                )?
                .i()
            })
        }));
        match r {
            Ok(Ok(c)) => u8::try_from(c).unwrap_or(code::UNREACHABLE),
            _ => code::UNREACHABLE,
        }
    }
}

fn link_name(env: &mut Env, link: &JString) -> Result<String, Fault> {
    opt_string(env, link)?.ok_or_else(|| Fault::Io(std::io::Error::other("enlace nulo")))
}

export!(
    Java_com_neomambi_unbound_meshcore_NativeEgress_nOpen(
        node_handle: jlong,
        host: JObject<'l>,
    ) -> jlong,
    |env| {
        let node = node(node_handle)?;
        let identity = node.noise_key_pair()?;
        // Sin retener el nodo: cerrado, ya no hay contactos.
        let weak = Arc::downgrade(&node);
        let peers = move || {
            weak.upgrade()
                .and_then(|n| n.verified_noise_keys().ok())
                .unwrap_or_default()
        };
        let host = Arc::new(JavaHost {
            vm: env.get_java_vm()?,
            obj: env.new_global_ref(&host)?,
        });
        let egress = Egress::new(identity, Arc::new(OsRandom), Box::new(peers));
        let d = Arc::new(Driver::new(egress, host, Arc::new(SystemClock)));
        let h = NEXT.fetch_add(1, Ordering::SeqCst);
        drivers()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(h, d);
        Ok(h)
    }
);

export!(
    Java_com_neomambi_unbound_meshcore_NativeEgress_nClose(h: jlong) -> (),
    |_env| {
        let removed = drivers()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&h);
        if let Some(d) = removed {
            d.shutdown();
        }
        Ok(())
    }
);

export!(
    Java_com_neomambi_unbound_meshcore_NativeEgress_nLinkUp(
        h: jlong,
        link: JString<'l>,
        max_frame: jint,
    ) -> jboolean,
    |env| {
        let d = driver(h)?;
        let link = link_name(env, &link)?;
        Ok(d.link_up(&link, usize::try_from(max_frame).unwrap_or(0)))
    }
);

export!(
    Java_com_neomambi_unbound_meshcore_NativeEgress_nLinkDown(h: jlong, link: JString<'l>) -> (),
    |env| {
        let d = driver(h)?;
        let link = link_name(env, &link)?;
        d.link_down(&link);
        Ok(())
    }
);

export!(
    Java_com_neomambi_unbound_meshcore_NativeEgress_nOnFrame(
        h: jlong,
        link: JString<'l>,
        frame: JByteArray<'l>,
    ) -> jboolean,
    |env| {
        let frame = opt_bytes(env, &frame)?.unwrap_or_default();
        if !crate::egress::is_egress_frame(&frame) {
            return Ok(false);
        }
        let d = driver(h)?;
        let link = link_name(env, &link)?;
        Ok(d.on_frame(&link, &frame))
    }
);

export!(
    Java_com_neomambi_unbound_meshcore_NativeEgress_nSetShare(
        h: jlong,
        enabled: jboolean,
        quota_bytes: jlong,
        expires_at: jlong,
    ) -> (),
    |_env| {
        driver(h)?.set_share(Share {
            enabled,
            quota_bytes: u64::try_from(quota_bytes).unwrap_or(0),
            expires_at,
        });
        Ok(())
    }
);

export!(
    Java_com_neomambi_unbound_meshcore_NativeEgress_nConnect(
        h: jlong,
        ip: JString<'l>,
        port: jint,
    ) -> jint,
    |env| {
        let d = driver(h)?;
        let ip = opt_string(env, &ip)?.and_then(|s| s.parse::<IpAddr>().ok());
        let port = u16::try_from(port).ok().filter(|p| *p != 0);
        let (Some(ip), Some(port)) = (ip, port) else {
            return Ok(-i32::from(code::PROTOCOL));
        };
        Ok(match d.open(SocketAddr::new(ip, port)) {
            Ok(fd) => fd.into_raw_fd(),
            Err(c) => -i32::from(c),
        })
    }
);

export!(
    Java_com_neomambi_unbound_meshcore_NativeEgress_nStats(h: jlong) -> JString<'l>,
    |env| {
        let s = driver(h)?.stats_json();
        Ok(JString::from_str(env, s)?)
    }
);
