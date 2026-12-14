package com.neomambi.unbound.ui;

import android.app.Activity;

/**
 * Orden de una sola vez que la app Rust pide con {@code ctx.call} (cambiar el
 * modo del túnel, copiar al portapapeles…). Frontera Java mínima: traduce los
 * argumentos a la API de Android y devuelve el resultado, sin decidir nada.
 */
public interface PlatformAction {

    /** Respuesta a la orden. Se puede llamar desde cualquier hilo; solo cuenta la primera. */
    interface Reply {
        void ok(byte[] payload);

        /** No se pudo atender (servicio ausente, argumentos no válidos). */
        void unavailable();
    }

    /** Ejecuta la orden en el hilo principal, una sola vez por llamada de la app. */
    void run(Activity activity, byte[] args, Reply reply);
}
