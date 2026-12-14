//! Configuración JSON del motor nativo: puerto de `core/EngineConfig.java`.
//!
//! El texto sale igual que en la JVM, octeto a octeto: mismas claves, mismos
//! tipos y el orden de iteración del `HashMap` de `JSONObject` (ver
//! [`crate::json`]). Las direcciones de la interfaz son internas y fijas en
//! todos los modos; en modo VPN el motor las traduce a las que asigna el
//! proveedor WireGuard.
//!
//! Los `Option` reproducen los `null` que Java admite: `put(clave, null)`
//! omite la clave, un elemento `null` de una lista se escribe como `null` y
//! una lista `null` queda vacía (`new JSONArray((Collection) null)`).

use unbound_policy::jlang::{utf16, JavaString};

use crate::jnum::JNumber;
use crate::json::{JsonArray, JsonObject, Value};

/// `EngineConfig.TUN_IPV4`.
pub const TUN_IPV4: &str = "10.111.0.2";
/// `EngineConfig.TUN_IPV6`.
pub const TUN_IPV6: &str = "fd75:6e62:6f75::2";
/// `EngineConfig.TUN_DNS_V4`.
pub const TUN_DNS_V4: &str = "10.111.0.53";
/// `EngineConfig.TUN_DNS_V6`.
pub const TUN_DNS_V6: &str = "fd75:6e62:6f75::53";
/// MTU único de la interfaz en todos los modos (`EngineConfig.TUN_MTU`).
pub const TUN_MTU: i32 = 1280;
/// `EngineConfig.TOR_VERIFY_TARGET`.
pub const TOR_VERIFY_TARGET: &str = "check.torproject.org:443";
/// `EngineConfig.VPN_VERIFY_NAME`.
pub const VPN_VERIFY_NAME: &str = "example.com";

/// Lista de cadenas que en Java puede ser `null` o tener elementos `null`.
pub type JavaList = Option<Vec<Option<JavaString>>>;

/// Lo que `EngineConfig.vpn` lee del `WireGuardProvider`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VpnPeer {
    /// `publicKey`.
    pub public_key: Option<JavaString>,
    /// `presharedKey`.
    pub preshared_key: Option<JavaString>,
    /// `endpoint`.
    pub endpoint: Option<JavaString>,
    /// `addresses`.
    pub addresses: JavaList,
    /// `dns`.
    pub dns: JavaList,
    /// `allowedIps`.
    pub allowed_ips: JavaList,
    /// `persistentKeepalive`.
    pub persistent_keepalive: i32,
}

fn s(v: &str) -> Option<Value> {
    Some(Value::Str(utf16(v)))
}

fn opt_str(v: Option<&[u16]>) -> Option<Value> {
    v.map(|v| Value::Str(v.to_vec()))
}

/// `new JSONArray(collection)`: `null` → lista vacía; elemento `null` → `NULL`.
fn array(list: &JavaList) -> Value {
    Value::Array(JsonArray(
        list.iter()
            .flatten()
            .map(|e| e.as_ref().map_or(Value::Null, |e| Value::Str(e.clone())))
            .collect(),
    ))
}

fn base(generation: i64, mode: &str) -> JsonObject {
    let mut o = JsonObject::new();
    o.put("generation", Some(Value::Num(JNumber::Long(generation))));
    o.put("mode", s(mode));
    o.put("mtu", Some(Value::Num(JNumber::Int(TUN_MTU))));
    let mut tun = JsonObject::new();
    tun.put("ipv4", s(TUN_IPV4));
    tun.put("ipv6", s(TUN_IPV6));
    tun.put("dns_v4", s(TUN_DNS_V4));
    tun.put("dns_v6", s(TUN_DNS_V6));
    o.put("tun", Some(Value::Object(tun)));
    o
}

/// `EngineConfig.tor(generation, stateDir, cacheDir, bridges, useBridges, lowMemory)`.
/// `None` equivale al `null` de Java (`toString()` que falla).
pub fn tor(
    generation: i64,
    state_dir: Option<&[u16]>,
    cache_dir: Option<&[u16]>,
    bridges: Option<&[Option<JavaString>]>,
    use_bridges: bool,
    low_memory: bool,
) -> Option<JavaString> {
    let mut o = base(generation, "TOR");
    o.put("low_memory", Some(Value::Bool(low_memory)));
    o.put("state_dir", opt_str(state_dir));
    o.put("cache_dir", opt_str(cache_dir));
    let mut tor = JsonObject::new();
    // JSONArray.put(Object) admite null y lo escribe como null.
    let b: Vec<Value> = match bridges {
        Some(list) if use_bridges => list
            .iter()
            .map(|e| e.as_ref().map_or(Value::Null, |e| Value::Str(e.clone())))
            .collect(),
        _ => Vec::new(),
    };
    tor.put("bridges", Some(Value::Array(JsonArray(b))));
    tor.put("isolate_by_uid", Some(Value::Bool(true)));
    tor.put("verify_target", s(TOR_VERIFY_TARGET));
    o.put("tor", Some(Value::Object(tor)));
    o.to_java_string().ok()
}

