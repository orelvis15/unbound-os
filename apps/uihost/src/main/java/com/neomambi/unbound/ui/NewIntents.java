package com.neomambi.unbound.ui;

import android.app.Activity;
import android.content.Context;
import android.content.Intent;
import java.util.ArrayList;
import java.util.List;

/**
 * Fuente fija {@code unbound.activity.newIntent}: cada {@code onNewIntent} de
 * la actividad como {@code [1, señales:u8]}:
 *
 * <ul>
 *   <li>bit 0: ya estaba delante. Es la condición {@code alreadyOnHome} de
 *       {@code Launcher.onNewIntent} (Launcher3): la ventana tiene el foco y
 *       el intent no trae {@code FLAG_ACTIVITY_BROUGHT_TO_FRONT}.
 *   <li>bit 1: acción {@code ACTION_MAIN}.
 *   <li>bit 2: categoría {@code CATEGORY_HOME}.
 * </ul>
 *
 * <p>Con la actividad parada, {@code onNewIntent} llega antes de
 * {@code onStart}, cuando las suscripciones están cerradas: se guarda el último
 * y se entrega al abrirse, para que Inicio desde otra app no se pierda.
 */
final class NewIntents implements PlatformSource {

    static final String SOURCE = "unbound.activity.newIntent";

    private final List<Emitter> open = new ArrayList<>();
    private byte[] pending;

    @Override
    public AutoCloseable start(Context ctx, byte[] args, Emitter out) {
        open.add(out);
        if (pending != null) {
            out.data(pending);
            pending = null;
        }
        return () -> open.remove(out);
    }

    void deliver(Activity activity, Intent intent) {
        byte[] payload = encode(activity.hasWindowFocus(), intent.getFlags(), intent.getAction(),
                intent.hasCategory(Intent.CATEGORY_HOME));
        if (open.isEmpty()) {
            pending = payload;
            return;
        }
        for (Emitter e : open) {
            e.data(payload);
        }
    }

    static byte[] encode(boolean hasWindowFocus, int flags, String action, boolean home) {
        boolean alreadyOnTop = hasWindowFocus
                && (flags & Intent.FLAG_ACTIVITY_BROUGHT_TO_FRONT) != Intent.FLAG_ACTIVITY_BROUGHT_TO_FRONT;
        int bits = (alreadyOnTop ? 1 : 0)
                | (Intent.ACTION_MAIN.equals(action) ? 2 : 0)
                | (home ? 4 : 0);
        return new byte[] {1, (byte) bits};
    }
}
