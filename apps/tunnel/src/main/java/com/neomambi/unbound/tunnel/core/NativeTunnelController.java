package com.neomambi.unbound.tunnel.core;

import java.lang.ref.PhantomReference;
import java.lang.ref.Reference;
import java.lang.ref.ReferenceQueue;
import java.util.Objects;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;
import java.util.function.DoubleSupplier;

/**
 * {@link TunnelController} en Rust (net/policy, {@code tunnel::TunnelController})
 * por JNI. Misma API y mismo comportamiento: Rust llama al {@link
 * TunnelController.Env} en el mismo orden y con los mismos argumentos, y la
 * espera exponencial ({@code Backoff} en Rust) pide el número aleatorio a
 * {@code random} en el mismo momento que {@link Backoff}.
 *
 * <p>Los métodos son {@code synchronized} como en Java; el {@code Env} puede
 * leer el estado desde dentro de un evento (lo hace TunnelService al
 * publicar el estado). Una excepción lanzada por el {@code Env} detiene el
 * evento en el mismo punto y sale de la llamada tal cual.
 *
 * <p>El estado vive en Rust; se libera cuando el objeto deja de ser
 * alcanzable (no hay {@code Cleaner} antes de API 33, así que se usa una
 * cola de referencias fantasma que se vacía al crear controladores).
 */
public final class NativeTunnelController implements TunnelControl {

    private static final ReferenceQueue<NativeTunnelController> QUEUE = new ReferenceQueue<>();
    private static final Set<Handle> LIVE = ConcurrentHashMap.newKeySet();

    private static final class Handle extends PhantomReference<NativeTunnelController> {
        final long id;

        Handle(NativeTunnelController owner, long id) {
            super(owner, QUEUE);
            this.id = id;
        }
    }

    private final TunnelController.Env env;
    private final DoubleSupplier random;
    private final long handle;

    /**
     * @param random fuente uniforme en [0, 1) de la espera exponencial (la
     *               que recibiría {@link Backoff})
     */
    public NativeTunnelController(TunnelController.Env env, DoubleSupplier random) {
        reap();
        this.env = Objects.requireNonNull(env, "env");
        this.random = Objects.requireNonNull(random, "random");
        this.handle = NativeCore.ctlNew();
        LIVE.add(new Handle(this, handle));
    }

    /** Libera los controladores nativos cuyo objeto Java ya no existe. */
    static void reap() {
        Reference<? extends NativeTunnelController> r;
        while ((r = QUEUE.poll()) != null) {
            Handle h = (Handle) r;
            LIVE.remove(h);
            NativeCore.ctlFree(h.id);
        }
    }

    @Override
    public synchronized int requestedMode() {
        return (int) NativeCore.ctlLong(handle, NativeCore.F_REQUESTED_MODE);
    }

    @Override
    public synchronized int state() {
        return (int) NativeCore.ctlLong(handle, NativeCore.F_STATE);
    }

    @Override
    public synchronized String cause() {
        return NativeCore.ctlText(handle, NativeCore.F_CAUSE);
    }

    @Override
    public synchronized String lastFailure() {
        return NativeCore.ctlText(handle, NativeCore.F_LAST_FAILURE);
    }

    @Override
    public synchronized long generation() {
        return NativeCore.ctlLong(handle, NativeCore.F_GENERATION);
    }

    @Override
    public synchronized long lateEvents() {
        return NativeCore.ctlLong(handle, NativeCore.F_LATE_EVENTS);
    }

    @Override
    public synchronized long engineHandle() {
        return NativeCore.ctlLong(handle, NativeCore.F_ENGINE_HANDLE);
    }

    /** Intentos contados por la espera exponencial (diagnóstico). */
    synchronized int backoffAttempts() {
        return (int) NativeCore.ctlLong(handle, NativeCore.F_BACKOFF_ATTEMPTS);
    }

    @Override
    public synchronized void start(int savedMode, boolean networkUp) {
        NativeCore.ctlStart(handle, env, random, savedMode, networkUp);
    }

    @Override
    public synchronized void setMode(int mode) {
        NativeCore.ctlSetMode(handle, env, random, mode);
    }

    @Override
    public synchronized void onNetworkAvailable() {
        NativeCore.ctlEvent(handle, env, random, NativeCore.EV_NETWORK_AVAILABLE);
    }

    @Override
    public synchronized void onNetworkLost() {
        NativeCore.ctlEvent(handle, env, random, NativeCore.EV_NETWORK_LOST);
    }

    @Override
    public synchronized void onNetworkChanged() {
        NativeCore.ctlEvent(handle, env, random, NativeCore.EV_NETWORK_CHANGED);
    }

    @Override
    public synchronized void onRevoked() {
        NativeCore.ctlEvent(handle, env, random, NativeCore.EV_REVOKED);
    }

    @Override
    public synchronized void onRetry() {
        NativeCore.ctlEvent(handle, env, random, NativeCore.EV_RETRY);
    }

    @Override
    public synchronized void onEngineState(long eventGeneration, int engineState, String engineCause) {
        NativeCore.ctlEngineState(handle, env, random, eventGeneration, engineState, engineCause);
    }

    @Override
    public synchronized void onEngineDied() {
        NativeCore.ctlEvent(handle, env, random, NativeCore.EV_ENGINE_DIED);
    }
}
