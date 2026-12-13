package com.neomambi.unbound.tunnel.core;

import java.util.List;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

/**
 * Construye la configuración JSON del motor nativo (net/engine/README.md).
 * Las direcciones de la interfaz son internas y fijas en todos los modos; en
 * modo VPN el motor las traduce a las que asigna el proveedor WireGuard.
 */
public final class EngineConfig {

    public static final String TUN_IPV4 = "10.111.0.2";
    public static final String TUN_IPV6 = "fd75:6e62:6f75::2";
    public static final String TUN_DNS_V4 = "10.111.0.53";
    public static final String TUN_DNS_V6 = "fd75:6e62:6f75::53";
    /**
     * MTU único de la interfaz en todos los modos. 1280 es el mínimo de IPv6 y
     * deja margen para la cabecera WireGuard (80 B) en redes con MTU reducido.
     */
    public static final int TUN_MTU = 1280;
    public static final String TOR_VERIFY_TARGET = "check.torproject.org:443";
    public static final String VPN_VERIFY_NAME = "example.com";

    private EngineConfig() {}

    public static String tor(long generation, String stateDir, String cacheDir,
                             List<String> bridges, boolean useBridges) {
        return tor(generation, stateDir, cacheDir, bridges, useBridges, false);
    }

    /**
     * @param lowMemory perfil de poca memoria (2–3 GB): el motor limita la
     *                  memoria de Arti y los flujos simultáneos.
     */
    public static String tor(long generation, String stateDir, String cacheDir,
                             List<String> bridges, boolean useBridges, boolean lowMemory) {
        try {
            JSONObject o = base(generation, "TOR", TUN_MTU);
            o.put("low_memory", lowMemory);
            o.put("state_dir", stateDir);
            o.put("cache_dir", cacheDir);
            JSONObject tor = new JSONObject();
            JSONArray b = new JSONArray();
            if (useBridges && bridges != null) {
                for (String line : bridges) {
                    b.put(line);
                }
            }
            tor.put("bridges", b);
            tor.put("isolate_by_uid", true);
            tor.put("verify_target", TOR_VERIFY_TARGET);
            o.put("tor", tor);
            return o.toString();
        } catch (JSONException e) {
            return null;
        }
    }

    public static String vpn(long generation, ConfigBundle.WireGuardProvider p, String privateKeyB64,
                             String stateDir, String cacheDir) {
        if (p == null || privateKeyB64 == null) {
            return null;
        }
        try {
            JSONObject o = base(generation, "VPN", TUN_MTU);
            o.put("state_dir", stateDir);
            o.put("cache_dir", cacheDir);
            JSONObject wg = new JSONObject();
            wg.put("private_key", privateKeyB64);
            wg.put("addresses", new JSONArray(p.addresses));
            wg.put("dns", new JSONArray(p.dns));
            JSONObject peer = new JSONObject();
            peer.put("public_key", p.publicKey);
            peer.put("preshared_key", p.presharedKey == null ? JSONObject.NULL : p.presharedKey);
            peer.put("endpoint", p.endpoint);
            peer.put("allowed_ips", new JSONArray(p.allowedIps));
            peer.put("persistent_keepalive", p.persistentKeepalive);
            wg.put("peers", new JSONArray().put(peer));
            wg.put("verify_dns_name", VPN_VERIFY_NAME);
            o.put("wireguard", wg);
            return o.toString();
        } catch (JSONException e) {
            return null;
        }
    }

    private static JSONObject base(long generation, String mode, int mtu) throws JSONException {
        JSONObject o = new JSONObject();
        o.put("generation", generation);
        o.put("mode", mode);
        o.put("mtu", mtu);
        JSONObject tun = new JSONObject();
        tun.put("ipv4", TUN_IPV4);
        tun.put("ipv6", TUN_IPV6);
        tun.put("dns_v4", TUN_DNS_V4);
        tun.put("dns_v6", TUN_DNS_V6);
        o.put("tun", tun);
        return o;
    }
}
