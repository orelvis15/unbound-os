// SPDX-License-Identifier: GPL-3.0-or-later
package com.neomambi.unbound.ui;

import android.app.Activity;
import android.content.ActivityNotFoundException;
import android.content.Context;
import android.content.Intent;
import android.os.Bundle;

import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.function.Function;

/**
 * Abrir una pantalla y recibir su resultado, como
 * {@code rememberLauncherForActivityResult(ActivityResultContracts.StartActivityForResult())}
 * de Compose.
 *
 * <p>La biblioteca nativa no da el {@code Intent}: elige por nombre uno de los
 * que declara su actividad ({@link UnboundActivity#launchers()}). Así no puede
 * abrir cualquier pantalla del sistema.
 *
 * <p>La orden {@link #LAUNCH} ({@code 1 nombre:utf8}) responde {@code ok} si
 * la pantalla se abrió, e {@code unavailable} si el nombre no está declarado
 * o nadie atiende el {@code Intent}. El resultado no es su respuesta: llega
 * por la fuente {@link #SOURCE} como {@code 1 código:i32 nombre:utf8}, con el
 * {@code resultCode} de {@code onActivityResult} ({@code RESULT_OK} es -1).
 *
 * <p>Como en {@link Documents}, la petición en curso sobrevive a la
 * recreación (memoria del proceso) y a la muerte del proceso
 * ({@link #save}, {@link #restore}), y el resultado espera en un buzón a que
 * la app se suscriba. Un resultado sin petición pendiente se ignora.
 */
final class ActivityResults implements PlatformSource {

    static final String LAUNCH = "unbound.activity.launch";
    static final String SOURCE = "unbound.activity.result";
    static final int REQUEST = 0x5543;

    private static final String STATE_NAME = "com.neomambi.unbound.ui.launch.name";

    /** Una por proceso: la petición y el buzón sobreviven a la actividad. */
    static final ActivityResults INSTANCE = new ActivityResults();

    private final List<Emitter> open = new ArrayList<>();
    /** Nombre de la petición en curso, o {@code null}. */
    private String pending;
    private byte[] mailbox;

    private ActivityResults() {}

    static PlatformAction launchAction(Map<String, Function<Activity, Intent>> launchers) {
        return (activity, args, reply) -> {
            String name = decodeLaunch(args);
            Function<Activity, Intent> make = name == null ? null : launchers.get(name);
            Intent intent = make == null ? null : make.apply(activity);
            if (intent == null) {
                reply.unavailable();
                return;
            }
            synchronized (INSTANCE) {
                INSTANCE.pending = name;
            }
            try {
                activity.startActivityForResult(intent, REQUEST);
                reply.ok(new byte[0]);
            } catch (ActivityNotFoundException | SecurityException e) {
                synchronized (INSTANCE) {
                    INSTANCE.pending = null;
                }
                reply.unavailable();
            }
        };
    }

    /** Nombre de {@code 1 nombre:utf8}, o {@code null} si no cuadra. */
    static String decodeLaunch(byte[] args) {
        if (args.length < 2 || args[0] != 1) {
            return null;
        }
        return new String(args, 1, args.length - 1, StandardCharsets.UTF_8);
    }

    static byte[] encode(String name, int resultCode) {
        byte[] n = name.getBytes(StandardCharsets.UTF_8);
        return ByteBuffer.allocate(5 + n.length).order(ByteOrder.LITTLE_ENDIAN)
                .put((byte) 1).putInt(resultCode).put(n).array();
    }

    /** {@code onActivityResult}: {@code true} si era de esta orden. */
    static boolean onActivityResult(int requestCode, int resultCode) {
        if (requestCode != REQUEST) {
            return false;
        }
        String name;
        synchronized (INSTANCE) {
            name = INSTANCE.pending;
            INSTANCE.pending = null;
        }
        if (name != null) {
            INSTANCE.deliver(encode(name, resultCode));
        }
        return true;
    }

    /** {@code onSaveInstanceState}: la petición en curso, si la hay. */
    static void save(Bundle out) {
        synchronized (INSTANCE) {
            if (INSTANCE.pending != null) {
                out.putString(STATE_NAME, INSTANCE.pending);
            }
        }
    }

    /** {@code onCreate} en un proceso nuevo: recupera la petición en curso. */
    static void restore(Bundle saved) {
        String name = saved == null ? null : saved.getString(STATE_NAME);
        if (name == null) {
            return;
        }
        synchronized (INSTANCE) {
            if (INSTANCE.pending == null) {
                INSTANCE.pending = name;
            }
        }
    }

    private void deliver(byte[] payload) {
        List<Emitter> to;
        synchronized (this) {
            if (open.isEmpty()) {
                mailbox = payload;
                return;
            }
            to = new ArrayList<>(open);
        }
        for (Emitter e : to) {
            e.data(payload);
        }
    }

    @Override
    public AutoCloseable start(Context ctx, byte[] args, Emitter out) {
        byte[] waiting;
        synchronized (this) {
            open.add(out);
            waiting = mailbox;
            mailbox = null;
        }
        if (waiting != null) {
            out.data(waiting);
        }
        return () -> {
            synchronized (this) {
                open.remove(out);
            }
        };
    }
}
