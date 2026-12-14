package com.neomambi.unbound.ui;

import android.content.Context;
import android.graphics.drawable.Drawable;
import android.os.Handler;
import android.os.Looper;
import android.util.Log;
import android.util.LruCache;
import java.util.Map;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/**
 * Carga de imágenes por clave {@code esquema:resto} fuera del hilo de
 * interfaz, con una caché de estados constantes: cada vista recibe su propio
 * {@code Drawable} ({@code ConstantState.newDrawable}), porque un dibujo no
 * puede estar en dos vistas a la vez. Dos hilos bastan para iconos y no pesan
 * en teléfonos de 2 GB.
 */
final class ImageLoader {

    interface Callback {
        /** En el hilo de interfaz; {@code d} es {@code null} si no existe. */
        void loaded(Drawable d);
    }

    private static final String TAG = "UnboundImages";
    /** Entradas de la caché (iconos de una pantalla con margen). */
    private static final int CACHE_ENTRIES = 256;

    private final Context context;
    private final Map<String, ImageSource> sources;
    private final Handler main = new Handler(Looper.getMainLooper());
    private final LruCache<String, Drawable.ConstantState> cache = new LruCache<>(CACHE_ENTRIES);
    private ExecutorService pool;

    ImageLoader(Context context, Map<String, ImageSource> sources) {
        this.context = context.getApplicationContext();
        this.sources = sources;
    }

    /** Dibujo ya en caché (en el hilo de interfaz) o {@code null}. */
    Drawable cached(String key) {
        Drawable.ConstantState s = cache.get(key);
        return s != null ? s.newDrawable(context.getResources()) : null;
    }

    /** Carga {@code key}; la respuesta llega siempre en un turno posterior. */
    void load(String key, Callback cb) {
        int colon = key.indexOf(':');
        ImageSource src = colon > 0 ? sources.get(key.substring(0, colon)) : null;
        if (src == null) {
            Log.w(TAG, "esquema de imagen desconocido");
            main.post(() -> cb.loaded(null));
            return;
        }
        String rest = key.substring(colon + 1);
        if (pool == null) {
            pool = Executors.newFixedThreadPool(2, r -> {
                Thread t = new Thread(r, "unbound-images");
                t.setDaemon(true);
                t.setPriority(Thread.NORM_PRIORITY - 1);
                return t;
            });
        }
        pool.execute(() -> {
            Drawable d = null;
            try {
                d = src.load(context, rest);
            } catch (RuntimeException e) {
                Log.w(TAG, "no se pudo cargar una imagen", e);
            }
            Drawable.ConstantState state = d != null ? d.getConstantState() : null;
            Drawable result = d;
            main.post(() -> {
                if (state != null) {
                    cache.put(key, state);
                }
                cb.loaded(result);
            });
        });
    }

    void shutdown() {
        if (pool != null) {
            pool.shutdownNow();
            pool = null;
        }
    }
}
