package com.neomambi.unbound.launcher.ui;

import android.content.BroadcastReceiver;
import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.content.pm.LauncherActivityInfo;
import android.content.pm.LauncherApps;
import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.drawable.BitmapDrawable;
import android.graphics.drawable.Drawable;
import android.os.Handler;
import android.os.Looper;
import android.os.Process;
import android.os.UserHandle;
import android.os.UserManager;
import android.util.Log;
import com.neomambi.unbound.ui.ImageSource;
import com.neomambi.unbound.ui.PlatformSource;
import java.io.ByteArrayOutputStream;
import java.nio.charset.StandardCharsets;
import java.util.List;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/**
 * Fuente {@code unbound.launcher.apps}: las actividades de inicio de cada
 * perfil ({@code LauncherApps.getActivityList(null, perfil)}), sin ordenar ni
 * filtrar, como las recibe {@code LoaderTask} de Launcher3. Se vuelve a leer
 * entera con cada aviso de {@code LauncherApps.Callback} o de los perfiles.
 *
 * <pre>
 * datos  = 1 n:u32 perfil* m:u32 app*
 * perfil = serie:u64 señales:u8         (bit 0 propio, 1 desbloqueado, 2 en pausa)
 * app    = etiqueta:cadena paquete:cadena clase:cadena serie:u64 etiqueta_perfil:cadena
 * cadena = n:u32 utf8[n]
 * </pre>
 *
 * <p>{@code etiqueta_perfil} es {@code PackageManager.getUserBadgedLabel}
 * (p. ej. «Trabajo Chrome») o vacía si coincide con la etiqueta.
 */
final class Apps implements PlatformSource {

    static final String SOURCE = "unbound.launcher.apps";
    /** Iconos: {@code app:paquete/clase#serie}. */
    static final String ICON_SCHEME = "app";

    private static final String TAG = "UnboundLauncher";

    @Override
    public AutoCloseable start(Context ctx, byte[] args, Emitter out) {
        Context app = ctx.getApplicationContext();
        LauncherApps la = app.getSystemService(LauncherApps.class);
        UserManager um = app.getSystemService(UserManager.class);
        Handler main = new Handler(Looper.getMainLooper());
        ExecutorService worker = Executors.newSingleThreadExecutor(r -> {
            Thread t = new Thread(r, "unbound-launcher-apps");
            t.setDaemon(true);
            return t;
        });
        boolean[] scheduled = {false};
        Runnable read = () -> {
            scheduled[0] = false;
            worker.execute(() -> {
                try {
                    out.data(snapshot(app, la, um));
                } catch (RuntimeException e) {
                    Log.w(TAG, "no se pudo leer la lista de apps", e);
                    out.lost();
                }
            });
        };
        // Varios avisos seguidos (una actualización toca varios paquetes)
        // se leen una sola vez.
        Runnable schedule = () -> {
            if (!scheduled[0]) {
                scheduled[0] = true;
                main.post(read);
            }
        };
        LauncherApps.Callback cb = new LauncherApps.Callback() {
            @Override
            public void onPackageRemoved(String packageName, UserHandle user) {
                schedule.run();
            }

            @Override
            public void onPackageAdded(String packageName, UserHandle user) {
                schedule.run();
            }

            @Override
            public void onPackageChanged(String packageName, UserHandle user) {
                schedule.run();
            }

            @Override
            public void onPackagesAvailable(String[] packageNames, UserHandle user, boolean replacing) {
                schedule.run();
            }

            @Override
            public void onPackagesUnavailable(String[] packageNames, UserHandle user, boolean replacing) {
                schedule.run();
            }

            @Override
            public void onPackagesSuspended(String[] packageNames, UserHandle user) {
                schedule.run();
            }

            @Override
            public void onPackagesUnsuspended(String[] packageNames, UserHandle user) {
                schedule.run();
            }
        };
        la.registerCallback(cb, main);
        // Perfiles: los mismos avisos que escucha UserCache de Launcher3.
        BroadcastReceiver profiles = new BroadcastReceiver() {
            @Override
            public void onReceive(Context c, Intent intent) {
                schedule.run();
            }
        };
        IntentFilter f = new IntentFilter();
        f.addAction(Intent.ACTION_MANAGED_PROFILE_ADDED);
        f.addAction(Intent.ACTION_MANAGED_PROFILE_REMOVED);
        f.addAction(Intent.ACTION_MANAGED_PROFILE_AVAILABLE);
        f.addAction(Intent.ACTION_MANAGED_PROFILE_UNAVAILABLE);
        f.addAction(Intent.ACTION_MANAGED_PROFILE_UNLOCKED);
        if (android.os.Build.VERSION.SDK_INT >= 31) {
            f.addAction(Intent.ACTION_PROFILE_ACCESSIBLE);
            f.addAction(Intent.ACTION_PROFILE_INACCESSIBLE);
        }
        // Avisos protegidos del sistema: no hace falta exportar el receptor.
        if (android.os.Build.VERSION.SDK_INT >= 33) {
            app.registerReceiver(profiles, f, Context.RECEIVER_NOT_EXPORTED);
        } else {
            app.registerReceiver(profiles, f);
        }
        schedule.run();
        return () -> {
            la.unregisterCallback(cb);
            app.unregisterReceiver(profiles);
            main.removeCallbacks(read);
            worker.shutdownNow();
        };
    }

