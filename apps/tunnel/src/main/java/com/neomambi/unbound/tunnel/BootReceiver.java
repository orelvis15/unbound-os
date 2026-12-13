package com.neomambi.unbound.tunnel;

import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.net.VpnService;

/**
 * Arranque temprano: impone el bloqueo y levanta el túnel en cuanto el
 * usuario arranca, incluso durante Direct Boot (NET-01).
 */
public final class BootReceiver extends BroadcastReceiver {
    @Override
    public void onReceive(Context context, Intent intent) {
        Lockdown.apply(context);
        if (VpnService.prepare(context) == null) {
            TunnelService.start(context);
        }
    }
}
