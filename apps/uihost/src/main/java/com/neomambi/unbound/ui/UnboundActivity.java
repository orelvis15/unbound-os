package com.neomambi.unbound.ui;

import android.app.Activity;
import android.content.pm.ActivityInfo;
import android.content.pm.PackageManager;
import android.os.Bundle;
import java.util.Map;

/**
 * Actividad genérica para una app de unbound-ui. La biblioteca nativa se
 * declara en el manifiesto:
 *
 * <pre>
 * &lt;meta-data android:name="com.neomambi.unbound.ui.library" android:value="unbound_app_counter" /&gt;
 * </pre>
 *
 * <p>Ante un cambio de configuración (rotación, idioma, modo oscuro) se recrea
 * como cualquier actividad: la app recupera su estado con {@code App::save},
 * igual que {@code rememberSaveable} en Compose.
 */
public class UnboundActivity extends Activity {

    static final String LIBRARY_META = "com.neomambi.unbound.ui.library";
    private static final String STATE_KEY = "com.neomambi.unbound.ui.state";

    private UnboundHost host;

    @Override
    protected void onCreate(Bundle saved) {
        super.onCreate(saved);
        System.loadLibrary(libraryName());
        byte[] state = saved != null ? saved.getByteArray(STATE_KEY) : null;
        Documents.restore(saved);
        ActivityResults.restore(saved);
        Map<String, PlatformAction> acts = new java.util.HashMap<>(actions());
        acts.putIfAbsent(ActivityResults.LAUNCH, ActivityResults.launchAction(launchers()));
        host = new UnboundHost(this, state, sources(), acts, images());
        setContentView(host.rootView());
    }

    /** Servicios de la plataforma que la app puede pedir por nombre. */
    protected Map<String, PlatformSource> sources() {
        return Map.of();
    }

    /**
     * Órdenes de una sola vez que la app puede pedir por nombre, además de las
     * genéricas ({@code unbound.toast}, {@code unbound.clipboard.copy}).
     */
    protected Map<String, PlatformAction> actions() {
        return Map.of();
    }

    /**
     * Pantallas que la app puede abrir por nombre para recibir su resultado
     * ({@code unbound.activity.launch}, ver {@link ActivityResults}). Solo
     * estas: la biblioteca nativa no construye {@code Intent}.
     */
    protected Map<String, java.util.function.Function<Activity, android.content.Intent>> launchers() {
        return Map.of();
    }

    /**
     * Quién resuelve cada esquema de imagen ({@code app:…} → icono de una
     * actividad, por ejemplo). Se llaman desde un hilo de trabajo.
     */
    protected Map<String, ImageSource> images() {
        return Map.of();
    }

    @Override
    protected void onNewIntent(android.content.Intent intent) {
        super.onNewIntent(intent);
        setIntent(intent);
        if (host != null) {
            host.newIntent(intent);
        }
    }

    @Override
    @SuppressWarnings("deprecation")
    protected void onActivityResult(int requestCode, int resultCode, android.content.Intent data) {
        if (!Documents.onActivityResult(this, requestCode, resultCode, data)
                && !ActivityResults.onActivityResult(requestCode, resultCode)) {
            super.onActivityResult(requestCode, resultCode, data);
        }
    }

    @Override
    public void onRequestPermissionsResult(int requestCode, String[] permissions, int[] grantResults) {
        if (!Permissions.onRequestPermissionsResult(this, requestCode, permissions, grantResults)) {
            super.onRequestPermissionsResult(requestCode, permissions, grantResults);
        }
    }

    /** Antes de Android 13: «atrás» va a la app mientras lo atienda. */
    @Override
    @SuppressWarnings("deprecation")
    public void onBackPressed() {
        if (host == null || !host.onBackPressed()) {
            super.onBackPressed();
        }
    }

    private String libraryName() {
        try {
            ActivityInfo ai = getPackageManager().getActivityInfo(getComponentName(), PackageManager.GET_META_DATA);
            String lib = ai.metaData != null ? ai.metaData.getString(LIBRARY_META) : null;
            if (lib == null && getApplicationInfo().metaData != null) {
                lib = getApplicationInfo().metaData.getString(LIBRARY_META);
            }
            if (lib == null) {
                throw new IllegalStateException("falta " + LIBRARY_META + " en el manifiesto");
            }
            return lib;
        } catch (PackageManager.NameNotFoundException e) {
            throw new IllegalStateException(e);
        }
    }

    @Override
    protected void onStart() {
        super.onStart();
        if (host != null) {
            host.start();
        }
    }

    @Override
    protected void onStop() {
        if (host != null) {
            host.stop();
        }
        super.onStop();
    }

    @Override
    protected void onSaveInstanceState(Bundle out) {
        super.onSaveInstanceState(out);
        Documents.save(out);
        ActivityResults.save(out);
        byte[] state = host != null ? host.save() : null;
        if (state != null) {
            out.putByteArray(STATE_KEY, state);
        }
    }

    @Override
    protected void onDestroy() {
        if (host != null) {
            host.destroy();
            host = null;
        }
        super.onDestroy();
    }
}
