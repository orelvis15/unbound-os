// SPDX-License-Identifier: GPL-3.0-or-later
package com.neomambi.unbound.settings.ui;

import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.content.ServiceConnection;
import android.os.Handler;
import android.os.IBinder;
import android.os.Looper;
import android.os.RemoteException;

import com.neomambi.unbound.common.IUnboundMesh;
import com.neomambi.unbound.common.ServiceLink;
import com.neomambi.unbound.common.Unbound;
import com.neomambi.unbound.ui.PlatformAction;
import com.neomambi.unbound.ui.PlatformSource;

import org.json.JSONArray;
import org.json.JSONObject;

import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.util.Arrays;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/**
 * Resumen de la malla local para Ajustes, como {@code MeshSection} de la app
 * Java: vinculado a UnboundMesh mientras la pantalla está iniciada y leído
 * cada 3 s. Sin decisiones: lo que se muestra lo decide la app.
 *
 * <p>Datos de {@link #SOURCE}: {@code 1 abrible:u8 0} sin servicio, o
 * {@code 1 abrible:u8 1 contactos:u32 propios:u32 deOtros:u32 bytes:i64
 * reenvío:u8} y detrás la salida por la malla: {@code 0} si el servicio no la
 * tiene, o {@code 1 activa:u8 cuota:i64 usado:i64 caduca:i64}.
 * {@code abrible} dice si hay app de mensajes que abrir. Solo se emite lo que
 * cambia. Las llamadas al servicio van fuera del hilo principal.
 */
final class MeshSummarySource implements PlatformSource {

    static final String SOURCE = "unbound.mesh.summary";
    /** Abre la app de mensajes locales. Sin argumentos. */
    static final String OPEN = "unbound.mesh.open";
    /**
     * {@code allowEgress}: argumentos {@code activado:u8 cuota:i64 duración_ms:i64};
     * el vencimiento lo pone el reloj de aquí. Resultado vacío.
     */
    static final String ALLOW_EGRESS = "unbound.mesh.allowEgress";
    /** Servicio sin salida por la malla (anterior, o con el protocolo en Java). */
    static final byte[] NO_EGRESS = {0};
    static final long POLL_MS = 3_000;

    private static final ExecutorService IO =
            Executors.newSingleThreadExecutor(r -> new Thread(r, "unbound-mesh-summary"));

    static byte[] unavailable(boolean launchable) {
        return new byte[] {1, (byte) (launchable ? 1 : 0), 0};
    }

    static byte[] summary(boolean launchable, int contacts, int own, int relay, long bytes, boolean relaying,
            byte[] egress) {
        return ByteBuffer.allocate(3 + 12 + 8 + 1 + egress.length).order(ByteOrder.LITTLE_ENDIAN)
                .put((byte) 1).put((byte) (launchable ? 1 : 0)).put((byte) 1)
                .putInt(contacts).putInt(own).putInt(relay).putLong(bytes)
                .put((byte) (relaying ? 1 : 0)).put(egress).array();
    }

    static byte[] egress(boolean active, long quota, long used, long expiresAt) {
        return ByteBuffer.allocate(2 + 24).order(ByteOrder.LITTLE_ENDIAN)
                .put((byte) 1).put((byte) (active ? 1 : 0))
                .putLong(quota).putLong(used).putLong(expiresAt).array();
    }

    /** De {@code getEgressJson}; cualquier fallo es «sin salida», no «sin servicio». */
    static byte[] egressOf(IUnboundMesh m) {
        try {
            if (m.getApiVersion() < 3) {
                return NO_EGRESS;
            }
            JSONObject e = new JSONObject(m.getEgressJson());
            if (!e.optBoolean("available")) {
                return NO_EGRESS;
            }
            return egress(e.optBoolean("active"), e.optLong("quota_bytes"), e.optLong("used_bytes"),
                    e.optLong("expires_at"));
        } catch (Exception e) {
            return NO_EGRESS;
        }
    }

