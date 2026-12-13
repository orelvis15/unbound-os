package com.neomambi.unbound.tunnel;

import android.app.ActivityManager;
import android.content.Context;

/**
 * Perfil del teléfono para ajustar el consumo (docs/DISPOSITIVOS.md). Un
 * teléfono es "de poca memoria" si la imagen es una variante lite de Unbound
 * OS (ro.unbound.profile=lite), si Android lo declara así (Android Go,
 * ro.config.low_ram) o si tiene 3 GB de RAM o menos.
 */
final class DeviceProfile {

    static final long LOW_MEMORY_BYTES = 3L * 1024 * 1024 * 1024;

    private DeviceProfile() {}

    static boolean lowMemory(Context context) {
        if ("lite".equals(systemProperty("ro.unbound.profile"))) {
            return true;
        }
        ActivityManager am = context.getSystemService(ActivityManager.class);
        if (am == null) {
            return false;
        }
        if (am.isLowRamDevice()) {
            return true;
        }
        ActivityManager.MemoryInfo info = new ActivityManager.MemoryInfo();
        am.getMemoryInfo(info);
        return info.totalMem > 0 && info.totalMem <= LOW_MEMORY_BYTES;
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
