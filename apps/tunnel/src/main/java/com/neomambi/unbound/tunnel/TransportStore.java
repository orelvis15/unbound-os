package com.neomambi.unbound.tunnel;

import android.content.Context;

import com.neomambi.unbound.tunnel.core.ConfigBundle;
import com.neomambi.unbound.tunnel.core.Core;
import com.neomambi.unbound.tunnel.engine.NativeEngine;

import org.json.JSONObject;

import java.nio.charset.StandardCharsets;
import java.security.PublicKey;
import java.util.Map;

/**
 * Catálogo de transportes importado y clave WireGuard del equipo.
 * El catálogo se vuelve a verificar (firma y vigencia) en cada conexión.
 */
final class TransportStore {

    private static final String BUNDLE = "bundle";
    private static final String WG_PRIVATE = "wg_private";

    private final Context context;
    private final SecretStore secrets;

    TransportStore(Context context) {
        this.context = context.getApplicationContext();
        this.secrets = new SecretStore(context);
    }

    Map<String, PublicKey> trustedKeys() {
        return Core.parseTrustedKeys(
                context.getResources().getStringArray(R.array.catalog_trusted_keys));
    }

    /** Importa un paquete tras verificarlo. Devuelve el error o null si es válido. */
    ConfigBundle.Error importBundle(byte[] raw) {
        try {
            Core.verifyBundle(raw, trustedKeys(), System.currentTimeMillis() / 1000);
        } catch (ConfigBundle.BundleException e) {
            return e.error;
        }
        return secrets.put(BUNDLE, raw) ? null : ConfigBundle.Error.INVALID;
    }

    /** Borra el paquete importado (solo laboratorio: {@code LabControlActivity}). */
    void clear() {
        secrets.remove(BUNDLE);
    }

    /** Catálogo vigente o null (no importado, vencido, reloj incorrecto o equipo bloqueado). */
    ConfigBundle current() {
        byte[] raw = secrets.get(BUNDLE);
        if (raw == null) {
            return null;
        }
        try {
            return Core.verifyBundle(raw, trustedKeys(), System.currentTimeMillis() / 1000);
        } catch (ConfigBundle.BundleException e) {
            return null;
        }
    }

    boolean secretsAvailable() {
        return secrets.available();
    }

    /**
     * Clave privada WireGuard para el proveedor. En builds de laboratorio se
     * acepta la clave incluida en el paquete; en producción solo la del equipo.
     */
    String privateKeyFor(ConfigBundle.WireGuardProvider provider) {
        if (Core.rules().useLabKey(BuildConfig.DEBUG, provider.labPrivateKey != null)) {
            return provider.labPrivateKey;
        }
        return devicePrivateKey();
    }

    /** Clave privada del equipo; se genera la primera vez con el motor nativo. */
    String devicePrivateKey() {
        byte[] stored = secrets.get(WG_PRIVATE);
        if (stored != null) {
            return new String(stored, StandardCharsets.US_ASCII);
        }
        if (!secrets.available() || !NativeEngine.load()) {
            return null;
        }
        try {
            JSONObject kp = new JSONObject(NativeEngine.wgKeypair());
            String priv = kp.getString("private_key");
            if (secrets.put(WG_PRIVATE, priv.getBytes(StandardCharsets.US_ASCII))) {
                return priv;
            }
        } catch (Exception ignored) {
            // sin clave: el modo VPN queda bloqueado
        }
        return null;
    }

    String devicePublicKey() {
        String priv = devicePrivateKey();
        if (priv == null || !NativeEngine.load()) {
            return null;
        }
        return NativeEngine.wgPublicKey(priv);
    }
}
