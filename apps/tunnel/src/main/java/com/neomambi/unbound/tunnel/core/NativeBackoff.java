package com.neomambi.unbound.tunnel.core;

import java.util.function.DoubleSupplier;

/**
 * {@link Backoff} con la fórmula en Rust (net/policy, {@code Backoff}). El
 * contador de intentos y la llamada a la fuente aleatoria siguen el mismo
 * orden que en Java: primero se cuenta el intento y después se pide el
 * número, así que una fuente que lanza deja el intento contado en los dos.
 */
public final class NativeBackoff implements RetryDelay {

    private final DoubleSupplier random;
    private int attempt;

    /** @param random fuente uniforme en [0, 1); inyectable para pruebas */
    public NativeBackoff(DoubleSupplier random) {
        this.random = random;
    }

    @Override
    public synchronized long nextDelayMillis() {
        int a = attempt;
        attempt++;
        return NativeCore.backoffDelay(a, random.getAsDouble());
    }

    @Override
    public synchronized void reset() {
        attempt = 0;
    }

    @Override
    public synchronized int attempts() {
        return attempt;
    }
}
