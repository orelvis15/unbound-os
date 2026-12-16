package com.neomambi.unbound.tunnel.engine;

/**
 * Contrato JNI con libunboundnet (net/engine, Rust).
 *
 * <p>Propiedad del descriptor TUN: el servicio VPN crea y cierra el
 * {@code ParcelFileDescriptor}. El motor solo lee y escribe el entero recibido
 * en {@link #start}; nunca lo cierra. {@link #stop} no regresa hasta que el
 * motor dejó de usar el descriptor, y solo entonces el servicio lo cierra.
 *
 * <p>Formato de {@code configJson}: ver net/engine/README.md.
 */
public final class NativeEngine {

    public static final int MODE_BLOCK = 0;
    public static final int MODE_TOR = 1;
    public static final int MODE_VPN = 2;

    public static final int STATE_BLOCKED = 0;
    public static final int STATE_CONNECTING = 1;
    public static final int STATE_VERIFYING = 2;
    public static final int STATE_READY_TOR = 3;
    public static final int STATE_READY_VPN = 4;
    public static final int STATE_LOCAL_ONLY = 5;

    public static final int PROTO_TCP = 0;
    public static final int PROTO_UDP = 1;
    public static final int PROTO_DNS = 2;

    public static final int ROUTE_BLOCK = 0;
    public static final int ROUTE_TOR = 1;
    public static final int ROUTE_VPN = 2;

    private static volatile boolean loaded;

    private NativeEngine() {}

    /** Carga la biblioteca. Devuelve false si no está empaquetada. */
    public static synchronized boolean load() {
        if (loaded) {
            return true;
        }
        try {
            System.loadLibrary("unboundnet");
            loaded = true;
        } catch (UnsatisfiedLinkError e) {
            loaded = false;
        }
        return loaded;
    }

    public static boolean isLoaded() {
        return loaded;
    }

    /** Versión del motor y de las dependencias criptográficas, en JSON. */
    public static native String version();

    /**
     * Arranca una instancia del motor sobre el descriptor TUN.
     *
     * @return identificador positivo, o un código de error menor o igual a 0
     */
    public static native long start(int tunFd, String configJson, EngineCallbacks callbacks);

    /** Detiene la instancia. Bloquea hasta que el motor soltó el descriptor. */
    public static native void stop(long handle);

    /** Contadores agregados en JSON, sin direcciones ni nombres de destino. */
    public static native String stats(long handle);

    /** La red subyacente cambió: el motor vuelve a crear sus sockets protegidos. */
    public static native void networkChanged(long handle);

    public static final int EGRESS_OK = 0;
    public static final int EGRESS_NOT_RELAY = 2;
    public static final int EGRESS_UNREACHABLE = 3;
    public static final int EGRESS_NO_TOR = 4;

    /**
     * Pasarela de la salida por la malla (docs/SALIDA-MALLA.md): conecta
     * {@code fd} (socket local; su propiedad pasa al motor siempre) con el
     * relé de Tor {@code ip:port} y copia bytes en los dos sentidos. Solo con
     * Tor listo, saliendo por la red física, y si el destino es un relé de su
     * consenso o un directorio de reserva. Bloquea hasta unos 10 s.
     *
     * @return {@link #EGRESS_OK} o la causa del rechazo
     */
    public static native int relayEgress(long handle, int fd, String ip, int port);

    /** Decisión de política pura (para pruebas e interfaz). */
    public static native int route(int requestedMode, int activeMode, boolean verified, int proto);

    /**
     * Genera un par de claves WireGuard en el equipo. La clave privada nunca
     * sale del teléfono (§5.2).
     *
     * @return JSON {@code {"private_key":"b64","public_key":"b64"}}
     */
    public static native String wgKeypair();

    /** Clave pública WireGuard de una privada en base64, o null si no es válida. */
    public static native String wgPublicKey(String privateKeyB64);
}
