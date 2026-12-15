package com.neomambi.unbound.tunnel;

import android.Manifest;
import android.content.ContentResolver;
import android.content.Context;
import android.content.pm.PackageManager;
import android.os.Build;
import android.provider.Settings;
import android.util.Log;

import com.neomambi.unbound.tunnel.core.Core;

/**
 * Deja el DNS privado del sistema desactivado por defecto (§2).
 *
 * <p>Con el modo «Automático» de fábrica, el resolvedor del sistema, exento
 * del bloqueo, intenta DNS sobre TLS (puerto 853) hacia los servidores DNS de
 * cada red: hacia el DNS de la red física al conectarse y, cuando la VPN cae
 * de golpe, hacia las direcciones internas del túnel por la red física. Son
 * conexiones sin datos, pero dicen a quien mire la red que hay un Android y
 * cuándo se cae el túnel. Las apps no lo necesitan: su DNS va siempre por el
 * túnel. A cambio, el DNS de los componentes del sistema exentos del bloqueo
 * va en claro hacia el DNS de la red.
 *
 * <p>Se escribe {@code private_dns_default_mode}, no {@code private_dns_mode}:
 * AOSP la define para cambiar el modo por defecto sin quitarle al usuario
 * ningún modo ({@code ConnectivitySettingsManager.PRIVATE_DNS_DEFAULT_MODE},
 * b/79719289). Si la persona elige un modo en Ajustes, ese manda.
 *
 * <p>Hace falta {@code WRITE_SECURE_SETTINGS}: en la ROM el túnel es una
 * aplicación privilegiada firmada con la clave de plataforma; en el
 * laboratorio se concede con {@code pm grant}. Sin él no se toca nada.
 */
final class PrivateDnsDefault {

    private static final String TAG = "UnboundPrivateDns";

    /** {@code Settings.Global.PRIVATE_DNS_DEFAULT_MODE} (oculta en el SDK). */
    static final String KEY = "private_dns_default_mode";

    private PrivateDnsDefault() {}

    /** El valor lo decide {@code ServiceRuleSet#privateDnsWanted}: «off» desde Android 9. */

    static void apply(Context context) {
        ContentResolver cr = context.getContentResolver();
        String value = Core.rules().privateDnsWanted(Build.VERSION.SDK_INT, Settings.Global.getString(cr, KEY));
        if (value == null) {
            return;
        }
        if (context.checkSelfPermission(Manifest.permission.WRITE_SECURE_SETTINGS)
                != PackageManager.PERMISSION_GRANTED) {
            Log.i(TAG, "DNS privado por defecto sin cambiar: falta WRITE_SECURE_SETTINGS");
            return;
        }
        try {
            if (Settings.Global.putString(cr, KEY, value)) {
                Log.i(TAG, "DNS privado por defecto: " + value);
            } else {
                Log.w(TAG, "DNS privado por defecto: el sistema no lo guardó");
            }
        } catch (RuntimeException e) {
            Log.w(TAG, "DNS privado por defecto sin cambiar: " + e.getClass().getSimpleName());
        }
    }
}
