package com.neomambi.unbound.ui;

import android.content.Context;
import android.graphics.drawable.Drawable;

/**
 * Origen de las imágenes de un esquema ({@code app:…}, {@code res:…}). Una
 * app en Rust declara una imagen por su clave {@code esquema:resto} y la
 * actividad registra aquí quién la resuelve: es la parte fija y sin lógica
 * del adaptador, que solo traduce un API de Android a un dibujo.
 */
public interface ImageSource {

    /**
     * Desde un hilo de trabajo: el dibujo de {@code key} (sin el esquema) o
     * {@code null} si no existe. No debe tocar vistas.
     */
    Drawable load(Context ctx, String key);
}
