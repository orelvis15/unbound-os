// SPDX-License-Identifier: GPL-3.0-or-later
package com.neomambi.unbound.ui;

import android.app.Activity;
import android.content.Context;
import android.content.pm.PackageManager;

import java.io.ByteArrayOutputStream;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;

/**
 * Pedir permisos de ejecución, como
 * {@code rememberLauncherForActivityResult(ActivityResultContracts.RequestMultiplePermissions())}
 * de Compose.
 *
 * <p>La orden {@link #REQUEST} ({@code 1 n:u16 (largo:u16 utf8)*}) hace lo que
 * {@code RequestMultiplePermissions}:
 *
 * <ul>
 *   <li>si todos están concedidos responde {@code ok(1 GRANTED)} sin abrir nada
 *       ({@code getSynchronousResult});
 *   <li>si no, pide la lista entera con {@code requestPermissions} (el sistema
 *       solo pregunta por los que faltan) y responde {@code ok(1 ASKED)}.
 * </ul>
 *
 * <p>El resultado llega por la fuente {@link #SOURCE} como
 * {@code 1 n:u16 (concedido:u8 largo:u16 utf8)*}. Con {@code n = 0} el sistema
 * interrumpió la petición: por ejemplo, porque ya había otra en curso.
 *
 * <p>El sistema entrega el resultado a la actividad aunque se haya recreado o
 * el proceso haya muerto. Por eso no hay estado que guardar: cualquier
 * resultado con el código de esta orden es de una petición de la app. Si la
 * app aún no está suscrita, espera en un buzón.
 */
final class Permissions implements PlatformSource {

    static final String REQUEST = "unbound.permission.request";
    static final String SOURCE = "unbound.permission.result";
    static final int REQUEST_CODE = 0x5543;

    static final int GRANTED = 0;
    static final int ASKED = 1;

    /** Una por proceso: el buzón sobrevive a la actividad. */
    static final Permissions INSTANCE = new Permissions();

    private final List<Emitter> open = new ArrayList<>();
    private final List<byte[]> mailbox = new ArrayList<>();

    private Permissions() {}

    static PlatformAction requestAction() {
        return (activity, args, reply) -> {
            String[] perms = decode(args);
            if (perms == null) {
                reply.unavailable();
                return;
            }
            boolean all = true;
            for (String p : perms) {
                if (activity.checkSelfPermission(p) != PackageManager.PERMISSION_GRANTED) {
                    all = false;
                    break;
                }
            }
            if (all) {
                reply.ok(new byte[] {1, GRANTED});
                return;
            }
            activity.requestPermissions(perms, REQUEST_CODE);
            reply.ok(new byte[] {1, ASKED});
        };
    }

    /** Lista de {@code 1 n:u16 (largo:u16 utf8)*}, o {@code null} si no cuadra. */
    static String[] decode(byte[] args) {
        if (args.length < 3 || args[0] != 1) {
            return null;
        }
        int n = (args[1] & 0xff) | (args[2] & 0xff) << 8;
        if (n == 0) {
            return null;
        }
        String[] out = new String[n];
        int i = 3;
        for (int k = 0; k < n; k++) {
            if (i + 2 > args.length) {
                return null;
            }
            int len = (args[i] & 0xff) | (args[i + 1] & 0xff) << 8;
            i += 2;
            if (len == 0 || i + len > args.length) {
                return null;
            }
            out[k] = new String(args, i, len, StandardCharsets.UTF_8);
            i += len;
        }
        return i == args.length ? out : null;
    }

    /** {@code 1 n:u16 (concedido:u8 largo:u16 utf8)*}. */
    static byte[] encode(String[] permissions, int[] results) {
        ByteArrayOutputStream o = new ByteArrayOutputStream();
        int n = permissions == null || results == null ? 0 : Math.min(permissions.length, results.length);
        o.write(1);
        o.write(n & 0xff);
        o.write(n >>> 8 & 0xff);
        for (int k = 0; k < n; k++) {
            byte[] b = permissions[k].getBytes(StandardCharsets.UTF_8);
            o.write(results[k] == PackageManager.PERMISSION_GRANTED ? 1 : 0);
            o.write(b.length & 0xff);
            o.write(b.length >>> 8 & 0xff);
            o.write(b, 0, b.length);
        }
        return o.toByteArray();
    }

    /** {@code onRequestPermissionsResult}: {@code true} si era de esta orden. */
    static boolean onRequestPermissionsResult(Activity activity, int requestCode, String[] permissions,
            int[] results) {
        if (requestCode != REQUEST_CODE) {
            return false;
        }
        INSTANCE.deliver(encode(permissions, results));
        return true;
    }

    private void deliver(byte[] payload) {
        List<Emitter> to;
        synchronized (this) {
            if (open.isEmpty()) {
                mailbox.add(payload);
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
        List<byte[]> waiting;
        synchronized (this) {
            open.add(out);
            waiting = new ArrayList<>(mailbox);
            mailbox.clear();
        }
        for (byte[] p : waiting) {
            out.data(p);
        }
        return () -> {
            synchronized (this) {
                open.remove(out);
            }
        };
    }
}
