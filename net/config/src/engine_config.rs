//! Configuración JSON del motor nativo: puerto de `core/EngineConfig.java`.
//!
//! El texto sale igual que en la JVM, octeto a octeto: mismas claves, mismos
//! tipos y el orden de iteración del `HashMap` de `JSONObject` (ver
//! [`crate::json`]). Las direcciones de la interfaz son internas
//! ([`TunAddrs`], al azar en cada proceso del túnel); en modo VPN el motor las
//! traduce a las que asigna el proveedor WireGuard.
//!
//! Los `Option` reproducen los `null` que Java admite: `put(clave, null)`
//! omite la clave, un elemento `null` de una lista se escribe como `null` y
//! una lista `null` queda vacía (`new JSONArray((Collection) null)`).

use unbound_policy::jlang::{utf16, JavaString};

use crate::jnum::JNumber;
use crate::json::{JsonArray, JsonObject, Value};

/// `EngineConfig.TUN_IPV4`: dirección de referencia ([`TunAddrs::fixed`]).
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

/// `TunAddresses`: direcciones internas de la interfaz. `None` es el `null`
/// de Java, que omite la clave en el JSON.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TunAddrs {
    /// `ipv4`.
    pub ipv4: Option<JavaString>,
    /// `ipv6`.
    pub ipv6: Option<JavaString>,
    /// `dnsV4`.
    pub dns_v4: Option<JavaString>,
    /// `dnsV6`.
    pub dns_v6: Option<JavaString>,
}

impl TunAddrs {
    /// `TunAddresses.FIXED`: las de referencia.
    pub fn fixed() -> TunAddrs {
        TunAddrs {
            ipv4: Some(utf16(TUN_IPV4)),
            ipv6: Some(utf16(TUN_IPV6)),
            dns_v4: Some(utf16(TUN_DNS_V4)),
            dns_v6: Some(utf16(TUN_DNS_V6)),
        }
    }
}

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

fn base(generation: i64, mode: &str, t: &TunAddrs) -> JsonObject {
    let mut o = JsonObject::new();
    o.put("generation", Some(Value::Num(JNumber::Long(generation))));
    o.put("mode", s(mode));
    o.put("mtu", Some(Value::Num(JNumber::Int(TUN_MTU))));
    let mut tun = JsonObject::new();
    tun.put("ipv4", opt_str(t.ipv4.as_deref()));
    tun.put("ipv6", opt_str(t.ipv6.as_deref()));
    tun.put("dns_v4", opt_str(t.dns_v4.as_deref()));
    tun.put("dns_v6", opt_str(t.dns_v6.as_deref()));
    o.put("tun", Some(Value::Object(tun)));
    o
}

/// `EngineConfig.tor(generation, stateDir, cacheDir, bridges, useBridges, lowMemory, tun,
/// meshEgress)`. `None` equivale al `null` de Java (`toString()` que falla).
#[allow(clippy::too_many_arguments)]
pub fn tor(
    generation: i64,
    state_dir: Option<&[u16]>,
    cache_dir: Option<&[u16]>,
    bridges: Option<&[Option<JavaString>]>,
    use_bridges: bool,
    low_memory: bool,
    tun: &TunAddrs,
    mesh_egress: bool,
) -> Option<JavaString> {
    let mut o = base(generation, "TOR", tun);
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
    if mesh_egress {
        // Sin red propia: Tor sale por un contacto de la malla (docs/SALIDA-MALLA.md).
        tor.put("egress", s("mesh"));
    }
    tor.put("verify_target", s(TOR_VERIFY_TARGET));
    o.put("tor", Some(Value::Object(tor)));
    o.to_java_string().ok()
}

/// `EngineConfig.vpn(generation, provider, privateKeyB64, stateDir, cacheDir, tun)`.
pub fn vpn(
    generation: i64,
    peer: Option<&VpnPeer>,
    private_key: Option<&[u16]>,
    state_dir: Option<&[u16]>,
    cache_dir: Option<&[u16]>,
    tun: &TunAddrs,
) -> Option<JavaString> {
    let (p, private_key) = (peer?, private_key?);
    let mut o = base(generation, "VPN", tun);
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
                &TunAddrs::fixed(),
                false,
            )
            .unwrap(),
        )
    }

    fn parsed(text: &str) -> JsonObject {
        JsonObject::parse(&utf16(text)).unwrap()
    }

    #[test]
    fn mesh_egress_is_written_only_when_asked() {
        let t = TunAddrs::fixed();
        let plain = lossy(&tor(1, None, None, None, false, false, &t, false).unwrap());
        let mesh = lossy(&tor(1, None, None, None, false, false, &t, true).unwrap());
        assert!(!plain.contains("egress"));
        // El orden de las claves es el del HashMap de Java: solo se mira el contenido.
        assert_eq!(1, mesh.matches(r#""egress":"mesh""#).count());
        let without = mesh
            .replace(r#","egress":"mesh""#, "")
            .replace(r#""egress":"mesh","#, "");
        assert_eq!(plain, without);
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
    fn other_addresses_reach_the_engine_and_null_ones_are_omitted() {
        let t = TunAddrs {
            ipv4: Some(utf16("10.200.7.2")),
            ipv6: Some(utf16("fd3a:9c:e1f0::2")),
            dns_v4: Some(utf16("10.200.7.53")),
            dns_v6: None,
        };
        let text = lossy(&tor(1, None, None, None, false, false, &t, false).unwrap());
        assert!(text.contains(
            r#""tun":{"ipv4":"10.200.7.2","ipv6":"fd3a:9c:e1f0::2","dns_v4":"10.200.7.53"}"#
        ));
    }

    #[test]
    fn vpn_requires_provider_and_key() {
        let p = VpnPeer::default();
        let f = TunAddrs::fixed();
        assert!(vpn(1, None, Some(&utf16("k")), None, None, &f).is_none());
        assert!(vpn(1, Some(&p), None, None, None, &f).is_none());
        let t = lossy(&vpn(1, Some(&p), Some(&utf16("k")), None, None, &f).unwrap());
        assert!(!t.contains("state_dir"));
        assert!(t.contains(r#""preshared_key":null"#));
        assert!(!t.contains("public_key"));
    }
}
