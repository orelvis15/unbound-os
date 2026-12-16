// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore;

import com.neomambi.unbound.meshcore.crypto.RandomSource;
import com.neomambi.unbound.meshcore.store.FileStore;
import com.neomambi.unbound.meshcore.store.PersistentStore;
import com.neomambi.unbound.meshcore.transport.Link;
import com.neomambi.unbound.meshcore.util.Clock;
import java.io.IOException;
import java.nio.ByteBuffer;
import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.CopyOnWriteArrayList;

/**
 * {@link MeshNode} implementado en Rust ({@code rust/mesh}, biblioteca
 * {@code libunbound_mesh}) detrás de JNI, con el mismo contrato que la versión Java:
 * mismas tramas, mismos registros persistentes, mismo consumo de {@link RandomSource},
 * mismos eventos y mismas excepciones.
 *
 * <p>El almacén, el reloj, el azar, los enlaces y los oyentes siguen siendo objetos
 * Java: Rust los llama en el mismo hilo y en el mismo orden que {@link MeshNode}. Si el
 * almacén es un {@link FileStore}, Rust abre el mismo directorio con su propio
 * FileStore (el formato en disco es idéntico) en lugar de cruzar JNI por cada registro.
 *
 * <p>Diferencias deliberadas: la configuración se copia al construir (cambiar los
 * campos de {@link MeshConfig} después no tiene efecto) y {@link Link#id()} se lee una
 * vez al subir el enlace. Hay que llamar a {@link #close()} para liberar el nodo
 * nativo.
 *
 * <p>La biblioteca se carga con {@code System.load} si la propiedad
 * {@value #LIBRARY_PROPERTY} indica su ruta (pruebas en la JVM) o con
 * {@code System.loadLibrary("unbound_mesh")} (Android).
 */
public final class NativeMeshNode implements MeshNodeApi {
    /** Propiedad del sistema con la ruta absoluta de la biblioteca nativa. */
    public static final String LIBRARY_PROPERTY = "unbound.mesh.native";

    private static boolean loaded;

    private final Bridge bridge;
    private volatile long handle;

    /** Igual que {@link MeshNode#MeshNode}: carga (o crea) identidad, contactos, cola, estados. */
    public NativeMeshNode(MeshConfig config, PersistentStore store, Clock clock, RandomSource random)
            throws IOException {
        loadLibrary();
        this.bridge = new Bridge(store, clock, random);
        String dir = store instanceof FileStore ? ((FileStore) store).directory().toString() : null;
        this.handle = nOpen(bridge, config.nickname, configValues(config), dir);
    }

    /** Carga la biblioteca nativa una sola vez. Lanza {@link UnsatisfiedLinkError} si no está. */
    public static synchronized void loadLibrary() {
        if (loaded) return;
        String path = System.getProperty(LIBRARY_PROPERTY);
        if (path != null && !path.isEmpty()) {
            System.load(path);
        } else {
            System.loadLibrary("unbound_mesh");
        }
        loaded = true;
    }

    /** Si la biblioteca nativa se puede cargar en este proceso. */
    public static boolean isAvailable() {
        try {
            loadLibrary();
            return true;
        } catch (UnsatisfiedLinkError e) {
            return false;
        }
    }

    /** Identificador nativo, para {@link NativeEgress}. */
    long nativeHandle() {
        return h();
    }

    private long h() {
        long h = handle;
        if (h == 0) throw new IllegalStateException("NativeMeshNode cerrado");
        return h;
    }

    // ------------------------------------------------------------------ API pública

    @Override
    public void addListener(MeshListener l) {
        bridge.listeners.add(l);
    }

    @Override
    public void removeListener(MeshListener l) {
        bridge.listeners.remove(l);
    }

    @Override
    public String peerIdHex() {
        return nPeerIdHex(h());
    }

    @Override
    public String getIdentityUrl() {
        return nIdentityUrl(h());
    }

    @Override
    public String fingerprint() {
        return nFingerprint(h());
    }

    @Override
    public String sendLocal(String contactId, byte[] body, long ttlMillis) throws MeshException {
        return nSendLocal(h(), contactId, body, ttlMillis);
    }

    @Override
    public int getMessageState(String messageId) {
        return nMessageState(h(), messageId);
    }

    @Override
    public void allowRelay(boolean enabled, long quotaBytes, long expiresAtMillis) {
        nAllowRelay(h(), enabled, quotaBytes, expiresAtMillis);
    }

    @Override
    public void setBatteryLevel(int percent, boolean charging) {
        nSetBatteryLevel(h(), percent, charging);
    }

    @Override
    public boolean revokePeer(String contactId) {
        return nRevokePeer(h(), contactId);
    }

    @Override
    public void setDiscoveryEnabled(boolean enabled, long untilMillis) {
        nSetDiscoveryEnabled(h(), enabled, untilMillis);
    }

    @Override
    public boolean isDiscoveryActive() {
        return nIsDiscoveryActive(h());
    }

    @Override
    public int addContact(String contactUrl) {
        return nAddContact(h(), contactUrl, false);
    }

    @Override
    public int addContactAsNew(String contactUrl) {
        return nAddContact(h(), contactUrl, true);
    }

    @Override
    public boolean confirmIdentityChange(String contactId) {
        return nConfirmIdentityChange(h(), contactId);
    }

    @Override
    public List<Contact> listContacts() {
        ByteBuffer b = ByteBuffer.wrap(nListContacts(h()));
        List<Contact> out = new ArrayList<>();
        while (b.hasRemaining()) {
            byte[] rec = new byte[b.getInt()];
            b.get(rec);
            out.add(Contact.decode(rec));
        }
        return out;
    }

