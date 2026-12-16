package com.neomambi.unbound.tunnel.core;

import java.util.function.DoubleSupplier;

/**
 * Contrato JNI con la lógica de control en Rust (net/engine/src/jni_core.rs,
 * dentro de libunboundnet). Solo lo usan las clases {@code Native*} de este
 * paquete.
 *
 * <p>Carga: en Android, {@code System.loadLibrary("unboundnet")}; en las
 * pruebas de la JVM, la ruta de la propiedad {@code unbound.nativeLib} (una
 * compilación para el anfitrión; ver apps/tunnel/build.gradle.kts).
 */
final class NativeCore {

    /** Eventos sin argumentos de {@link #ctlEvent} (mismo orden que en Rust). */
    static final int EV_NETWORK_AVAILABLE = 0;
    static final int EV_NETWORK_LOST = 1;
    static final int EV_NETWORK_CHANGED = 2;
    static final int EV_REVOKED = 3;
    static final int EV_RETRY = 4;
    static final int EV_ENGINE_DIED = 5;

    /** Campos de {@link #ctlLong}. */
    static final int F_REQUESTED_MODE = 0;
    static final int F_STATE = 1;
    static final int F_GENERATION = 2;
    static final int F_LATE_EVENTS = 3;
    static final int F_ENGINE_HANDLE = 4;
    static final int F_BACKOFF_ATTEMPTS = 5;
    /** Campos de {@link #ctlText}. */
    static final int F_CAUSE = 0;
    static final int F_LAST_FAILURE = 1;

    private static final boolean AVAILABLE = load();

    private NativeCore() {}

    private static boolean load() {
        try {
            String path = System.getProperty("unbound.nativeLib");
            if (path != null && !path.isEmpty()) {
                System.load(path);
            } else {
                System.loadLibrary("unboundnet");
            }
            return true;
        } catch (UnsatisfiedLinkError | SecurityException e) {
            return false;
        }
    }

    /** La biblioteca está cargada. */
    static boolean available() {
        return AVAILABLE;
    }

    // Controlador del túnel. El Env y la fuente aleatoria se pasan en cada
    // llamada: Rust no guarda referencias de Java entre llamadas.
    static native long ctlNew();

    static native void ctlFree(long handle);

    static native void ctlStart(long handle, TunnelController.Env env, DoubleSupplier random,
                                int savedMode, boolean networkUp);

    static native void ctlSetMode(long handle, TunnelController.Env env, DoubleSupplier random, int mode);

    static native void ctlEvent(long handle, TunnelController.Env env, DoubleSupplier random, int event);

    static native void ctlEngineState(long handle, TunnelController.Env env, DoubleSupplier random,
                                      long generation, int state, String cause);

    static native long ctlLong(long handle, int field);

    static native String ctlText(long handle, int field);

    // Espera exponencial: espera del intento {@code attempt} (desde 0).
    static native long backoffDelay(int attempt, double random);

    // JSON del motor. {@code tun}: {ipv4, ipv6, dns_v4, dns_v6} de la interfaz.
    static native String engineConfigTor(long generation, String stateDir, String cacheDir,
                                         String[] bridges, boolean useBridges, boolean lowMemory,
                                         String[] tun, boolean meshEgress);

    static native String engineConfigVpn(long generation, boolean hasProvider, String publicKey,
                                         String presharedKey, String endpoint, String[] addresses,
                                         String[] dns, String[] allowedIps, int persistentKeepalive,
                                         String privateKey, String stateDir, String cacheDir,
                                         String[] tun);

    // Paquetes firmados. {@code ids == null} equivale a un mapa nulo.
    static native String[] bundleVerify(byte[] raw, String[] ids, byte[][] keys, long nowSeconds);

    /** Pares (key_id, SPKI DER) alternos, o null si Java lanzaría NullPointerException. */
    static native Object[] bundleParseTrustedKeys(String[] entries);

    // /proc/net.
    static native int procNetFind(String text, byte[] local, int localPort, byte[] remote,
                                  int remotePort, boolean allowUnconnected);

    static native int procNetLookup(String root, int ipProtocol, byte[] local, int localPort,
                                    byte[] remote, int remotePort);

    /** null si la dirección no es válida. */
    static native byte[] procNetAddress(String field);

    /** Long.MIN_VALUE si el puerto no es válido. */
    static native long procNetPort(String field);

    // Texto de las causas (TunnelStatus en apps/common).
    static native String describeCause(String cause);

    static native String describeWithLastFailure(int state, String cause, String lastFailure);

    // Reglas de los servicios (net/policy/src/service.rs, jni_service.rs).

    static native int svcCallerVerdict(int callerUid, int myUid, java.util.function.BooleanSupplier sameSignature);

    static native long svcGateIssue(long[] gate, long now, java.util.function.LongSupplier random);

    static native boolean svcGateConsume(long[] gate, long candidate, long now);

    static native int svcModeChange(boolean nonceValid, int mode, ServiceRuleSet.ModeEnv env);

    /** {@code error}: el ordinal de {@code ConfigBundle.Error}, o -1 sin error. */
    static native int svcImportResult(int error);

    static native int svcConfiguredModes(boolean vpnConfigured);

    static native String svcStoppedCause(boolean hasConsent);

    static native long[] svcRestartDelay(long[] recent, long now);

    /** {ipv4, ipv6, dnsV4, dnsV6}, o null si la semilla no vale. */
    static native String[] svcTunAddresses(byte[] seed);

    static native String[] svcOwnerRestrictions(int sdk);

    static native boolean svcLowMemory(String profile, boolean hasActivityManager, boolean lowRamDevice,
                                       long totalMem);

    static native boolean svcIsSystemBoot(String action);

    static native String svcPrivateDnsWanted(int sdk, String current);

    static native boolean svcUseLabKey(boolean debugBuild, boolean hasLabKey);

    // Puentes de Tor (net/policy/src/bridges.rs).

    /** Las líneas aceptadas, o null con {motivo, línea} en {@code error}. */
    static native String[] svcParseBridges(String text, int[] error);

    /** {plan, qué recordar}. */
    static native int[] svcBridgePlan(boolean readable, int remembered, boolean own, int bundle);

    static native String svcBridgePlanCause(int plan);
}
