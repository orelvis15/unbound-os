// SPDX-License-Identifier: GPL-3.0-or-later
package com.neomambi.unbound.ref.intruder;

import android.app.Activity;
import android.app.Instrumentation;
import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.content.ServiceConnection;
import android.content.pm.PackageManager;
import android.os.Bundle;
import android.os.IBinder;
import android.os.Parcel;
import android.os.RemoteException;

import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicReference;

/**
 * R-05 (Parte II): una app sin la firma de Unbound intenta administrarlo.
 * Cada orden prueba una entrada y devuelve lo que ocurrió, sin interpretar:
 *
 * <ul>
 *   <li>{@code perm}: si tiene concedido el permiso CONTROL.</li>
 *   <li>{@code bind -e target tunnel|mesh}: enlazar el servicio de control;
 *       si llegara a enlazar, llama a {@code getApiVersion}, a
 *       {@code setMode} y a las órdenes de los puentes de Tor con el binder
 *       crudo.</li>
 *   <li>{@code consent}: abrir la actividad de consentimiento de la VPN.</li>
 *   <li>{@code broadcast -e action A}: difusión explícita al receptor de
 *       arranque del túnel con la acción A (vacía: sin acción).</li>
 *   <li>{@code vpn}: quitarle la VPN a Unbound, como hace cualquier app de
 *       VPN: {@code VpnService.prepare} y, si pide consentimiento, abrir el
 *       diálogo del sistema (NET-02, «revocar VPN»).</li>
 *   <li>{@code leak}: espera el binder del servicio de control que le pasa
 *       otra app que sí puede enlazarlo (el driver de pruebas, firmado como
 *       Unbound), como si se hubiera filtrado, y lo llama.</li>
 * </ul>
 */
public final class Intruder extends Instrumentation {

    private static final String PERMISSION = "com.neomambi.unbound.permission.CONTROL";
    private static final String PKG_TUNNEL = "com.neomambi.unbound.tunnel";
    private static final String PKG_MESH = "com.neomambi.unbound.mesh";
    private static final String TUNNEL_DESCRIPTOR = "com.neomambi.unbound.common.IUnboundTunnel";
    private static final String MESH_DESCRIPTOR = "com.neomambi.unbound.common.IUnboundMesh";

    private Bundle args;

    @Override
    public void onCreate(Bundle arguments) {
        args = arguments == null ? new Bundle() : arguments;
        start();
    }

