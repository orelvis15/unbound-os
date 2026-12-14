// SPDX-License-Identifier: GPL-3.0-or-later
package com.neomambi.unbound.settings.ui;

import android.content.Context;
import android.content.SharedPreferences;

import com.neomambi.unbound.ui.PlatformAction;
import com.neomambi.unbound.ui.PlatformSource;

/**
 * Si ya se hizo el asistente de primera ejecución, con la misma preferencia
 * que la app Java ({@code ui.xml}, {@code setup_done}).
 *
 * <p>La fuente {@link #SOURCE} emite {@code 1 hecho:u8} al suscribirse, de
 * inmediato, y cada vez que cambia. La orden {@link #DONE} lo marca.
 */
final class SetupState implements PlatformSource {

    static final String SOURCE = "unbound.settings.setup";
    static final String DONE = "unbound.settings.setupDone";
    static final String PREFS = "ui";
    static final String KEY = "setup_done";

    static byte[] encode(boolean done) {
        return new byte[] {1, (byte) (done ? 1 : 0)};
    }

    static PlatformAction doneAction() {
        return (activity, args, reply) -> {
            if (args.length != 0) {
                reply.unavailable();
                return;
            }
            activity.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit().putBoolean(KEY, true).apply();
            reply.ok(new byte[0]);
        };
    }

    @Override
    public AutoCloseable start(Context ctx, byte[] args, Emitter out) {
        SharedPreferences prefs = ctx.getApplicationContext().getSharedPreferences(PREFS, Context.MODE_PRIVATE);
        // Referencia fuerte: SharedPreferences solo guarda una débil.
        SharedPreferences.OnSharedPreferenceChangeListener l = (p, key) -> {
            if (key == null || KEY.equals(key)) {
                out.data(encode(p.getBoolean(KEY, false)));
            }
        };
        prefs.registerOnSharedPreferenceChangeListener(l);
        out.data(encode(prefs.getBoolean(KEY, false)));
        return () -> prefs.unregisterOnSharedPreferenceChangeListener(l);
    }
}
