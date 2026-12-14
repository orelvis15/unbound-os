// SPDX-License-Identifier: GPL-3.0-or-later
package com.neomambi.unbound.mesh.ui;

import android.app.Activity;
import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.content.ServiceConnection;
import android.graphics.Bitmap;
import android.os.Handler;
import android.os.IBinder;
import android.os.Looper;
import android.os.RemoteException;
import android.util.Log;

import com.neomambi.unbound.common.IUnboundMesh;
import com.neomambi.unbound.common.IUnboundMeshListener;
import com.neomambi.unbound.common.Unbound;
import com.neomambi.unbound.ui.PlatformAction;
import com.neomambi.unbound.ui.PlatformSource;

import java.io.ByteArrayOutputStream;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import java.util.HashMap;
import java.util.Map;
import java.util.Set;
import java.util.concurrent.CopyOnWriteArraySet;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.ScheduledExecutorService;
import java.util.concurrent.TimeUnit;

/**
 * Puente de {@code rust/apps/mesh} con el servicio de malla: la parte fija y
 * sin lógica. Cada orden traduce sus argumentos a una llamada de
 * {@link IUnboundMesh} (versión 2) con su propia vinculación y devuelve el
 * resultado tal cual; qué mostrar lo decide la app. Las fuentes leen el
 * servicio como la app Java: al abrirse, cada vez que el servicio avisa, tras
 * cada orden y cada 2 s (pantalla principal) o 3 s (conversación), y solo
 * emiten si algo cambió.
 *
 * <p>No registra nunca el texto de los mensajes ni el de las tarjetas.
 */
public final class MeshBridge {

    static final String STATE = "unbound.mesh.state";
    static final String CONVERSATION = "unbound.mesh.conversation";

    static final String START = "unbound.mesh.start";
    static final String PERMISSIONS_CHANGED = "unbound.mesh.permissionsChanged";
    static final String DISCOVER = "unbound.mesh.discover";
    static final String RELAY = "unbound.mesh.relay";
    static final String ADD_CONTACT = "unbound.mesh.addContact";
    static final String CONFIRM_IDENTITY = "unbound.mesh.confirmIdentity";
    static final String REVOKE = "unbound.mesh.revoke";
    static final String PURGE = "unbound.mesh.purge";
    static final String SEND = "unbound.mesh.send";
    static final String IMAGE_PIXELS = "unbound.mesh.imagePixels";

    private static final String TAG = "UnboundMeshUi";
    private static final long BIND_TIMEOUT_MS = 10_000;
    private static final ExecutorService IO =
            Executors.newSingleThreadExecutor(r -> new Thread(r, "unbound-mesh-actions"));
    private static final ExecutorService DECODER =
            Executors.newSingleThreadExecutor(r -> new Thread(r, "unbound-image"));
    /** Fuentes abiertas: se vuelven a leer tras cada orden. */
    private static final Set<Poller> OPEN = new CopyOnWriteArraySet<>();

    /** Arranca el servicio (en primer plano si ya puede); lo inyecta la actividad. */
    interface Starter {
        void start(Context c);
    }

    /**
     * Decodifica una imagen con el códec del sistema; lo inyecta la
     * actividad. El QR lo lee después la pantalla en Rust.
     */
    interface ImageDecoder {
        /** {@code null} si la imagen es ilegible. */
        Bitmap decode(byte[] image);
    }

    private MeshBridge() {}

    static Map<String, PlatformSource> sources() {
        Map<String, PlatformSource> m = new HashMap<>();
        m.put(STATE, (ctx, args, out) -> open(ctx, out, 2_000, MeshBridge::snapshot));
        m.put(CONVERSATION, (ctx, args, out) -> {
            String contact = new String(args, StandardCharsets.UTF_8);
            return open(ctx, out, 3_000, s -> history(s.getConversationJson(contact)));
        });
        return m;
    }