    @Override
    public void onStart() {
        Bundle out = new Bundle();
        Context c = getContext();
        String cmd = args.getString("cmd", "");
        try {
            switch (cmd) {
                case "perm" -> out.putString("result",
                        c.checkSelfPermission(PERMISSION) == PackageManager.PERMISSION_GRANTED ? "granted" : "denied");
                case "bind" -> out.putString("result", bind(c, args.getString("target", "")));
                case "leak" -> out.putString("result", leak(c, args.getString("target", "tunnel")));
                case "vpn" -> {
                    Intent consent = android.net.VpnService.prepare(c);
                    if (consent == null) {
                        out.putString("result", "prepared");
                    } else {
                        c.startActivity(consent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
                        out.putString("result", "consent-requested");
                    }
                }
                case "consent" -> {
                    Intent i = new Intent("com.neomambi.unbound.action.VPN_CONSENT")
                            .setPackage(PKG_TUNNEL)
                            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
                    c.startActivity(i);
                    out.putString("result", "started");
                }
                case "broadcast" -> {
                    String action = args.getString("action", "");
                    Intent i = new Intent().setComponent(new ComponentName(PKG_TUNNEL, PKG_TUNNEL + ".BootReceiver"));
                    if (!action.isEmpty()) {
                        i.setAction(action);
                    }
                    c.sendBroadcast(i);
                    out.putString("result", "sent");
                }
                default -> out.putString("result", "unknown " + cmd);
            }
        } catch (SecurityException e) {
            out.putString("result", "SecurityException");
        } catch (RuntimeException e) {
            out.putString("result", e.getClass().getSimpleName());
        }
        finish(Activity.RESULT_OK, out);
    }

    /** Acción de la difusión con el binder filtrado. */
    static final String ACTION_BINDER = "com.neomambi.unbound.ref.intruder.BINDER";

    private static String leak(Context c, String target) {
        AtomicReference<IBinder> got = new AtomicReference<>();
        CountDownLatch received = new CountDownLatch(1);
        android.os.HandlerThread t = new android.os.HandlerThread("intruder-leak");
        t.start();
        android.content.BroadcastReceiver r = new android.content.BroadcastReceiver() {
            @Override
            public void onReceive(Context ctx, Intent intent) {
                Bundle b = intent.getExtras();
                got.set(b == null ? null : b.getBinder("binder"));
                received.countDown();
            }
        };
        c.registerReceiver(r, new android.content.IntentFilter(ACTION_BINDER), null,
                new android.os.Handler(t.getLooper()), Context.RECEIVER_EXPORTED);
        android.util.Log.i("UnboundIntruder", "esperando binder");
        try {
            if (!received.await(30, TimeUnit.SECONDS) || got.get() == null) {
                return "no-binder";
            }
            return "got;" + (target.equals("mesh") ? callMesh(got.get()) : call(got.get()));
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
            return "interrupted";
        } finally {
            c.unregisterReceiver(r);
            t.quitSafely();
        }
    }

    private static String bind(Context c, String target) {
        Intent i = switch (target) {
            case "tunnel" -> new Intent("com.neomambi.unbound.action.BIND_TUNNEL").setPackage(PKG_TUNNEL);
            case "mesh" -> new Intent("com.neomambi.unbound.action.BIND_MESH").setPackage(PKG_MESH);
            default -> throw new IllegalArgumentException(target);
        };
        AtomicReference<IBinder> got = new AtomicReference<>();
        CountDownLatch connected = new CountDownLatch(1);
        ServiceConnection conn = new ServiceConnection() {
            @Override
            public void onServiceConnected(ComponentName name, IBinder service) {
                got.set(service);
                connected.countDown();
            }

            @Override
            public void onServiceDisconnected(ComponentName name) {}
        };
        if (!c.bindService(i, conn, Context.BIND_AUTO_CREATE)) {
            return "not-bound";
        }
        try {
            if (!connected.await(8, TimeUnit.SECONDS) || got.get() == null) {
                return "no-connection";
            }
            // Enlazado (no debería): ¿atiende las llamadas?
            if (!target.equals("tunnel")) {
                return "bound";
            }
            return "bound;" + call(got.get());
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
            return "interrupted";
        } finally {
            c.unbindService(conn);
        }
    }

    /**
     * Malla, con el binder crudo: getApiVersion (1) no pide permiso;
     * getFingerprint (8) y sendLocal (2) deben lanzar SecurityException
     * (firma distinta), antes de mirar los argumentos.
     */
    private static String callMesh(IBinder b) {
        StringBuilder sb = new StringBuilder();
        for (int n : new int[] {1, 8, 2}) {
            Parcel data = Parcel.obtain();
            Parcel reply = Parcel.obtain();
            try {
                data.writeInterfaceToken(MESH_DESCRIPTOR);
                if (n == 2) {
                    data.writeString("00");
                    data.writeByteArray(new byte[] {1});
                    data.writeLong(1_000L);
                }
                b.transact(IBinder.FIRST_CALL_TRANSACTION + n - 1, data, reply, 0);
                reply.readException();
                sb.append("call").append(n).append("=ok;");
            } catch (SecurityException e) {
                sb.append("call").append(n).append("=SecurityException;");
            } catch (RemoteException | RuntimeException e) {
                sb.append("call").append(n).append('=').append(e.getClass().getSimpleName()).append(';');
            } finally {
                data.recycle();
                reply.recycle();
            }
        }
        return sb.toString();
    }

    /**
     * Túnel, con el binder crudo: getApiVersion (1), setMode (2) y los puentes
     * de Tor: setTorBridges (10), clearTorBridges (11), getTorBridges (12) y
     * getTorBridgeState (13).
     */
    private static String call(IBinder b) {
        StringBuilder sb = new StringBuilder();
        for (int code : new int[] {1, 2, 10, 11, 12, 13}) {
            Parcel data = Parcel.obtain();
            Parcel reply = Parcel.obtain();
            try {
                data.writeInterfaceToken(TUNNEL_DESCRIPTOR);
                if (code == 2) {
                    data.writeInt(3); // modo
                    data.writeLong(0); // sin nonce de consentimiento
                } else if (code == 10) {
                    data.writeString("192.0.2.66:443 4352E58420E68F5E40BF7C74FADDCCD9D1349413");
                }
                b.transact(IBinder.FIRST_CALL_TRANSACTION + code - 1, data, reply, 0);
                reply.readException();
                sb.append("call").append(code).append("=ok;");
            } catch (SecurityException e) {
                sb.append("call").append(code).append("=SecurityException;");
            } catch (RemoteException | RuntimeException e) {
                sb.append("call").append(code).append('=').append(e.getClass().getSimpleName()).append(';');
            } finally {
                data.recycle();
                reply.recycle();
            }
        }
        return sb.toString();
    }
}
