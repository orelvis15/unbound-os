package com.neomambi.unbound.settings.ui;

import android.app.Activity;
import android.content.ActivityNotFoundException;
import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.content.ServiceConnection;
import android.os.Handler;
import android.os.IBinder;
import android.os.Looper;
import android.os.RemoteException;
import android.provider.Settings;
import android.util.Log;

import com.neomambi.unbound.common.IUnboundTunnel;
import com.neomambi.unbound.common.Unbound;
import com.neomambi.unbound.ui.PlatformAction;

import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.charset.StandardCharsets;
import java.util.Map;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/**
 * Órdenes del túnel de {@code rust/apps/settings} (APP-6). Sin decisiones:
 * cada una traduce sus argumentos a la llamada AIDL y devuelve el resultado
 * tal cual; qué mostrar lo decide la app. Cada orden se hace una sola vez y
 * con su propia vinculación, así una confirmación es exactamente un
 * {@code setMode}, aunque la pantalla se recree mientras tanto.
 */
final class TunnelActions {

    /** {@code modo:u8} → {@code código:i32} ({@code IUnboundTunnel.RESULT_*}). */
    static final String SET_MODE = "unbound.tunnel.setMode";
    /** → UTF-8 de {@code getDevicePublicKey()}; vacío si no hay clave. */
    static final String DEVICE_KEY = "unbound.tunnel.deviceKey";
    /** {@code importConfig(paquete)}: los argumentos son el paquete; resultado {@code código:i32}. */
    static final String IMPORT_CONFIG = "unbound.tunnel.importConfig";
    /** → {@code plan:i32 cuántos:i32 propios:UTF-8} ({@code IUnboundTunnel.BRIDGES_*}). */
    static final String BRIDGES = "unbound.tunnel.bridges";
    /** {@code líneas:UTF-8} → {@code motivo:i32 línea:i32} ({@code IUnboundTunnel.BRIDGE_*}). */
    static final String SET_BRIDGES = "unbound.tunnel.setBridges";
    /** → {@code código:i32}. */
    static final String CLEAR_BRIDGES = "unbound.tunnel.clearBridges";
    /** → {@code activado:u8} de {@code getMeshEgress()}; no disponible con un túnel anterior. */
    static final String MESH_EGRESS = "unbound.tunnel.meshEgress";
    /** {@code activado:u8} → {@code activado:u8} ya guardado ({@code setMeshEgress}). */
    static final String SET_MESH_EGRESS = "unbound.tunnel.setMeshEgress";
    static final String REQUEST_CONSENT = "unbound.tunnel.requestConsent";
    static final String OPEN_VPN_SETTINGS = "unbound.settings.openVpn";

    private static final String TAG = "UnboundActions";
    /** Sin conexión en este plazo, la orden se da por no atendida. */
    private static final long BIND_TIMEOUT_MS = 10_000;
    private static final ExecutorService IO =
            Executors.newSingleThreadExecutor(r -> new Thread(r, "unbound-actions"));

    private TunnelActions() {}