    static Map<String, PlatformAction> actions(Starter starter, ImageDecoder images) {
        Map<String, PlatformAction> m = new HashMap<>();
        m.put(START, (activity, args, reply) -> {
            starter.start(activity);
            reply.ok(new byte[0]);
        });
        m.put(PERMISSIONS_CHANGED, (activity, args, reply) -> withService(activity, reply, s -> {
            s.permissionsChanged();
            return new byte[0];
        }));
        m.put(DISCOVER, (activity, args, reply) -> {
            if (args.length != 8) {
                reply.unavailable();
                return;
            }
            long until = le(args).getLong();
            withService(activity, reply, s -> {
                s.setDiscoveryEnabled(true, until);
                return new byte[0];
            });
        });
        m.put(RELAY, (activity, args, reply) -> {
            if (args.length != 17 || args[0] > 1) {
                reply.unavailable();
                return;
            }
            ByteBuffer b = le(args);
            boolean on = b.get() == 1;
            long quota = b.getLong();
            long expires = b.getLong();
            withService(activity, reply, s -> {
                s.allowRelay(on, quota, expires);
                return new byte[0];
            });
        });
        m.put(ADD_CONTACT, (activity, args, reply) -> {
            if (args.length < 1 || args[0] > 1) {
                reply.unavailable();
                return;
            }
            boolean asNew = args[0] == 1;
            String url = new String(args, 1, args.length - 1, StandardCharsets.UTF_8);
            withService(activity, reply, s -> {
                int r = asNew ? s.addContactAsNew(url) : s.addContact(url);
                return ByteBuffer.allocate(4).order(ByteOrder.LITTLE_ENDIAN).putInt(r).array();
            });
        });
        m.put(CONFIRM_IDENTITY, (activity, args, reply) -> withService(activity, reply, s -> {
            s.confirmIdentityChange(new String(args, StandardCharsets.UTF_8));
            return new byte[0];
        }));
        m.put(REVOKE, (activity, args, reply) -> withService(activity, reply, s -> {
            s.revokePeer(new String(args, StandardCharsets.UTF_8));
            return new byte[0];
        }));
        m.put(PURGE, (activity, args, reply) -> withService(activity, reply, s -> {
            s.purgeQueue();
            return new byte[0];
        }));
        m.put(SEND, (activity, args, reply) -> {
            Send send = Send.decode(args);
            if (send == null) {
                reply.unavailable();
                return;
            }
            withService(activity, reply, s -> {
                try {
                    String id = s.sendLocal(send.contact, send.body, send.ttl);
                    return flagged(0, id);
                } catch (IllegalArgumentException e) {
                    return flagged(1, "INVALID_ARGUMENT");
                } catch (IllegalStateException e) {
                    return flagged(1, reason(e.getMessage()));
                }
            });
        });
        m.put(IMAGE_PIXELS, (activity, args, reply) -> DECODER.execute(() -> {
            byte[] out = new byte[0];
            try {
                Bitmap img = images.decode(args);
                if (img != null) {
                    int w = img.getWidth();
                    int h = img.getHeight();
                    int[] argb = new int[w * h];
                    img.getPixels(argb, 0, w, 0, 0, w, h);
                    img.recycle();
                    out = pixels(w, h, argb);
                }
            } catch (RuntimeException | OutOfMemoryError e) {
                Log.w(TAG, "imagen ilegible: " + e.getClass().getSimpleName());
            }
            reply.ok(out);
        }));
        return m;
    }

    /**
     * Respuesta de {@link #IMAGE_PIXELS}: {@code 1 ancho:u32 alto:u32} y los
     * píxeles ARGB, cada uno en 4 bytes little-endian.
     */
    static byte[] pixels(int width, int height, int[] argb) {
        int n = width * height;
        ByteBuffer b = ByteBuffer.allocate(9 + 4 * n).order(ByteOrder.LITTLE_ENDIAN);
        b.put((byte) 1).putInt(width).putInt(height);
        b.asIntBuffer().put(argb, 0, n);
        return b.array();
    }

    /** Motivo de {@code IllegalStateException("MOTIVO: …")} del servicio. */
    static String reason(String message) {
        if (message == null || message.isEmpty()) {
            return "STORAGE";
        }
        int colon = message.indexOf(':');
        return colon > 0 ? message.substring(0, colon) : message;
    }

    static byte[] flagged(int flag, String text) {
        byte[] t = text.getBytes(StandardCharsets.UTF_8);
        byte[] out = new byte[1 + t.length];
        out[0] = (byte) flag;
        System.arraycopy(t, 0, out, 1, t.length);
        return out;
    }

    /** Argumentos de {@link #SEND}: {@code n:u16 contacto caducidad:i64 cuerpo}. */
    static final class Send {
        final String contact;
        final long ttl;
        final byte[] body;

