package com.neomambi.unbound.launcher.ui;

import android.content.ActivityNotFoundException;
import android.content.ComponentName;
import android.content.Intent;
import android.content.pm.LauncherApps;
import android.os.UserHandle;
import android.os.UserManager;
import android.provider.Settings;
import android.util.Log;
import com.neomambi.unbound.ui.PlatformAction;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.charset.StandardCharsets;
import java.util.Map;

/**
 * Órdenes del lanzador. Argumentos de una app:
 * {@code paquete:cadena clase:cadena serie:u64}. Responden {@code [0]} si se
 * hizo y {@code [1]} si la actividad ya no existe o no se puede abrir (lo que
 * Launcher3 avisa con «No se instaló la aplicación.»).
 */
final class Launch {

    static final String START = "unbound.launcher.start";
    static final String APP_INFO = "unbound.launcher.appInfo";
    static final String HOME_SETTINGS = "unbound.launcher.homeSettings";

    private static final String TAG = "UnboundLauncher";

    private Launch() {}

    static Map<String, PlatformAction> all() {
        return Map.of(
                START, (activity, args, reply) -> {
                    Target t = Target.parse(activity, args);
                    if (t == null) {
                        reply.ok(new byte[] {1});
                        return;
                    }
                    try {
                        // Launcher3 (startActivitySafely): LauncherApps para la
                        // actividad principal de cualquier perfil.
                        activity.getSystemService(LauncherApps.class)
                                .startMainActivity(t.component, t.user, null, null);
                        reply.ok(new byte[] {0});
                    } catch (ActivityNotFoundException | SecurityException e) {
                        Log.w(TAG, "no se pudo abrir la actividad");
                        reply.ok(new byte[] {1});
                    }
                },
                APP_INFO, (activity, args, reply) -> {
                    Target t = Target.parse(activity, args);
                    if (t == null) {
                        reply.ok(new byte[] {1});
                        return;
                    }
                    try {
                        activity.getSystemService(LauncherApps.class)
                                .startAppDetailsActivity(t.component, t.user, null, null);
                        reply.ok(new byte[] {0});
                    } catch (ActivityNotFoundException | SecurityException e) {
                        reply.ok(new byte[] {1});
                    }
                },
                HOME_SETTINGS, (activity, args, reply) -> {
                    try {
                        activity.startActivity(new Intent(Settings.ACTION_HOME_SETTINGS));
                        reply.ok(new byte[] {0});
                    } catch (ActivityNotFoundException e) {
                        reply.ok(new byte[] {1});
                    }
                });
    }

    private record Target(ComponentName component, UserHandle user) {
        static Target parse(android.content.Context ctx, byte[] args) {
            try {
                ByteBuffer b = ByteBuffer.wrap(args).order(ByteOrder.LITTLE_ENDIAN);
                String pkg = string(b);
                String cls = string(b);
                long serial = b.getLong();
                if (b.hasRemaining()) {
                    return null;
                }
                UserHandle user = ctx.getSystemService(UserManager.class).getUserForSerialNumber(serial);
                return user != null ? new Target(new ComponentName(pkg, cls), user) : null;
            } catch (RuntimeException e) {
                return null;
            }
        }

        private static String string(ByteBuffer b) {
            int n = b.getInt();
            if (n < 0 || n > b.remaining()) {
                throw new IllegalArgumentException("cadena");
            }
            byte[] s = new byte[n];
            b.get(s);
            return new String(s, StandardCharsets.UTF_8);
        }
    }
}
