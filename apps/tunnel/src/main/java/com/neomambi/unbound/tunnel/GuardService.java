// SPDX-License-Identifier: GPL-3.0-or-later
package com.neomambi.unbound.tunnel;

import android.app.AlarmManager;
import android.app.PendingIntent;
import android.app.Service;
import android.content.Intent;
import android.net.VpnService;
import android.os.Binder;
import android.os.Handler;
import android.os.IBinder;
import android.os.Looper;
import android.os.Parcel;
import android.os.RemoteException;
import android.os.SystemClock;
import android.util.Log;

import java.util.ArrayDeque;

/**
 * Vigía del túnel, en su propio proceso ({@code :guard}).
 *
 * <p>Si el proceso del túnel muere sin pararse (lo mata el sistema por falta
 * de memoria, un fallo del motor), Android 15 no siempre lo vuelve a
 * arrancar aunque el servicio sea {@code START_STICKY}: al cerrarse la
 * interfaz, la VPN del sistema se desvincula del servicio contra un proceso
 * ya muerto, {@code ActiveServices.removeConnectionLocked} recibe
 * {@code DeadObjectException} y {@code serviceProcessGoneLocked} saca el
 * servicio del proceso antes de que {@code killServicesLocked} programe el
 * reinicio. El registro queda huérfano ({@code app=null},
 * {@code startRequested=true}) y el túnel no vuelve hasta que algo lo
 * arranque. El bloqueo sigue (no hay fugas), pero el teléfono se queda sin
 * red (NET-02, R-10).
 *
 * <p>El túnel se vincula a este servicio al crearse y le pasa una ficha; el
 * vigía se suscribe a su muerte. Si muere sin haberla soltado (una parada
 * normal la suelta en {@code onDestroy}), vuelve a arrancar el túnel, como
 * hace {@link BootReceiver}, solo si esta app sigue siendo la VPN preparada.
 * Android lo permite en segundo plano a la app con {@code OP_ACTIVATE_VPN}
 * ({@code REASON_OP_ACTIVATE_VPN}).
 */
public final class GuardService extends Service {

    private static final String TAG = "UnboundGuard";
    static final int WATCH = IBinder.FIRST_CALL_TRANSACTION;
    static final int RELEASE = IBinder.FIRST_CALL_TRANSACTION + 1;

    private final Handler main = new Handler(Looper.getMainLooper());
    private final RestartPolicy policy = new RestartPolicy();
    private IBinder watched;
    private IBinder.DeathRecipient recipient;

    private final Binder binder = new Binder() {
        @Override
        protected boolean onTransact(int code, Parcel data, Parcel reply, int flags) throws RemoteException {
            if (Binder.getCallingUid() != android.os.Process.myUid()) {
                return false;
            }
            switch (code) {
                case WATCH -> {
                    IBinder token = data.readStrongBinder();
                    main.post(() -> watch(token));
                    return true;
                }
                case RELEASE -> {
                    main.post(GuardService.this::release);
                    return true;
                }
                default -> {
                    return super.onTransact(code, data, reply, flags);
                }
            }
        }
    };

    @Override
    public IBinder onBind(Intent intent) {
        return binder;
    }

    private void watch(IBinder token) {
        release();
        if (token == null) {
            return;
        }
        IBinder.DeathRecipient r = () -> main.post(() -> died(token));
        try {
            token.linkToDeath(r, 0);
        } catch (RemoteException e) {
            // Ya muerto antes de suscribirse.
            died(token);
            return;
        }
        watched = token;
        recipient = r;
    }

    private void release() {
        if (watched != null) {
            watched.unlinkToDeath(recipient, 0);
        }
        watched = null;
        recipient = null;
    }

    private void died(IBinder token) {
        if (token != watched) {
            return; // soltada antes de morir: parada normal
        }
        watched = null;
        recipient = null;
        long delay = policy.delayFor(SystemClock.elapsedRealtime());
        Log.w(TAG, "el proceso del túnel murió sin pararse; rearranque en " + delay + " ms");
        if (VpnService.prepare(this) != null) {
            // Ya no es la VPN de este usuario (la cambió o la quitó): no se impone.
            Log.w(TAG, "sin rearranque: esta app ya no es la VPN preparada");
            return;
        }
        Intent tunnel = new Intent(this, TunnelService.class);
        if (delay > 0) {
            // Con una alarma: sin el túnel, este proceso no tiene clientes y
            // Android puede congelarlo antes de que venza un Handler.
            PendingIntent pi = PendingIntent.getForegroundService(this, 0, tunnel,
                    PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
            getSystemService(AlarmManager.class)
                    .set(AlarmManager.ELAPSED_REALTIME_WAKEUP, SystemClock.elapsedRealtime() + delay, pi);
            return;
        }
        try {
            startForegroundService(tunnel);
            Log.i(TAG, "túnel rearrancado");
        } catch (RuntimeException e) {
            Log.w(TAG, "no se pudo rearrancar el túnel: " + e.getClass().getSimpleName());
        }
    }

    /**
     * Rearranques seguidos: inmediatos hasta {@link #BURST} en
     * {@link #WINDOW_MS}; después, uno cada {@link #BACKOFF_MS}, para no
     * entrar en un bucle si el túnel muere nada más arrancar.
     */
    static final class RestartPolicy {
        static final int BURST = 3;
        static final long WINDOW_MS = 60_000;
        static final long BACKOFF_MS = 30_000;
        private final ArrayDeque<Long> recent = new ArrayDeque<>();

        long delayFor(long now) {
            while (!recent.isEmpty() && now - recent.peekFirst() >= WINDOW_MS) {
                recent.pollFirst();
            }
            long delay = recent.size() < BURST ? 0 : BACKOFF_MS;
            recent.addLast(now + delay);
            return delay;
        }
    }

    // ------------------------------------------------------------ cliente

    /** Lado del túnel: pasa la ficha al vigía. */
    static void watch(IBinder guard, IBinder token) {
        call(guard, WATCH, token, IBinder.FLAG_ONEWAY);
    }

    /**
     * Lado del túnel: parada normal, sin rearranque. Síncrona: cuando vuelve,
     * el vigía ya la tiene en cola antes que cualquier aviso de muerte.
     */
    static void release(IBinder guard) {
        call(guard, RELEASE, null, 0);
    }

    private static void call(IBinder guard, int code, IBinder token, int flags) {
        if (guard == null) {
            return;
        }
        Parcel data = Parcel.obtain();
        try {
            if (code == WATCH) {
                data.writeStrongBinder(token);
            }
            guard.transact(code, data, null, flags);
        } catch (RemoteException e) {
            Log.w(TAG, "vigía no disponible");
        } finally {
            data.recycle();
        }
    }
}
