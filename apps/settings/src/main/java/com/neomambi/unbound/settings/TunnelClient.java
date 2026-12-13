package com.neomambi.unbound.settings;

import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.content.ServiceConnection;
import android.os.IBinder;
import android.os.RemoteException;

import com.neomambi.unbound.common.IUnboundTunnel;
import com.neomambi.unbound.common.IUnboundTunnelListener;
import com.neomambi.unbound.common.Unbound;
import com.neomambi.unbound.common.TunnelStatus;

/** Conexión Binder con el servicio de túnel. */
final class TunnelClient {

    interface Callback {
        void onConnected();

        void onStatus(TunnelStatus status);
    }

    private final Context context;
    private final Callback callback;
    private IUnboundTunnel service;
    private boolean bound;

    private final IUnboundTunnelListener listener = new IUnboundTunnelListener.Stub() {
        @Override
        public void onStatus(TunnelStatus status) {
            callback.onStatus(status);
        }
    };

    private final ServiceConnection connection = new ServiceConnection() {
        @Override
        public void onServiceConnected(ComponentName name, IBinder binder) {
            service = IUnboundTunnel.Stub.asInterface(binder);
            try {
                if (service.getApiVersion() < 1) {
                    service = null;
                    return;
                }
                service.registerListener(listener);
            } catch (RemoteException e) {
                service = null;
                return;
            }
            callback.onConnected();
        }

        @Override
        public void onServiceDisconnected(ComponentName name) {
            service = null;
        }
    };

    TunnelClient(Context context, Callback callback) {
        this.context = context;
        this.callback = callback;
    }

    boolean bind() {
        Intent i = new Intent(Unbound.ACTION_BIND_TUNNEL).setPackage(Unbound.PKG_TUNNEL);
        bound = context.bindService(i, connection, Context.BIND_AUTO_CREATE);
        return bound;
    }

    void unbind() {
        if (service != null) {
            try {
                service.unregisterListener(listener);
            } catch (RemoteException ignored) {
                // servicio caído
            }
        }
        if (bound) {
            context.unbindService(connection);
            bound = false;
        }
        service = null;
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
