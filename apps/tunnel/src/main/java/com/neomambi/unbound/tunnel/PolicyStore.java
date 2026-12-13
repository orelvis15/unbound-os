package com.neomambi.unbound.tunnel;

import android.content.Context;
import android.content.SharedPreferences;

import com.neomambi.unbound.tunnel.core.TunnelController;

/**
 * Política mínima disponible durante Direct Boot (§5: "Guardar en
 * almacenamiento disponible durante Direct Boot solo la política mínima para
 * denegar tráfico"). No contiene secretos: solo el modo pedido.
 */
final class PolicyStore {

    private static final String FILE = "policy";
    private static final String KEY_MODE = "mode";
    private static final String KEY_SETUP_DONE = "setup_done";

    private final SharedPreferences prefs;

    PolicyStore(Context context) {
        Context dp = context.createDeviceProtectedStorageContext();
        prefs = dp.getSharedPreferences(FILE, Context.MODE_PRIVATE);
    }

    /** Modo pedido; BLOCK hasta que el asistente termine (arranque bloqueado). */
    int mode() {
        return prefs.getInt(KEY_MODE, TunnelController.MODE_BLOCK);
    }

    void setMode(int mode) {
        prefs.edit().putInt(KEY_MODE, mode).putBoolean(KEY_SETUP_DONE, true).commit();
    }

    boolean setupDone() {
        return prefs.getBoolean(KEY_SETUP_DONE, false);
    }
}
