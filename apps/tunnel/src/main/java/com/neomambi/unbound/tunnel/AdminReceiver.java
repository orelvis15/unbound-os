package com.neomambi.unbound.tunnel;

import android.app.admin.DeviceAdminReceiver;
import android.content.Context;
import android.content.Intent;

/** Receptor de administración; solo se activa en el laboratorio. */
public final class AdminReceiver extends DeviceAdminReceiver {
    @Override
    public void onEnabled(Context context, Intent intent) {
        Lockdown.apply(context);
    }
}