    /** Lee el servicio como {@code MeshSection.refresh}. */
    static byte[] read(IUnboundMesh m, boolean launchable) {
        try {
            if (m == null || m.getApiVersion() < 1) {
                return unavailable(launchable);
            }
            JSONObject q = new JSONObject(m.getQueueStatsJson());
            int contacts = new JSONArray(m.listContactsJson()).length();
            return summary(launchable, contacts, q.optInt("ownItems"), q.optInt("relayItems"),
                    q.optLong("totalBytes"), q.optBoolean("relaying"), egressOf(m));
        } catch (Exception e) {
            return unavailable(launchable);
        }
    }

    static PlatformAction openAction() {
        return (activity, args, reply) -> {
            Intent i = activity.getPackageManager().getLaunchIntentForPackage(Unbound.PKG_MESH);
            if (args.length != 0 || i == null) {
                reply.unavailable();
                return;
            }
            try {
                activity.startActivity(i);
                reply.ok(new byte[0]);
            } catch (RuntimeException e) {
                reply.unavailable();
            }
        };
    }

    static PlatformAction allowEgressAction() {
        return (activity, args, reply) -> {
            if (args.length != 17 || (args[0] != 0 && args[0] != 1)) {
                reply.unavailable();
                return;
            }
            ByteBuffer b = ByteBuffer.wrap(args).order(ByteOrder.LITTLE_ENDIAN);
            boolean on = b.get() == 1;
            long quota = b.getLong();
            long duration = b.getLong();
            if (quota < 0 || duration < 0) {
                reply.unavailable();
                return;
            }
            Context app = activity.getApplicationContext();
            IO.execute(() -> {
                ServiceLink<IUnboundMesh> link = new ServiceLink<>(app, Unbound.ACTION_BIND_MESH,
                        Unbound.PKG_MESH, IUnboundMesh.Stub::asInterface);
                try {
                    IUnboundMesh m = link.get(10_000);
                    if (m == null || m.getApiVersion() < 3) {
                        reply.unavailable();
                        return;
                    }
                    m.allowEgress(on, on ? quota : 0, on ? System.currentTimeMillis() + duration : 0);
                    reply.ok(new byte[0]);
                } catch (RemoteException | RuntimeException e) {
                    reply.unavailable();
                } finally {
                    link.close();
                }
            });
        };
    }

    @Override
    public AutoCloseable start(Context ctx, byte[] args, Emitter out) {
        Context app = ctx.getApplicationContext();
        Handler main = new Handler(Looper.getMainLooper());
        boolean launchable = app.getPackageManager().getLaunchIntentForPackage(Unbound.PKG_MESH) != null;
        Object lock = new Object();
        IUnboundMesh[] mesh = {null};
        byte[][] last = {null};
        boolean[] closed = {false};

        Runnable refresh = () -> IO.execute(() -> {
            IUnboundMesh m;
            synchronized (lock) {
                if (closed[0]) {
                    return;
                }
                m = mesh[0];
            }
            byte[] b = read(m, launchable);
            synchronized (lock) {
                if (closed[0] || Arrays.equals(b, last[0])) {
                    return;
                }
                last[0] = b;
            }
            out.data(b);
        });
        Runnable poll = new Runnable() {
            @Override
            public void run() {
                refresh.run();
                main.postDelayed(this, POLL_MS);
            }
        };
        ServiceConnection conn = new ServiceConnection() {
            @Override
            public void onServiceConnected(ComponentName name, IBinder service) {
                synchronized (lock) {
                    mesh[0] = IUnboundMesh.Stub.asInterface(service);
                }
                refresh.run();
            }

            @Override
            public void onServiceDisconnected(ComponentName name) {
                synchronized (lock) {
                    mesh[0] = null;
                }
                refresh.run();
            }
        };
        boolean bound;
        try {
            bound = app.bindService(new Intent(Unbound.ACTION_BIND_MESH).setPackage(Unbound.PKG_MESH),
                    conn, Context.BIND_AUTO_CREATE);
        } catch (SecurityException e) {
            bound = false;
        }
        boolean wasBound = bound;
        main.post(poll);
        return () -> {
            synchronized (lock) {
                closed[0] = true;
                mesh[0] = null;
            }
            main.removeCallbacks(poll);
            if (wasBound) {
                try {
                    app.unbindService(conn);
                } catch (IllegalArgumentException ignored) {
                    // Ya desvinculado.
                }
            }
        };
    }
}
