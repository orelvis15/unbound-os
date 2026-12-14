package com.neomambi.unbound.tunnel;

import android.os.RemoteCallbackList;
import android.os.RemoteException;

import com.neomambi.unbound.common.IUnboundTunnelListener;
import com.neomambi.unbound.common.TunnelStatus;

/**
 * Suscriptores al estado del túnel, de todo el proceso. No dependen de que
 * {@link TunnelService} esté en marcha: quien se suscribe con el servicio
 * parado recibe el estado en cuanto arranca, y al pararse el servicio se
 * avisa del estado «detenido» en vez de dejar a los suscriptores sin
 * noticias. (Antes la lista era del servicio: una suscripción hecha con el
 * servicio parado se perdía y la pantalla no veía el cambio de modo.)
 */
final class StatusListeners {

    private static final RemoteCallbackList<IUnboundTunnelListener> LIST = new RemoteCallbackList<>();

    private StatusListeners() {}

    static void register(IUnboundTunnelListener l) {
        LIST.register(l);
    }

    static void unregister(IUnboundTunnelListener l) {
        LIST.unregister(l);
    }

    /** {@code beginBroadcast} no admite difusiones simultáneas: una cada vez. */
    static synchronized void broadcast(TunnelStatus s) {
        int n = LIST.beginBroadcast();
        try {
            for (int i = 0; i < n; i++) {
                try {
                    LIST.getBroadcastItem(i).onStatus(s);
                } catch (RemoteException ignored) {
                    // cliente desaparecido
                }
            }
        } finally {
            LIST.finishBroadcast();
        }
    }
}