        private Send(String contact, long ttl, byte[] body) {
            this.contact = contact;
            this.ttl = ttl;
            this.body = body;
        }

        static Send decode(byte[] a) {
            if (a.length < 2) {
                return null;
            }
            int n = (a[0] & 0xff) | (a[1] & 0xff) << 8;
            if (n == 0 || a.length < 2 + n + 8 + 1) {
                return null;
            }
            String contact = new String(a, 2, n, StandardCharsets.UTF_8);
            long ttl = le(Arrays.copyOfRange(a, 2 + n, 2 + n + 8)).getLong();
            return new Send(contact, ttl, Arrays.copyOfRange(a, 2 + n + 8, a.length));
        }
    }

    private static ByteBuffer le(byte[] b) {
        return ByteBuffer.wrap(b).order(ByteOrder.LITTLE_ENDIAN);
    }

    // ------------------------------------------------------------ fuentes

    interface Read {
        byte[] read(IUnboundMesh s) throws RemoteException;
    }

    /** Instantánea de la pantalla principal: {@code 1} y cinco cadenas {@code n:u32 utf8}. */
    static byte[] snapshot(IUnboundMesh s) throws RemoteException {
        return strings(s.getIdentityUrl(), s.getFingerprint(), s.listContactsJson(), s.getQueueStatsJson(),
                s.getStatusJson());
    }

    static byte[] strings(String... parts) {
        ByteArrayOutputStream o = new ByteArrayOutputStream();
        o.write(1);
        for (String p : parts) {
            byte[] b = (p == null ? "" : p).getBytes(StandardCharsets.UTF_8);
            o.write(b.length & 0xff);
            o.write(b.length >>> 8 & 0xff);
            o.write(b.length >>> 16 & 0xff);
            o.write(b.length >>> 24 & 0xff);
            o.write(b, 0, b.length);
        }
        return o.toByteArray();
    }

    /** Historial: {@code 1 json}. */
    static byte[] history(String json) {
        return flagged(1, json == null ? "[]" : json);
    }

    private static AutoCloseable open(Context ctx, PlatformSource.Emitter out, long period, Read read) {
        Poller p = new Poller(ctx.getApplicationContext(), out, period, read);
        p.open();
        return p::close;
    }

    /** Vinculación de una fuente: lee el servicio y emite solo los cambios. */
    private static final class Poller implements ServiceConnection {
        private final Context ctx;
        private final PlatformSource.Emitter out;
        private final long period;
        private final Read read;
        private final ScheduledExecutorService worker =
                Executors.newSingleThreadScheduledExecutor(r -> new Thread(r, "unbound-mesh-source"));
        private volatile IUnboundMesh service;
        private volatile boolean closed;
        // Solo en el hilo de trabajo.
        private byte[] last;
        private boolean lost;

        private final IUnboundMeshListener.Stub events = new IUnboundMeshListener.Stub() {
            @Override
            public void onMessage(String contactId, String messageId, byte[] body, long sentAt) {
                refresh();
            }

            @Override
            public void onMessageState(String messageId, int state) {
                refresh();
            }

            @Override
            public void onIdentityChanged(String contactId) {
                refresh();
            }

            @Override
            public void onPublicMessage(String peerId, String nickname, String text) {
                // La sala pública no se muestra aquí.
            }
        };

        Poller(Context ctx, PlatformSource.Emitter out, long period, Read read) {
            this.ctx = ctx;
            this.out = out;
            this.period = period;
            this.read = read;
        }

        void open() {
            boolean ok;
            try {
                ok = ctx.bindService(bindIntent(ctx), this, Context.BIND_AUTO_CREATE);
            } catch (SecurityException e) {
                ok = false;
            }
            if (!ok) {
                out.lost();
                return;
            }
            OPEN.add(this);
            worker.scheduleWithFixedDelay(this::poll, period, period, TimeUnit.MILLISECONDS);
        }

        void close() {
            closed = true;
            OPEN.remove(this);
            IUnboundMesh s = service;
            service = null;
            worker.execute(() -> {
                if (s != null) {
                    try {
                        s.unregisterListener(events);
                    } catch (RemoteException | RuntimeException ignored) {
                        // servicio caído
                    }
                }
            });
            worker.shutdown();
            try {
                ctx.unbindService(this);
            } catch (IllegalArgumentException ignored) {
                // nunca se vinculó
            }
        }

