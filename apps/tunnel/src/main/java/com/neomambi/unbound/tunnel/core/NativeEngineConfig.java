package com.neomambi.unbound.tunnel.core;

import java.util.List;

/**
 * {@link EngineConfig} en Rust (net/config, {@code engine_config}): el mismo
 * texto JSON, octeto a octeto, con las mismas claves en el mismo orden.
 */
public final class NativeEngineConfig {

    private NativeEngineConfig() {}

    public static String tor(long generation, String stateDir, String cacheDir,
                             List<String> bridges, boolean useBridges) {
        return tor(generation, stateDir, cacheDir, bridges, useBridges, false);
    }

    public static String tor(long generation, String stateDir, String cacheDir,
                             List<String> bridges, boolean useBridges, boolean lowMemory) {
        return NativeCore.engineConfigTor(generation, stateDir, cacheDir, array(bridges), useBridges, lowMemory);
    }

    public static String vpn(long generation, ConfigBundle.WireGuardProvider p, String privateKeyB64,
                             String stateDir, String cacheDir) {
        if (p == null) {
            return NativeCore.engineConfigVpn(generation, false, null, null, null, null, null, null, 0,
                    privateKeyB64, stateDir, cacheDir);
        }
        return NativeCore.engineConfigVpn(generation, true, p.publicKey, p.presharedKey, p.endpoint,
                array(p.addresses), array(p.dns), array(p.allowedIps), p.persistentKeepalive,
                privateKeyB64, stateDir, cacheDir);
    }

    private static String[] array(List<String> list) {
        return list == null ? null : list.toArray(new String[0]);
    }
}
