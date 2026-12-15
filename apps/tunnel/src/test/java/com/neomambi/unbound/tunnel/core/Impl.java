package com.neomambi.unbound.tunnel.core;

import com.neomambi.unbound.common.TunnelStatus;

import java.io.BufferedReader;
import java.io.IOException;
import java.io.StringReader;
import java.io.UncheckedIOException;
import java.net.InetAddress;
import java.security.PublicKey;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.function.DoubleSupplier;

import org.junit.Assume;

/**
 * Las dos implementaciones de la lógica de control: Java (el oráculo) y Rust
 * por JNI. Las pruebas de core/ se parametrizan con {@link #both()} y usan
 * solo estos métodos, así que cada caso corre igual contra las dos.
 */
enum Impl {
    JAVA {
        @Override TunnelControl controller(TunnelController.Env env, DoubleSupplier random) {
            return new TunnelController(env, new Backoff(random));
        }
        @Override RetryDelay backoff(DoubleSupplier random) {
            return new Backoff(random);
        }
        @Override String tor(long g, String s, String c, List<String> b, boolean use, boolean low) {
            return EngineConfig.tor(g, s, c, b, use, low);
        }
        @Override String vpn(long g, ConfigBundle.WireGuardProvider p, String k, String s, String c) {
            return EngineConfig.vpn(g, p, k, s, c);
        }
        @Override ConfigBundle verify(byte[] raw, Map<String, PublicKey> trusted, long now)
                throws ConfigBundle.BundleException {
            return ConfigBundle.verify(raw, trusted, now);
        }
        @Override Map<String, PublicKey> parseTrustedKeys(String[] entries) {
            return ConfigBundle.parseTrustedKeys(entries);
        }
        @Override int find(String text, byte[] l, int lp, byte[] r, int rp, boolean udp) {
            try {
                return ProcNetOwner.find(new BufferedReader(new StringReader(text)), l, lp, r, rp, udp);
            } catch (IOException e) {
                throw new UncheckedIOException(e);
            }
        }
        @Override int lookup(String root, int proto, InetAddress l, int lp, InetAddress r, int rp) {
            return ProcNetOwner.lookup(root, proto, l, lp, r, rp);
        }
        @Override byte[] address(String field) {
            return ProcNetOwner.address(field);
        }
        @Override int port(String field) {
            return ProcNetOwner.port(field);
        }
        @Override String describeCause(String cause) {
            return TunnelStatus.describeCause(cause);
        }
        @Override String describeWithLastFailure(int state, String cause, String last) {
            return TunnelStatus.describeWithLastFailure(state, cause, last);
        }
        @Override ServiceRuleSet rules() {
            return ServiceRules.JAVA;
        }
    },
    NATIVE {
        @Override TunnelControl controller(TunnelController.Env env, DoubleSupplier random) {
            return new NativeTunnelController(env, random);
        }
        @Override RetryDelay backoff(DoubleSupplier random) {
            return new NativeBackoff(random);
        }
        @Override String tor(long g, String s, String c, List<String> b, boolean use, boolean low) {
            return NativeEngineConfig.tor(g, s, c, b, use, low);
        }
        @Override String vpn(long g, ConfigBundle.WireGuardProvider p, String k, String s, String c) {
            return NativeEngineConfig.vpn(g, p, k, s, c);
        }
        @Override ConfigBundle verify(byte[] raw, Map<String, PublicKey> trusted, long now)
                throws ConfigBundle.BundleException {
            return NativeConfigBundle.verify(raw, trusted, now);
        }
        @Override Map<String, PublicKey> parseTrustedKeys(String[] entries) {
            return NativeConfigBundle.parseTrustedKeys(entries);
        }
        @Override int find(String text, byte[] l, int lp, byte[] r, int rp, boolean udp) {
            return NativeProcNetOwner.find(text, l, lp, r, rp, udp);
        }
        @Override int lookup(String root, int proto, InetAddress l, int lp, InetAddress r, int rp) {
            return NativeProcNetOwner.lookup(root, proto, l, lp, r, rp);
        }
        @Override byte[] address(String field) {
            return NativeProcNetOwner.address(field);
        }
        @Override int port(String field) {
            return NativeProcNetOwner.port(field);
        }
        @Override String describeCause(String cause) {
            return NativeCauseText.describeCause(cause);
        }
        @Override String describeWithLastFailure(int state, String cause, String last) {
            return NativeCauseText.describeWithLastFailure(state, cause, last);
        }
        @Override ServiceRuleSet rules() {
            return NativeServiceRules.RUST;
        }
    };

    abstract TunnelControl controller(TunnelController.Env env, DoubleSupplier random);

    abstract RetryDelay backoff(DoubleSupplier random);

    abstract String tor(long generation, String stateDir, String cacheDir, List<String> bridges,
                        boolean useBridges, boolean lowMemory);

    String tor(long generation, String stateDir, String cacheDir, List<String> bridges, boolean useBridges) {
        return tor(generation, stateDir, cacheDir, bridges, useBridges, false);
    }

    abstract String vpn(long generation, ConfigBundle.WireGuardProvider p, String privateKey,
                        String stateDir, String cacheDir);

    abstract ConfigBundle verify(byte[] raw, Map<String, PublicKey> trusted, long nowSeconds)
            throws ConfigBundle.BundleException;

    abstract Map<String, PublicKey> parseTrustedKeys(String[] entries);

    abstract int find(String text, byte[] local, int localPort, byte[] remote, int remotePort, boolean udp);

    abstract int lookup(String root, int proto, InetAddress local, int localPort, InetAddress remote,
                        int remotePort);

    abstract byte[] address(String field);

    abstract int port(String field);

    abstract String describeCause(String cause);

    abstract String describeWithLastFailure(int state, String cause, String lastFailure);

    /** Reglas de los servicios Android del túnel. */
    abstract ServiceRuleSet rules();

    /** Sin Rust (-Punbound.skipNative=true) solo se prueba Java. */
    static boolean skipNative() {
        return Boolean.getBoolean("unbound.skipNative");
    }

    /** Parámetros de JUnit: las dos implementaciones. */
    static List<Object[]> both() {
        List<Object[]> out = new ArrayList<>();
        out.add(new Object[] {JAVA});
        if (!skipNative()) {
            out.add(new Object[] {NATIVE});
        }
        return out;
    }

    /**
     * Para las pruebas que comparan las dos: con -Punbound.skipNative=true se
     * saltan; si no, la biblioteca tiene que haber cargado.
     */
    static void requireNative() {
        Assume.assumeFalse("sin biblioteca nativa (-Punbound.skipNative=true)", skipNative());
        if (!NativeCore.available()) {
            throw new AssertionError("libunboundnet no cargó desde " + System.getProperty("unbound.nativeLib"));
        }
    }

    /** Antes de cada caso con {@code NATIVE}: la biblioteca tiene que estar cargada. */
    void check() {
        if (this == NATIVE && !NativeCore.available()) {
            throw new AssertionError("libunboundnet no cargó desde " + System.getProperty("unbound.nativeLib"));
        }
    }
}
