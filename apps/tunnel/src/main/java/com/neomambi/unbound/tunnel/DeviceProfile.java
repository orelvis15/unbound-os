package com.neomambi.unbound.tunnel;

import android.app.ActivityManager;
import android.content.Context;

import com.neomambi.unbound.tunnel.core.Core;

/**
 * Perfil del teléfono para ajustar el consumo (docs/DISPOSITIVOS.md). Un
 * teléfono es "de poca memoria" si la imagen es una variante lite de Unbound
 * OS (ro.unbound.profile=lite), si Android lo declara así (Android Go,
 * ro.config.low_ram) o si tiene 3 GB de RAM o menos.
 */
final class DeviceProfile {


    private DeviceProfile() {}

    /** Lee lo que sabe Android; la regla está en {@code ServiceRuleSet#lowMemory}. */
    static boolean lowMemory(Context context) {
        String profile = systemProperty("ro.unbound.profile");
        ActivityManager am = context.getSystemService(ActivityManager.class);
        boolean lowRam = false;
        long total = 0;
        if (am != null) {
            lowRam = am.isLowRamDevice();
            ActivityManager.MemoryInfo info = new ActivityManager.MemoryInfo();
            am.getMemoryInfo(info);
            total = info.totalMem;
        }
        return Core.rules().lowMemory(profile, am != null, lowRam, total);
    }

    /** Lectura de una propiedad del sistema; null en Android de fábrica si no se permite. */
    @android.annotation.SuppressLint("PrivateApi")
    private static String systemProperty(String key) {
        try {
            Class<?> c = Class.forName("android.os.SystemProperties");
            return (String) c.getMethod("get", String.class).invoke(null, key);
        } catch (ReflectiveOperationException | RuntimeException e) {
            return null;
        }
    }
}
