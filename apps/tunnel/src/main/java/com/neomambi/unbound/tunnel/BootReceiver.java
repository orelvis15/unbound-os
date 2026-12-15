package com.neomambi.unbound.tunnel;

import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.net.VpnService;
import android.util.Log;

import com.neomambi.unbound.tunnel.core.Core;

/**
 * Arranque temprano: impone el bloqueo y levanta el túnel en cuanto el
 * usuario arranca, incluso durante Direct Boot (NET-01).
 *
 * <p>Está exportado (lo exigen las difusiones del sistema), así que cualquier
 * app puede mandarle un intent explícito. Solo atiende las tres acciones de
 * su filtro, que son difusiones protegidas: únicamente el sistema puede
 * enviarlas (lint {@code UnsafeProtectedBroadcastReceiver}; R-05).
 */
public final class BootReceiver extends BroadcastReceiver {
    private static final String TAG = "UnboundBoot";

    @Override
    public void onReceive(Context context, Intent intent) {
        String action = intent.getAction();
        if (!Core.rules().isSystemBoot(action)) {
            Log.w(TAG, "difusión ignorada: " + (action == null ? "sin acción" : "acción ajena"));
            return;
        }
        Log.i(TAG, "arranque: " + action);
        Lockdown.apply(context);
        if (VpnService.prepare(context) == null) {
            TunnelService.start(context);
        }
    }
}
