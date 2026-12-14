package com.neomambi.unbound.settings;

import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.content.ServiceConnection;
import android.os.Handler;
import android.os.IBinder;
import android.os.Looper;
import android.os.RemoteException;

import com.neomambi.unbound.common.IUnboundTunnel;
import com.neomambi.unbound.common.IUnboundTunnelListener;
import com.neomambi.unbound.common.TunnelStatus;
import com.neomambi.unbound.common.Unbound;

/**
 * Conexión Binder con el servicio de túnel.
 *
 * <p>Cada conexión tiene una época. Todas las llamadas al {@link Callback} se
 * hacen en el hilo principal, y un aviso de una conexión ya perdida se
 * descarta allí mismo: tras {@link Callback#onLost()} nada atrasado puede
 * volver a mostrar el estado anterior (Parte II §25, R-03).
 */
final class TunnelClient {

    interface Callback {
        void onConnected();

        void onStatus(TunnelStatus status);

        /** Se perdió el servicio: lo mostrado deja de estar verificado. */
        default void onLost() {}
    }

    private final Context context;
    private final Callback callback;
    private final Handler main = new Handler(Looper.getMainLooper());
    // Solo se tocan en el hilo principal.
    private IUnboundTunnel service;
    private IBinder binder;
    private IBinder.DeathRecipient death;
    private Listener listener;
    private int epoch;
    private boolean bound;

    /** Avisos de una conexión concreta. */
    private final class Listener extends IUnboundTunnelListener.Stub {
        private final int e;

        Listener(int e) {
            this.e = e;
        }

        @Override
        public void onStatus(TunnelStatus status) {
            main.post(() -> {
                if (e == epoch && service != null) {
                    callback.onStatus(status);
                }
            });
        }
    }

    private final ServiceConnection connection = new ServiceConnection() {
        @Override
        public void onServiceConnected(ComponentName name, IBinder b) {
            int e = ++epoch;
            IUnboundTunnel s = IUnboundTunnel.Stub.asInterface(b);
            Listener l = new Listener(e);
            IBinder.DeathRecipient d = () -> main.post(() -> lost(e));
            try {
                if (s.getApiVersion() < 1) {
                    lost(e);
                    return;
                }
                b.linkToDeath(d, 0);
                s.registerListener(l);
            } catch (RemoteException ex) {
                lost(e);
                return;
            }
            service = s;
            binder = b;
            death = d;
            listener = l;
            callback.onConnected();
        }

        @Override
        public void onServiceDisconnected(ComponentName name) {
            lost(epoch);
        }

        @Override
        public void onBindingDied(ComponentName name) {
            // El sistema no reconectará esta vinculación: se rehace.
            lost(epoch);
            if (bound) {
                context.unbindService(this);
                bound = false;
                bind();
            }
        }

        @Override
        public void onNullBinding(ComponentName name) {
            lost(epoch);
        }
    };

    TunnelClient(Context context, Callback callback) {
        this.context = context;
        this.callback = callback;
    }

    boolean bind() {
        Intent i = new Intent(Unbound.ACTION_BIND_TUNNEL).setPackage(Unbound.PKG_TUNNEL);
        bound = context.bindService(i, connection, Context.BIND_AUTO_CREATE);
        if (!bound) {
            // bindService pide liberar la conexión aunque devuelva false.
            try {
                context.unbindService(connection);
            } catch (IllegalArgumentException ignored) {
                // nunca registrada
            }
            callback.onLost();
        }
        return bound;
    }

    /** Hay una vinculación pedida (puede que aún sin conectar). */
    boolean isBound() {
        return bound;
    }

    void unbind() {
        detach();
        epoch++;
        if (bound) {
            context.unbindService(connection);
            bound = false;
        }
    }

    /** La conexión {@code e} se perdió; si ya hay otra más nueva, no se hace nada. */
    private void lost(int e) {
        if (e != epoch) {
            return;
        }
        detach();
        callback.onLost();
    }

    private void detach() {
        if (service != null && listener != null) {
            try {
                service.unregisterListener(listener);
            } catch (RemoteException | RuntimeException ignored) {
                // servicio caído
            }
        }
        if (binder != null && death != null) {
            try {
                binder.unlinkToDeath(death, 0);
            } catch (RuntimeException ignored) {
                // ya muerto
            }
        }
        service = null;
        binder = null;
        death = null;
        listener = null;
    }

    IUnboundTunnel service() {
        return service;
    }

    /** Cambio de modo en dos pasos: nonce de un uso y aplicación. */
    int setMode(int mode) throws RemoteException {
        if (service == null) {
            return -1;
        }
        long nonce = service.requestModeChangeNonce();
        return service.setMode(mode, nonce);
    }

    /** Intent de la actividad del túnel que pide el consentimiento VPN. */
    static Intent consentIntent() {
        return new Intent(Unbound.ACTION_VPN_CONSENT).setPackage(Unbound.PKG_TUNNEL);
    }
}
