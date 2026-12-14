package com.neomambi.unbound.ui;

import android.app.Activity;
import android.content.ActivityNotFoundException;
import android.content.Context;
import android.content.Intent;
import android.net.Uri;
import android.os.Bundle;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/**
 * Elegir un documento y leerlo, como
 * {@code rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument())}
 * de Compose.
 *
 * <p>La orden {@link #OPEN} ({@code 1 límite:u32 [tipo:utf8]}) abre el selector
 * ({@code ACTION_OPEN_DOCUMENT} con {@code CATEGORY_OPENABLE}) para el tipo MIME
 * dado ({@code image/*}, por ejemplo) o, sin tipo, para cualquiera, como la app
 * Java de ajustes.
 * Responde {@code ok} si se abrió. El resultado no es su respuesta: llega por
 * la fuente {@link #SOURCE} como {@code 1 estado:u8 datos}, con estos estados:
 *
 * <ul>
 *   <li>{@link #READ}: datos leídos, como mucho {@code límite} bytes;
 *   <li>{@link #CANCELLED}: sin documento;
 *   <li>{@link #TOO_LARGE}: más de {@code límite} bytes;
 *   <li>{@link #UNREADABLE}: no se pudo abrir ni leer.
 * </ul>
 *
 * <p>Así el resultado sobrevive a lo que el selector deja pasar por debajo,
 * como hace {@code ActivityResultRegistry}:
 *
 * <ul>
 *   <li>Si la actividad se recrea, la petición pendiente sigue en memoria del
 *       proceso.
 *   <li>Si el proceso muere, la petición vuelve con el estado guardado
 *       ({@link #save}, {@link #restore}).
 *   <li>El resultado espera en un buzón a que la app se suscriba.
 * </ul>
 *
 * <p>Un resultado con el código de petición pero sin petición pendiente se
 * ignora, como un código que el registro no conoce.
 */
final class Documents implements PlatformSource {

    static final String OPEN = "unbound.document.open";
    static final String SOURCE = "unbound.document.result";
    static final int REQUEST = 0x5542;

    static final int READ = 0;
    static final int CANCELLED = 1;
    static final int TOO_LARGE = 2;
    static final int UNREADABLE = 3;

    private static final String STATE_LIMIT = "com.neomambi.unbound.ui.document.limit";
    private static final ExecutorService IO =
            Executors.newSingleThreadExecutor(r -> new Thread(r, "unbound-documents"));

    /** Una por proceso: la petición y el buzón sobreviven a la actividad. */
    static final Documents INSTANCE = new Documents();

    private final List<Emitter> open = new ArrayList<>();
    /** Límite de la petición en curso, o -1. */
    private int pendingLimit = -1;
    private byte[] mailbox;

    private Documents() {}

    static PlatformAction openAction() {
        return (activity, args, reply) -> {
            int limit = decodeOpen(args);
            if (limit < 0) {
                reply.unavailable();
                return;
            }
            Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT)
                    .addCategory(Intent.CATEGORY_OPENABLE)
                    .setType(decodeType(args));
            synchronized (INSTANCE) {
                INSTANCE.pendingLimit = limit;
            }
            try {
                activity.startActivityForResult(intent, REQUEST);
                reply.ok(new byte[0]);
            } catch (ActivityNotFoundException | SecurityException e) {
                synchronized (INSTANCE) {
                    INSTANCE.pendingLimit = -1;
                }
                reply.unavailable();
            }
        };
    }

    /** Límite de {@code 1 límite:u32 [tipo]}, o -1 si los argumentos no cuadran. */
    static int decodeOpen(byte[] args) {
        if (args.length < 5 || args[0] != 1) {
            return -1;
        }
        long n = (args[1] & 0xffL) | (args[2] & 0xffL) << 8 | (args[3] & 0xffL) << 16 | (args[4] & 0xffL) << 24;
        return n > Integer.MAX_VALUE - 1 ? -1 : (int) n;
    }

    /** Tipo MIME tras el límite, o {@code *}{@code /*} si no hay. */
    static String decodeType(byte[] args) {
        return args.length > 5
                ? new String(args, 5, args.length - 5, java.nio.charset.StandardCharsets.UTF_8)
                : "*/*";
    }

    /** {@code onActivityResult}: {@code true} si era de esta orden. */
    static boolean onActivityResult(Activity activity, int requestCode, int resultCode, Intent data) {
        if (requestCode != REQUEST) {
            return false;
        }
        int limit;
        synchronized (INSTANCE) {
            limit = INSTANCE.pendingLimit;
            INSTANCE.pendingLimit = -1;
        }
        if (limit < 0) {
            return true;
        }
        Uri uri = resultCode == Activity.RESULT_OK && data != null ? data.getData() : null;
        if (uri == null) {
            INSTANCE.deliver(encode(CANCELLED, null));
            return true;
        }
        Context app = activity.getApplicationContext();
        IO.execute(() -> {
            byte[] payload;
            try (InputStream in = app.getContentResolver().openInputStream(uri)) {
                payload = in == null ? encode(UNREADABLE, null) : readLimited(in, limit);
            } catch (IOException | RuntimeException e) {
                payload = encode(UNREADABLE, null);
            }
            INSTANCE.deliver(payload);
        });
        return true;
    }

    /** {@code onSaveInstanceState}: la petición en curso, si la hay. */
    static void save(Bundle out) {
        synchronized (INSTANCE) {
            if (INSTANCE.pendingLimit >= 0) {
                out.putInt(STATE_LIMIT, INSTANCE.pendingLimit);
            }
        }
    }

    /** {@code onCreate} en un proceso nuevo: recupera la petición en curso. */
    static void restore(Bundle saved) {
        if (saved == null || !saved.containsKey(STATE_LIMIT)) {
            return;
        }
        synchronized (INSTANCE) {
            if (INSTANCE.pendingLimit < 0) {
                INSTANCE.pendingLimit = saved.getInt(STATE_LIMIT);
            }
        }
    }

    /**
     * Lee como mucho {@code limit} bytes: {@code 1 READ datos}, o
     * {@code 1 TOO_LARGE} en cuanto haya uno más.
     */
    static byte[] readLimited(InputStream in, int limit) throws IOException {
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        out.write(1);
        out.write(READ);
        byte[] buf = new byte[8192];
        long total = 0;
        int n;
        while ((n = in.read(buf)) != -1) {
            total += n;
            if (total > limit) {
                return encode(TOO_LARGE, null);
            }
            out.write(buf, 0, n);
        }
        return out.toByteArray();
    }

    static byte[] encode(int status, byte[] data) {
        int len = data == null ? 0 : data.length;
        byte[] out = new byte[2 + len];
        out[0] = 1;
        out[1] = (byte) status;
        if (len > 0) {
            System.arraycopy(data, 0, out, 2, len);
        }
        return out;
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