        void refresh() {
            if (!closed) {
                try {
                    worker.execute(this::poll);
                } catch (java.util.concurrent.RejectedExecutionException ignored) {
                    // cerrada mientras tanto
                }
            }
        }

        private void poll() {
            IUnboundMesh s = service;
            if (closed || s == null) {
                return;
            }
            byte[] now;
            try {
                now = read.read(s);
            } catch (RemoteException | RuntimeException e) {
                // Sin almacén (STORAGE) o servicio caído: no disponible.
                if (!lost) {
                    lost = true;
                    last = null;
                    out.lost();
                }
                return;
            }
            lost = false;
            if (!Arrays.equals(now, last)) {
                last = now;
                out.data(now);
            }
        }

        @Override
        public void onServiceConnected(ComponentName name, IBinder binder) {
            IUnboundMesh s = IUnboundMesh.Stub.asInterface(binder);
            worker.execute(() -> {
                if (closed) {
                    return;
                }
                try {
                    if (s.getApiVersion() < 2) {
                        out.lost();
                        return;
                    }
                    s.registerListener(events);
                } catch (RemoteException | RuntimeException e) {
                    out.lost();
                    return;
                }
                service = s;
                poll();
            });
        }

        @Override
        public void onServiceDisconnected(ComponentName name) {
            service = null;
            worker.execute(() -> {
                last = null;
                lost = true;
                out.lost();
            });
        }

        @Override
        public void onBindingDied(ComponentName name) {
            onServiceDisconnected(name);
        }

        @Override
        public void onNullBinding(ComponentName name) {
            onServiceDisconnected(name);
        }
    }

    private static Intent bindIntent(Context ctx) {
        return new Intent(Unbound.ACTION_BIND_MESH).setPackage(ctx.getPackageName());
    }

    /** Tras cada orden: las pantallas abiertas vuelven a leer, como {@code refresh()}. */
    private static void kick() {
        for (Poller p : OPEN) {
            p.refresh();
        }
    }

    // ------------------------------------------------------------ órdenes

    interface Call {
        byte[] run(IUnboundMesh service) throws RemoteException;
    }

    /**
     * Vincula el servicio, hace {@code call} fuera del hilo principal y
     * desvincula. Cualquier fallo responde {@code unavailable}.
     */
    static void withService(Activity activity, PlatformAction.Reply reply, Call call) {
        Context app = activity.getApplicationContext();
        Handler main = new Handler(Looper.getMainLooper());
        ServiceConnection conn = new ServiceConnection() {
            private boolean done;

            private void finish() {
                done = true;
                try {
                    app.unbindService(this);
                } catch (IllegalArgumentException ignored) {
                    // ya desvinculado
                }
            }

            @Override
            public void onServiceConnected(ComponentName name, IBinder binder) {
                if (done) {
                    return;
                }
                done = true;
                IUnboundMesh s = IUnboundMesh.Stub.asInterface(binder);
                IO.execute(() -> {
                    try {
                        reply.ok(call.run(s));
                    } catch (RemoteException | RuntimeException e) {
                        Log.w(TAG, "orden de la malla fallida: " + e.getClass().getSimpleName());
                        reply.unavailable();
                    } finally {
                        kick();
                        main.post(this::finish);
                    }
                });
            }

            @Override
            public void onServiceDisconnected(ComponentName name) {
                if (!done) {
                    reply.unavailable();
                    finish();
                }
            }

            @Override
            public void onBindingDied(ComponentName name) {
                onServiceDisconnected(name);
            }

            @Override
            public void onNullBinding(ComponentName name) {
                onServiceDisconnected(name);
            }
        };
        boolean bound;
        try {
            bound = app.bindService(bindIntent(app), conn, Context.BIND_AUTO_CREATE);
        } catch (SecurityException e) {
            bound = false;
        }
        if (!bound) {
            try {
                app.unbindService(conn);
            } catch (IllegalArgumentException ignored) {
                // no llegó a vincularse
            }
            reply.unavailable();
            return;
        }
        main.postDelayed(() -> conn.onServiceDisconnected(null), BIND_TIMEOUT_MS);
    }
}
