package com.neomambi.unbound.ui;

import android.content.ClipData;
import android.content.ClipboardManager;
import android.widget.Toast;
import java.nio.charset.StandardCharsets;
import java.util.HashMap;
import java.util.Map;

/** Órdenes genéricas que ofrece todo anfitrión. */
final class BuiltinActions {
    /** {@code 0 corto | 1 largo} y el texto en UTF-8. */
    static final String TOAST = "unbound.toast";
    /** {@code etiqueta:cadena texto:cadena} ({@code n:u32 utf8[n]} cada una). */
    static final String CLIPBOARD = "unbound.clipboard.copy";
    /**
     * Sin argumentos: quita el foco y oculta el teclado, como
     * {@code LocalFocusManager.clearFocus()} seguido de
     * {@code LocalSoftwareKeyboardController.hide()} en Compose.
     */
    static final String CLEAR_FOCUS = "unbound.focus.clear";

    private BuiltinActions() {}

    static Map<String, PlatformAction> with(Map<String, PlatformAction> app) {
        Map<String, PlatformAction> all = new HashMap<>();
        all.put(TOAST, (activity, args, reply) -> {
            if (args.length < 1 || args[0] > 1) {
                reply.unavailable();
                return;
            }
            String text = new String(args, 1, args.length - 1, StandardCharsets.UTF_8);
            Toast.makeText(activity, text, args[0] == 1 ? Toast.LENGTH_LONG : Toast.LENGTH_SHORT).show();
            reply.ok(new byte[0]);
        });
        all.put(CLIPBOARD, (activity, args, reply) -> {
            String[] parts = strings(args, 2);
            ClipboardManager cm = activity.getSystemService(ClipboardManager.class);
            if (parts == null || cm == null) {
                reply.unavailable();
                return;
            }
            cm.setPrimaryClip(ClipData.newPlainText(parts[0], parts[1]));
            reply.ok(new byte[0]);
        });
        all.put(CLEAR_FOCUS, (activity, args, reply) -> {
            if (args.length != 0) {
                reply.unavailable();
                return;
            }
            android.view.View focused = activity.getCurrentFocus();
            android.view.inputmethod.InputMethodManager imm =
                    activity.getSystemService(android.view.inputmethod.InputMethodManager.class);
            if (imm != null) {
                imm.hideSoftInputFromWindow(activity.getWindow().getDecorView().getWindowToken(), 0);
            }
            if (focused != null) {
                focused.clearFocus();
            }
            reply.ok(new byte[0]);
        });
        all.put(Documents.OPEN, Documents.openAction());
        // Las de la app pueden sustituir a las genéricas.
        all.putAll(app);
        return all;
    }

    /**
     * Exactamente {@code count} cadenas {@code n:u32 utf8[n]} seguidas, o
     * {@code null} si el formato no cuadra.
     */
    static String[] strings(byte[] b, int count) {
        String[] out = new String[count];
        int pos = 0;
        for (int i = 0; i < count; i++) {
            if (b.length - pos < 4) {
                return null;
            }
            long n = (b[pos] & 0xffL) | (b[pos + 1] & 0xffL) << 8 | (b[pos + 2] & 0xffL) << 16
                    | (b[pos + 3] & 0xffL) << 24;
            pos += 4;
            if (n > b.length - pos) {
                return null;
            }
            out[i] = new String(b, pos, (int) n, StandardCharsets.UTF_8);
            pos += (int) n;
        }
        return pos == b.length ? out : null;
    }
}