    static Map<String, PlatformAction> all() {
        return Map.of(
                SET_MODE, (activity, args, reply) -> {
                    if (args.length != 1 || args[0] < IUnboundTunnel.MODE_BLOCK || args[0] > IUnboundTunnel.MODE_LOCAL) {
                        reply.unavailable();
                        return;
                    }
                    int mode = args[0];
                    withService(activity, reply, s -> {
                        long nonce = s.requestModeChangeNonce();
                        int r = s.setMode(mode, nonce);
                        return ByteBuffer.allocate(4).order(ByteOrder.LITTLE_ENDIAN).putInt(r).array();
                    });
                },
                IMPORT_CONFIG, (activity, args, reply) -> withService(activity, reply, s -> {
                    int r = s.importConfig(args);
                    return ByteBuffer.allocate(4).order(ByteOrder.LITTLE_ENDIAN).putInt(r).array();
                }),
                DEVICE_KEY, (activity, args, reply) -> withService(activity, reply, s -> {
                    String key = s.getDevicePublicKey();
                    return key == null ? new byte[0] : key.getBytes(StandardCharsets.UTF_8);
                }),
                BRIDGES, (activity, args, reply) -> withService(activity, reply, s -> {
                    needBridges(s);
                    int[] state = s.getTorBridgeState();
                    byte[] own = s.getTorBridges().getBytes(StandardCharsets.UTF_8);
                    return ByteBuffer.allocate(8 + own.length).order(ByteOrder.LITTLE_ENDIAN)
                            .putInt(state[0]).putInt(state[1]).put(own).array();
                }),
                SET_BRIDGES, (activity, args, reply) -> withService(activity, reply, s -> {
                    needBridges(s);
                    int[] r = s.setTorBridges(new String(args, StandardCharsets.UTF_8));
                    return ByteBuffer.allocate(8).order(ByteOrder.LITTLE_ENDIAN).putInt(r[0]).putInt(r[1]).array();
                }),
                CLEAR_BRIDGES, (activity, args, reply) -> withService(activity, reply, s -> {
                    needBridges(s);
                    return ByteBuffer.allocate(4).order(ByteOrder.LITTLE_ENDIAN).putInt(s.clearTorBridges()).array();
                }),
                MESH_EGRESS, (activity, args, reply) -> withService(activity, reply, s -> {
                    needMeshEgress(s);
                    return new byte[] {(byte) (s.getMeshEgress() ? 1 : 0)};
                }),
                SET_MESH_EGRESS, (activity, args, reply) -> {
                    if (args.length != 1 || (args[0] != 0 && args[0] != 1)) {
                        reply.unavailable();
                        return;
                    }
                    boolean on = args[0] == 1;
                    withService(activity, reply, s -> {
                        needMeshEgress(s);
                        s.setMeshEgress(on);
                        return new byte[] {(byte) (s.getMeshEgress() ? 1 : 0)};
                    });
                },
                REQUEST_CONSENT, (activity, args, reply) ->
                        start(activity, new Intent(Unbound.ACTION_VPN_CONSENT).setPackage(Unbound.PKG_TUNNEL), reply),
                OPEN_VPN_SETTINGS, (activity, args, reply) ->
                        start(activity, new Intent(Settings.ACTION_VPN_SETTINGS), reply));
    }

    /** Un túnel anterior a la salida por la malla no la tiene. */
    private static void needMeshEgress(IUnboundTunnel s) throws RemoteException {
        if (s.getApiVersion() < 3) {
            throw new UnsupportedOperationException("túnel sin salida por la malla");
        }
    }

    /** Un túnel anterior a los puentes no tiene estas operaciones. */
    private static void needBridges(IUnboundTunnel s) throws RemoteException {
        if (s.getApiVersion() < 2) {
            throw new UnsupportedOperationException("túnel sin puentes propios");
        }
    }

    private static void start(Activity activity, Intent intent, PlatformAction.Reply reply) {
        try {
            activity.startActivity(intent);
            reply.ok(new byte[0]);
        } catch (ActivityNotFoundException | SecurityException e) {
            reply.unavailable();
        }
    }

    interface Call {
        byte[] run(IUnboundTunnel service) throws RemoteException;
    }

    /**
     * Vincula el servicio, hace {@code call} fuera del hilo principal y
     * desvincula. Cualquier fallo (vinculación rechazada, servicio muerto,
     * {@code RemoteException}, plazo vencido) responde {@code unavailable}.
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
                    // Ya desvinculado.
                }
            }

            @Override
            public void onServiceConnected(ComponentName name, IBinder binder) {
                if (done) {
                    return;
                }
                done = true;
                IUnboundTunnel s = IUnboundTunnel.Stub.asInterface(binder);
                IO.execute(() -> {
                    try {
                        reply.ok(call.run(s));
                    } catch (RemoteException | RuntimeException e) {
                        Log.w(TAG, "orden del túnel fallida", e);
                        reply.unavailable();
                    } finally {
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
        Intent intent = new Intent(Unbound.ACTION_BIND_TUNNEL).setPackage(Unbound.PKG_TUNNEL);
        boolean bound;
        try {
            bound = app.bindService(intent, conn, Context.BIND_AUTO_CREATE);
        } catch (SecurityException e) {
            bound = false;
        }
        if (!bound) {
            try {
                app.unbindService(conn);
            } catch (IllegalArgumentException ignored) {
                // No llegó a vincularse.
            }
            reply.unavailable();
            return;
        }
        // Solo cuenta la primera respuesta: si llega antes, esto no hace nada.
        main.postDelayed(() -> conn.onServiceDisconnected(null), BIND_TIMEOUT_MS);
    }
}
