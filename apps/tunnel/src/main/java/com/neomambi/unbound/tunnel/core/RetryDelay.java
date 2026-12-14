package com.neomambi.unbound.tunnel.core;

/**
 * Espera exponencial entre reintentos: {@link Backoff} (Java) o
 * {@link NativeBackoff} (Rust por JNI), con el mismo resultado para la misma
 * secuencia de números aleatorios.
 */
public interface RetryDelay {

    long nextDelayMillis();

    void reset();

    int attempts();
}