    @Override
    public String listContactsJson() {
        return nListContactsJson(h());
    }

    @Override
    public void purgeQueue() {
        nPurgeQueue(h());
    }

    @Override
    public void tick() {
        nTick(h());
    }

    @Override
    public void shutdown() {
        nShutdown(h());
    }

    @Override
    public MeshNode.QueueStats queueStats() {
        long[] v = nQueueStats(h());
        return new MeshNode.QueueStats((int) v[0], (int) v[1], v[2], v[3], (int) v[4], v[5] != 0, v[6], v[7]);
    }

    @Override
    public String queueStatsJson() {
        return nQueueStatsJson(h());
    }

    /** Libera el nodo nativo. Idempotente; después cualquier llamada lanza IllegalStateException. */
    @Override
    public void close() {
        long h;
        synchronized (this) {
            h = handle;
            handle = 0;
        }
        if (h != 0) nClose(h);
    }

    // ------------------------------------------------------------------ transporte

    @Override
    public void onLinkUp(Link link) {
        nLinkUp(h(), link, link.id());
    }

    @Override
    public void onLinkDown(String linkId) {
        nLinkDown(h(), linkId);
    }

    @Override
    public void onFrame(String linkId, byte[] frame) {
        nFrame(h(), linkId, frame);
    }

    // ------------------------------------------------------------------ puente JNI

    /** Orden fijo que lee {@code config_from} en rust/mesh/src/jni_api/mod.rs. */
    static long[] configValues(MeshConfig c) {
        return new long[] {
            c.unboundExtensions ? 1 : 0, c.liveNoiseDelivery ? 1 : 0, c.maxHops, c.profileQueueBytes,
            c.neighbourQueueBytes, c.lowBatteryPercent, c.relayOnLowBattery ? 1 : 0, c.offerRetryMs,
            c.policyRetryMs, c.announceIntervalMs, c.fragmentThreshold, c.maxClockSkewMs, c.maxSeenIds,
            c.stateRetentionMs, c.receiptLifetimeMs,
        };
    }

    /** Lo construye Rust para lanzar la excepción comprobada con su motivo. */
    static MeshException meshException(String reason, String message, Throwable cause) {
        MeshException.Reason r = MeshException.Reason.valueOf(reason);
        return cause == null ? new MeshException(r, message) : new MeshException(r, message, cause);
    }

    /**
     * Objetos Java que usa el nodo nativo. Rust llama a estos métodos por nombre y
     * firma (rust/mesh/src/jni_api/mod.rs): no renombrarlos ni dejar que un
     * optimizador los elimine.
     */
    static final class Bridge {
        final PersistentStore store;
        final Clock clock;
        final RandomSource random;
        final List<MeshListener> listeners = new CopyOnWriteArrayList<>();

        Bridge(PersistentStore store, Clock clock, RandomSource random) {
            this.store = store;
            this.clock = clock;
            this.random = random;
        }

        long now() {
            return clock.nowMillis();
        }

        byte[] randomBytes(int n) {
            return random.bytes(n);
        }

        byte[] read(String key) throws IOException {
            return store.read(key);
        }

        void write(String key, byte[] value) throws IOException {
            store.write(key, value);
        }

        void delete(String key) throws IOException {
            store.delete(key);
        }

        /** Las claves solo usan [a-z0-9._-]: se unen con saltos de línea. */
        String list(String prefix) throws IOException {
            return String.join("\n", store.list(prefix));
        }

        void onMessage(String contactId, String messageId, byte[] body, long sentAt) {
            for (MeshListener l : listeners) l.onMessage(contactId, messageId, body, sentAt);
        }

        void onMessageState(String messageId, int state) {
            for (MeshListener l : listeners) l.onMessageState(messageId, state);
        }

        void onIdentityChanged(String contactId) {
            for (MeshListener l : listeners) l.onIdentityChanged(contactId);
        }

        void onPublicMessage(String sender, String nickname, String text) {
            for (MeshListener l : listeners) l.onPublicMessage(sender, nickname, text);
        }
    }

    private static native long nOpen(Bridge bridge, String nickname, long[] config, String fileStoreDir)
            throws IOException;

    private static native void nClose(long h);

    private static native String nPeerIdHex(long h);

    private static native String nIdentityUrl(long h);

    private static native String nFingerprint(long h);

    private static native String nSendLocal(long h, String contactId, byte[] body, long ttlMillis)
            throws MeshException;

    private static native int nMessageState(long h, String messageId);

    private static native void nAllowRelay(long h, boolean enabled, long quotaBytes, long expiresAtMillis);

    private static native void nSetBatteryLevel(long h, int percent, boolean charging);

    private static native boolean nRevokePeer(long h, String contactId);

    private static native void nSetDiscoveryEnabled(long h, boolean enabled, long untilMillis);

    private static native boolean nIsDiscoveryActive(long h);

    private static native int nAddContact(long h, String url, boolean asNew);

    private static native boolean nConfirmIdentityChange(long h, String contactId);

    private static native byte[] nListContacts(long h);

    private static native String nListContactsJson(long h);

    private static native void nPurgeQueue(long h);

    private static native void nTick(long h);

    private static native void nShutdown(long h);

    private static native long[] nQueueStats(long h);

    private static native String nQueueStatsJson(long h);

    private static native void nLinkUp(long h, Link link, String linkId);

    private static native void nLinkDown(long h, String linkId);

    private static native void nFrame(long h, String linkId, byte[] frame);
}