    static byte[] snapshot(Context ctx, LauncherApps la, UserManager um) {
        UserHandle me = Process.myUserHandle();
        List<UserHandle> users = la.getProfiles();
        ByteArrayOutputStream o = new ByteArrayOutputStream(16 * 1024);
        o.write(1);
        u32(o, users.size());
        for (UserHandle u : users) {
            u64(o, um.getSerialNumberForUser(u));
            boolean own = u.equals(me);
            boolean unlocked = um.isUserUnlocked(u);
            boolean quiet = !own && um.isQuietModeEnabled(u);
            o.write((own ? 1 : 0) | (unlocked ? 2 : 0) | (quiet ? 4 : 0));
        }
        ByteArrayOutputStream apps = new ByteArrayOutputStream(16 * 1024);
        int count = 0;
        android.content.pm.PackageManager pm = ctx.getPackageManager();
        for (UserHandle u : users) {
            long serial = um.getSerialNumberForUser(u);
            for (LauncherActivityInfo info : la.getActivityList(null, u)) {
                ComponentName cn = info.getComponentName();
                String label = String.valueOf(info.getLabel());
                String badged = String.valueOf(pm.getUserBadgedLabel(label, u));
                str(apps, label);
                str(apps, cn.getPackageName());
                str(apps, cn.getClassName());
                u64(apps, serial);
                str(apps, badged.equals(label) ? "" : badged);
                count++;
            }
        }
        u32(o, count);
        byte[] a = apps.toByteArray();
        o.write(a, 0, a.length);
        return o.toByteArray();
    }

    /** Iconos de {@code app:paquete/clase#serie}: {@code getBadgedIcon(0)}. */
    /**
     * Iconos con la clave {@code paquete/clase#serie}. Como Launcher3
     * ({@code BaseIconFactory.createBadgedIconBitmap}), cada icono se dibuja
     * una vez en un mapa de bits del tamaño con que se muestra (48 dp, la
     * fila de {@code rust/apps/launcher}): un icono adaptativo trae dos capas
     * de 108 dp, unas diez veces más memoria por icono en la caché.
     */
    static final class Icons implements ImageSource {
        static final int ICON_DP = 48;

        @Override
        public Drawable load(Context ctx, String key) {
            int slash = key.indexOf('/');
            int hash = key.lastIndexOf('#');
            if (slash <= 0 || hash <= slash) {
                return null;
            }
            UserManager um = ctx.getSystemService(UserManager.class);
            UserHandle user;
            try {
                user = um.getUserForSerialNumber(Long.parseLong(key.substring(hash + 1)));
            } catch (NumberFormatException e) {
                return null;
            }
            if (user == null) {
                return null;
            }
            Intent intent = new Intent(Intent.ACTION_MAIN)
                    .addCategory(Intent.CATEGORY_LAUNCHER)
                    .setComponent(new ComponentName(key.substring(0, slash), key.substring(slash + 1, hash)));
            LauncherActivityInfo info = ctx.getSystemService(LauncherApps.class).resolveActivity(intent, user);
            Drawable icon = info != null ? info.getBadgedIcon(0) : null;
            if (icon == null) {
                return null;
            }
            int size = Math.round(ICON_DP * ctx.getResources().getDisplayMetrics().density);
            Bitmap bitmap = Bitmap.createBitmap(size, size, Bitmap.Config.ARGB_8888);
            icon.setBounds(0, 0, size, size);
            icon.draw(new Canvas(bitmap));
            return new BitmapDrawable(ctx.getResources(), bitmap);
        }
    }

    static void u32(ByteArrayOutputStream o, int v) {
        for (int i = 0; i < 4; i++) {
            o.write((v >>> (8 * i)) & 0xff);
        }
    }

    static void u64(ByteArrayOutputStream o, long v) {
        for (int i = 0; i < 8; i++) {
            o.write((int) ((v >>> (8 * i)) & 0xff));
        }
    }

    static void str(ByteArrayOutputStream o, String s) {
        byte[] b = s.getBytes(StandardCharsets.UTF_8);
        u32(o, b.length);
        o.write(b, 0, b.length);
    }
}
