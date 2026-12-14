package com.neomambi.unbound.tunnel.core;

import java.util.function.DoubleSupplier;

/**
 * Espera exponencial entre 1 y 60 segundos con variación aleatoria (§5).
 * La variación es de ±20 % y nunca baja de 1 s ni supera 60 s.
 */
public final class Backoff implements RetryDelay {

    public static final long MIN_MILLIS = 1_000;
    public static final long MAX_MILLIS = 60_000;

    private final DoubleSupplier random;
    private int attempt;

    /** @param random fuente uniforme en [0, 1); inyectable para pruebas */
    public Backoff(DoubleSupplier random) {
        this.random = random;
    }

    public synchronized long nextDelayMillis() {
        long base = MIN_MILLIS << Math.min(attempt, 6);
        if (base > MAX_MILLIS) {
            base = MAX_MILLIS;
        }
        attempt++;
        double jitter = 0.8 + 0.4 * random.getAsDouble();
        long delay = Math.round(base * jitter);
        return Math.max(MIN_MILLIS, Math.min(MAX_MILLIS, delay));
    }

    public synchronized void reset() {
        attempt = 0;
    }

    public synchronized int attempts() {
        return attempt;
    }
}
