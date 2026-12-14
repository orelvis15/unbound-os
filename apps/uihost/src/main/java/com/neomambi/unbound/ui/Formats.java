// SPDX-License-Identifier: GPL-3.0-or-later
package com.neomambi.unbound.ui;

import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.database.ContentObserver;
import android.os.Handler;
import android.os.Looper;
import android.provider.Settings;
import android.text.format.DateFormat;
import android.text.format.Formatter;

import java.io.ByteArrayOutputStream;
import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import java.util.Date;

/**
 * Textos que dependen del idioma y de los ajustes del sistema, hechos por el
 * propio Android para que coincidan con los de una app Java.
 *
 * <p>Fuente {@link #SOURCE} con argumentos {@code 1 n:u16 (tipo:u8 valor:i64)*}.
 * Emite {@code 1 n:u16 (largo:u16 utf8)*}, en el mismo orden, al suscribirse y
 * cada vez que cambian la hora, la zona horaria, el idioma o el formato de 12
 * o 24 horas. Tipos:
 *
 * <ul>
 *   <li>{@link #TIME}: hora del día de un instante en milisegundos, con
 *       {@code DateFormat.getTimeFormat(context)};
 *   <li>{@link #SHORT_FILE_SIZE}: tamaño en bytes, con
 *       {@code Formatter.formatShortFileSize(context, bytes)}.
 * </ul>
 */
final class Formats implements PlatformSource {

    static final String SOURCE = "unbound.format";
    static final int TIME = 1;
    static final int SHORT_FILE_SIZE = 2;

    /** Peticiones de {@code 1 n:u16 (tipo:u8 valor:i64)*}, o {@code null}. */
    static long[][] decode(byte[] args) {
        if (args.length < 3 || args[0] != 1) {
            return null;
        }
        int n = (args[1] & 0xff) | (args[2] & 0xff) << 8;
        if (args.length != 3 + 9 * n) {
            return null;
        }
        long[][] out = new long[n][2];
        for (int k = 0; k < n; k++) {
            int i = 3 + 9 * k;
            int kind = args[i] & 0xff;
            if (kind != TIME && kind != SHORT_FILE_SIZE) {
                return null;
            }
            long v = 0;
            for (int b = 7; b >= 0; b--) {
                v = v << 8 | (args[i + 1 + b] & 0xffL);
            }
            out[k][0] = kind;
            out[k][1] = v;
        }
        return out;
    }

    static byte[] format(Context ctx, long[][] requests) {
        java.text.DateFormat time = DateFormat.getTimeFormat(ctx);
        ByteArrayOutputStream o = new ByteArrayOutputStream();
        o.write(1);
        o.write(requests.length & 0xff);
        o.write(requests.length >>> 8 & 0xff);
        for (long[] r : requests) {
            String s = r[0] == TIME ? time.format(new Date(r[1])) : Formatter.formatShortFileSize(ctx, r[1]);
            byte[] b = s.getBytes(StandardCharsets.UTF_8);
            o.write(b.length & 0xff);
            o.write(b.length >>> 8 & 0xff);
            o.write(b, 0, b.length);
        }
        return o.toByteArray();
    }

    @Override
    public AutoCloseable start(Context ctx, byte[] args, Emitter out) {
        long[][] requests = decode(args);
        if (requests == null) {
            out.lost();
            return () -> {};
        }
        Handler main = new Handler(Looper.getMainLooper());
        byte[][] last = {null};
        Runnable emit = () -> {
            byte[] now = format(ctx, requests);
            if (!Arrays.equals(now, last[0])) {
                last[0] = now;
                out.data(now);
            }
        };
        BroadcastReceiver changes = new BroadcastReceiver() {
            @Override
            public void onReceive(Context c, Intent intent) {
                emit.run();
            }
        };
        IntentFilter filter = new IntentFilter();
        filter.addAction(Intent.ACTION_TIME_CHANGED);
        filter.addAction(Intent.ACTION_TIMEZONE_CHANGED);
        filter.addAction(Intent.ACTION_LOCALE_CHANGED);
        ctx.registerReceiver(changes, filter, null, main);
        ContentObserver clock = new ContentObserver(main) {
            @Override
            public void onChange(boolean selfChange) {
                emit.run();
            }
        };
        ctx.getContentResolver().registerContentObserver(
                Settings.System.getUriFor(Settings.System.TIME_12_24), false, clock);
        emit.run();
        return () -> {
            ctx.unregisterReceiver(changes);
            ctx.getContentResolver().unregisterContentObserver(clock);
        };
    }
}