/// `EngineConfig.vpn(generation, provider, privateKeyB64, stateDir, cacheDir)`.
pub fn vpn(
    generation: i64,
    peer: Option<&VpnPeer>,
    private_key: Option<&[u16]>,
    state_dir: Option<&[u16]>,
    cache_dir: Option<&[u16]>,
) -> Option<JavaString> {
    let (p, private_key) = (peer?, private_key?);
    let mut o = base(generation, "VPN");
    o.put("state_dir", opt_str(state_dir));
    o.put("cache_dir", opt_str(cache_dir));
    let mut wg = JsonObject::new();
    wg.put("private_key", opt_str(Some(private_key)));
    wg.put("addresses", Some(array(&p.addresses)));
    wg.put("dns", Some(array(&p.dns)));
    let mut peer = JsonObject::new();
    peer.put("public_key", opt_str(p.public_key.as_deref()));
    peer.put(
        "preshared_key",
        Some(
            p.preshared_key
                .as_ref()
                .map_or(Value::Null, |k| Value::Str(k.clone())),
        ),
    );
    peer.put("endpoint", opt_str(p.endpoint.as_deref()));
    peer.put("allowed_ips", Some(array(&p.allowed_ips)));
    peer.put(
        "persistent_keepalive",
        Some(Value::Num(JNumber::Int(p.persistent_keepalive))),
    );
    wg.put(
        "peers",
        Some(Value::Array(JsonArray(vec![Value::Object(peer)]))),
    );
    wg.put("verify_dns_name", s(VPN_VERIFY_NAME));
    o.put("wireguard", Some(Value::Object(wg)));
    o.to_java_string().ok()
}

#[cfg(test)]
mod tests {
    //! Casos de `EngineConfigTest.java` y el texto exacto de la JVM.
    use super::*;
    use unbound_policy::jlang::lossy;

    fn tor_text(gen: i64, bridges: &[&str], use_bridges: bool, low_memory: bool) -> String {
        let b: Vec<Option<JavaString>> = bridges.iter().map(|x| Some(utf16(x))).collect();
        lossy(
            &tor(
                gen,
                Some(&utf16("/s")),
                Some(&utf16("/c")),
                Some(&b),
                use_bridges,
                low_memory,
            )
            .unwrap(),
        )
    }

    fn parsed(text: &str) -> JsonObject {
        JsonObject::parse(&utf16(text)).unwrap()
    }

    #[test]
    fn tor_uses_internal_addresses_and_fixed_mtu() {
        let o = parsed(&tor_text(7, &[], false, false));
        assert_eq!(o.get_long("generation"), Ok(7));
        assert_eq!(o.get_string("mode").unwrap(), utf16("TOR").as_slice());
        assert_eq!(o.opt_int("mtu", 0), TUN_MTU);
        assert_eq!(
            o.opt_object("tun").unwrap().get_string("ipv4").unwrap(),
            utf16(TUN_IPV4).as_slice()
        );
        let t = o.opt_object("tor").unwrap();
        assert_eq!(t.opt("isolate_by_uid"), Some(&Value::Bool(true)));
        assert_eq!(t.get_array("bridges").unwrap().len(), 0);
    }

    #[test]
    fn low_memory_flag_reaches_engine() {
        assert_eq!(
            parsed(&tor_text(1, &[], false, false)).opt("low_memory"),
            Some(&Value::Bool(false))
        );
        assert_eq!(
            parsed(&tor_text(1, &[], false, true)).opt("low_memory"),
            Some(&Value::Bool(true))
        );
    }

    #[test]
    fn bridges_only_when_enabled() {
        let b = ["192.0.2.3:443 4352E58420E68F5E40BF7C74FADDCCD9D1349413"];
        let count = |t: String| {
            parsed(&t)
                .opt_object("tor")
                .unwrap()
                .get_array("bridges")
                .unwrap()
                .len()
        };
        assert_eq!(count(tor_text(1, &b, false, false)), 0);
        assert_eq!(count(tor_text(1, &b, true, false)), 1);
    }

    #[test]
    fn exact_text_matches_the_jvm() {
        // EngineConfig.tor(7, "/s", "/c", List.of("a</b"), true) en la JVM.
        assert_eq!(
            tor_text(7, &["a</b"], true, false),
            concat!(
                r#"{"generation":7,"mode":"TOR","cache_dir":"/c","tor":{"verify_target":"check.torproject.org:443","#,
                r#""bridges":["a<\/b"],"isolate_by_uid":true},"low_memory":false,"#,
                r#""tun":{"ipv4":"10.111.0.2","ipv6":"fd75:6e62:6f75::2","dns_v4":"10.111.0.53","#,
                r#""dns_v6":"fd75:6e62:6f75::53"},"mtu":1280,"state_dir":"/s"}"#
            )
        );
    }

    #[test]
    fn vpn_requires_provider_and_key() {
        let p = VpnPeer::default();
        assert!(vpn(1, None, Some(&utf16("k")), None, None).is_none());
        assert!(vpn(1, Some(&p), None, None, None).is_none());
        let t = lossy(&vpn(1, Some(&p), Some(&utf16("k")), None, None).unwrap());
        assert!(!t.contains("state_dir"));
        assert!(t.contains(r#""preshared_key":null"#));
        assert!(!t.contains("public_key"));
    }
}
