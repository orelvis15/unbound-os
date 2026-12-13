package com.neomambi.unbound.tunnel;

import android.app.admin.DevicePolicyManager;
import android.content.ComponentName;
import android.content.Context;
import android.content.pm.ApplicationInfo;
import android.net.ConnectivityManager;
import android.os.Build;
import android.os.Process;
import android.os.UserManager;
import android.util.Log;

import java.lang.reflect.Method;
import java.util.Collections;

/**
 * Impone "VPN siempre activa" con "bloquear conexiones sin VPN" para este
 * paquete (§5.1 punto 2), por la vía disponible:
 * <ol>
 *   <li>Propietario del dispositivo (laboratorio con emulador de fábrica):
 *       API pública de DevicePolicyManager y restricciones de usuario.</li>
 *   <li>Aplicación privilegiada de la ROM con CONTROL_ALWAYS_ON_VPN: API
 *       oculta del sistema, permitida a aplicaciones firmadas con la clave de
 *       plataforma.</li>
 * </ol>
 * Si ninguna está disponible no se declara protección global (§5.1: no
 * basarse solo en el icono VPN): el estado informa lockdown=false.
 */
final class Lockdown {

    private static final String TAG = "UnboundLockdown";

    private Lockdown() {}

    static boolean apply(Context context) {
        String pkg = context.getPackageName();
        DevicePolicyManager dpm = context.getSystemService(DevicePolicyManager.class);
        if (dpm != null && dpm.isDeviceOwnerApp(pkg)) {
            ComponentName admin = new ComponentName(context, AdminReceiver.class);
            try {
                if (Build.VERSION.SDK_INT >= 29) {
                    dpm.setAlwaysOnVpnPackage(admin, pkg, true, Collections.emptySet());
                } else {
                    dpm.setAlwaysOnVpnPackage(admin, pkg, true); // Android 8–9: sin lista de excepciones
                }
                dpm.addUserRestriction(admin, UserManager.DISALLOW_CONFIG_VPN);
                dpm.addUserRestriction(admin, UserManager.DISALLOW_CONFIG_TETHERING);
                return true;
            } catch (Exception e) {
                Log.w(TAG, "no se pudo imponer el bloqueo como propietario");
                return false;
            }
        }
        ApplicationInfo ai = context.getApplicationInfo();
        boolean privileged = (ai.flags & ApplicationInfo.FLAG_SYSTEM) != 0;
        if (privileged) {
            return applyAsSystem(context, pkg);
        }
        return false;
    }

    /** Vía de la ROM: VpnManager#setAlwaysOnVpnPackageForUser (oculta). */
    private static boolean applyAsSystem(Context context, String pkg) {
        // Process.myUid() / PER_USER_RANGE (100000) es el id de usuario de Android.
        int userId = Process.myUid() / 100000;
        try {
            Object target;
            Class<?> cls;
            if (Build.VERSION.SDK_INT >= 31) {
                cls = Class.forName("android.net.VpnManager");
                target = context.getSystemService(cls);
            } else {
                cls = ConnectivityManager.class;
                target = context.getSystemService(ConnectivityManager.class);
            }
            Method m = cls.getMethod("setAlwaysOnVpnPackageForUser",
                    int.class, String.class, boolean.class, java.util.List.class);
            Object ok = m.invoke(target, userId, pkg, true, Collections.emptyList());
            return Boolean.TRUE.equals(ok);
        } catch (Exception e) {
            Log.w(TAG, "API de sistema no disponible");
            return false;
        }
    }
}
