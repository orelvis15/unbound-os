package com.neomambi.unbound.ui;

import android.content.Context;

/**
 * Servicio de la plataforma al que una app en Rust se suscribe por nombre
 * (por ejemplo {@code unbound.tunnel.status}). Es la parte fija y sin lógica
 * del adaptador: traduce un API de Android a bytes con formato versionado.
 */
public interface PlatformSource {

    /** Salida de una suscripción. Se puede llamar desde cualquier hilo. */
    interface Emitter {
        void data(byte[] payload);

        /** Se perdió el servicio: lo mostrado deja de estar verificado. */
        void lost();
    }

    /** Empieza a emitir; el resultado detiene la suscripción (una sola vez). */
    AutoCloseable start(Context ctx, byte[] args, Emitter out);
}
