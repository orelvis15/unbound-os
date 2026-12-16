// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore;

/**
 * Salida a Internet por la malla (docs/SALIDA-MALLA.md) en Rust
 * ({@code rust/mesh}, {@code egress::driver}): canales cifrados de un salto con los
 * contactos verificados para llegar a Tor a través de uno que comparte su conexión.
 *
 * <p>Usa la identidad y los contactos de un {@link NativeMeshNode}. El servicio de
 * malla le entrega las tramas que empiezan por {@code 0xE6} ({@link #onFrame}) y los
 * enlaces que suben y caen. Tiene sus propios hilos: {@link Host} se llama desde ellos.
 * Hay que llamar a {@link #close()}.
 */
public final class NativeEgress implements AutoCloseable {

    // Códigos de rechazo (los de unbound_mesh::egress::code).
    public static final int OK = 0;
    public static final int DENIED = 1;
    public static final int NOT_RELAY = 2;
    public static final int UNREACHABLE = 3;
    public static final int NO_TOR = 4;
    public static final int BUSY = 5;
    public static final int QUOTA = 6;
    public static final int TIMEOUT = 7;
    public static final int PROTOCOL = 8;
    public static final int LINK_DOWN = 9;
    public static final int NO_GATEWAY = 10;
    public static final int LOCAL = 11;

    /** Lo que el conductor pide fuera. Se llama desde hilos nativos. */
    public interface Host {
        /** Envía una trama por el enlace {@code link}, en el orden de llegada. */
        void send(String link, byte[] frame);

        /**
         * Pasarela: conecta {@code fd} (socket local; pasa a ser de quien lo recibe,
         * con {@code ParcelFileDescriptor.adoptFd}) con el relé de Tor {@code ip:port}.
         * Puede bloquear. Devuelve {@link #OK} o el motivo del fallo.
         */
        int relay(int fd, String ip, int port);
    }

    private volatile long handle;

    public NativeEgress(NativeMeshNode node, Host host) {
        NativeMeshNode.loadLibrary();
        handle = nOpen(node.nativeHandle(), host);
    }

    private long h() {
        long h = handle;
        if (h == 0) throw new IllegalStateException("NativeEgress cerrado");
        return h;
    }

    /**
     * Un enlace subió, con su tamaño de trama: los datos se trocean a su medida.
     * false si es menor de 128 bytes (no cabe el apretón; no se usará).
     */
    public boolean linkUp(String link, int maxFrameSize) {
        return nLinkUp(h(), link, maxFrameSize);
    }

    public void linkDown(String link) {
        nLinkDown(h(), link);
    }

    /** Una trama llegó por {@code link}. false si no es de la salida por la malla. */
    public boolean onFrame(String link, byte[] frame) {
        return frame != null && frame.length > 0 && (frame[0] & 0xFF) == 0xE6 && nOnFrame(h(), link, frame);
    }

    /** Compartir la conexión con los contactos verificados, con cuota y vencimiento. */
    public void setShare(boolean enabled, long quotaBytes, long expiresAtMillis) {
        nSetShare(h(), enabled, quotaBytes, expiresAtMillis);
    }

    /**
     * Conexión con el relé {@code ip:port} a través de una pasarela. Bloquea hasta
     * un minuto. Devuelve un descriptor (de quien llama) o {@code -código}.
     */
    public int connect(String ip, int port) {
        return nConnect(h(), ip, port);
    }

    /** {"sharing","quota_bytes","expires_at","used_bytes","channels","streams","links"}. */
    public String statsJson() {
        return nStats(h());
    }

    @Override
    public void close() {
        long h = handle;
        handle = 0;
        if (h != 0) {
            nClose(h);
        }
    }

    private static native long nOpen(long node, Host host);

    private static native void nClose(long h);

    private static native boolean nLinkUp(long h, String link, int maxFrame);

    private static native void nLinkDown(long h, String link);

    private static native boolean nOnFrame(long h, String link, byte[] frame);

    private static native void nSetShare(long h, boolean enabled, long quotaBytes, long expiresAtMillis);

    private static native int nConnect(long h, String ip, int port);

    private static native String nStats(long h);
}
