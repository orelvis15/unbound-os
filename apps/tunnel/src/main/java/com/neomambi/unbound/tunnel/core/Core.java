package com.neomambi.unbound.tunnel.core;

import com.neomambi.unbound.common.TunnelStatus;

import java.net.InetAddress;
import java.security.PublicKey;
import java.util.List;
import java.util.Map;
import java.util.function.DoubleSupplier;

/**
 * Punto único de elección entre la lógica de control en Java (el oráculo) y
 * la misma lógica en Rust por JNI (docs/RUST-NATIVO.md).
 *
 * <p>{@link #USE_NATIVE} está en {@code false} hasta que la prueba de extremo
 * a extremo en el emulador confirme la versión Rust. Si se activa y la
 * biblioteca no carga, se usa Java: el motor (la misma biblioteca) tampoco
 * arrancaría y el túnel seguiría bloqueado.
 */
public final class Core {

    /** Interruptor: false = Java, true = Rust (libunboundnet); {@code -Punbound.nativeCore=true}. */
    public static final boolean USE_NATIVE = com.neomambi.unbound.tunnel.BuildConfig.NATIVE_CORE;

    private Core() {}

    /** Se está usando la versión Rust. */
    public static boolean nativeActive() {
        return USE_NATIVE && NativeCore.available();
    }

    public static TunnelControl newController(TunnelController.Env env, DoubleSupplier random) {
        return nativeActive()
                ? new NativeTunnelController(env, random)
                : new TunnelController(env, new Backoff(random));
    }

    public static ConfigBundle verifyBundle(byte[] raw, Map<String, PublicKey> trusted, long nowSeconds)
            throws ConfigBundle.BundleException {
        return nativeActive()
                ? NativeConfigBundle.verify(raw, trusted, nowSeconds)
                : ConfigBundle.verify(raw, trusted, nowSeconds);
    }

    public static Map<String, PublicKey> parseTrustedKeys(String[] entries) {
        return nativeActive()
                ? NativeConfigBundle.parseTrustedKeys(entries)
                : ConfigBundle.parseTrustedKeys(entries);
    }

    public static String torConfig(long generation, String stateDir, String cacheDir,
                                   List<String> bridges, boolean useBridges, boolean lowMemory,
                                   TunAddresses tun) {
        return nativeActive()
                ? NativeEngineConfig.tor(generation, stateDir, cacheDir, bridges, useBridges, lowMemory, tun)
                : EngineConfig.tor(generation, stateDir, cacheDir, bridges, useBridges, lowMemory, tun);
    }

    public static String vpnConfig(long generation, ConfigBundle.WireGuardProvider p, String privateKeyB64,
                                   String stateDir, String cacheDir, TunAddresses tun) {
        return nativeActive()
                ? NativeEngineConfig.vpn(generation, p, privateKeyB64, stateDir, cacheDir, tun)
                : EngineConfig.vpn(generation, p, privateKeyB64, stateDir, cacheDir, tun);
    }

    public static int procNetLookup(int ipProtocol, InetAddress local, int localPort,
                                    InetAddress remote, int remotePort) {
        return nativeActive()
                ? NativeProcNetOwner.lookup(ipProtocol, local, localPort, remote, remotePort)
                : ProcNetOwner.lookup(ipProtocol, local, localPort, remote, remotePort);
    }

    /** Reglas de los servicios Android del túnel. */
    public static ServiceRuleSet rules() {
        return nativeActive() ? NativeServiceRules.RUST : ServiceRules.JAVA;
    }

    /** Direcciones internas nuevas al azar (las reglas, en {@link #rules()}). */
    public static TunAddresses tunAddresses(java.util.Random random) {
        byte[] seed = new byte[TunAddresses.SEED_BYTES];
        random.nextBytes(seed);
        return rules().tunAddresses(seed);
    }

    public static String describeWithLastFailure(int state, String cause, String lastFailure) {
        return nativeActive()
                ? NativeCauseText.describeWithLastFailure(state, cause, lastFailure)
                : TunnelStatus.describeWithLastFailure(state, cause, lastFailure);
    }
}
