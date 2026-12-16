package com.neomambi.unbound.tunnel;

import android.content.Context;

import com.neomambi.unbound.tunnel.core.ConfigBundle;
import com.neomambi.unbound.tunnel.core.Core;
import com.neomambi.unbound.tunnel.core.ServiceRuleSet;
import com.neomambi.unbound.tunnel.engine.NativeEngine;

import org.json.JSONObject;

import java.nio.charset.StandardCharsets;
import java.security.PublicKey;
import java.util.List;
import java.util.Map;

/**
 * Catálogo de transportes importado y clave WireGuard del equipo.
 * El catálogo se vuelve a verificar (firma y vigencia) en cada conexión.
 */
final class TransportStore {

    private static final String BUNDLE = "bundle";
    private static final String WG_PRIVATE = "wg_private";
    private static final String BRIDGES = "bridges";

    private final Context context;
    private final SecretStore secrets;
    private final PolicyStore policy;

    TransportStore(Context context) {
        this.context = context.getApplicationContext();
        this.secrets = new SecretStore(context);
        this.policy = new PolicyStore(context);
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

    /** Borra el paquete importado y los puentes (solo laboratorio: {@code LabControlActivity}). */
    void clear() {
        secrets.remove(BUNDLE);
        clearOwnBridges();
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

    // ------------------------------------------------------ puentes de Tor

    /** Cómo sale Tor ahora: el plan y sus puentes. */
    static final class TorBridges {
        /** {@code IUnboundTunnel.BRIDGES_*}. */
        final int plan;
        final List<String> lines;

        TorBridges(int plan, List<String> lines) {
            this.plan = plan;
            this.lines = lines;
        }
    }

    /**
     * Decide los puentes de la próxima conexión ({@link ServiceRuleSet#bridgePlan})
     * y recuerda, fuera del almacenamiento cifrado, si se usan.
     */
    TorBridges torBridges() {
        boolean readable = secrets.available();
        List<String> own = readable ? ownBridges() : List.of();
        ConfigBundle bundle = readable ? current() : null;
        int state = ServiceRuleSet.BUNDLE_NONE;
        if (bundle != null) {
            state = bundle.torUseBridges && !bundle.torBridges.isEmpty()
                    ? ServiceRuleSet.BUNDLE_WITH : ServiceRuleSet.BUNDLE_WITHOUT;
        } else if (readable && secrets.has(BUNDLE)) {
            state = ServiceRuleSet.BUNDLE_STALE;
        }
        int remembered = policy.rememberedBridges();
        int[] plan = Core.rules().bridgePlan(readable, remembered, !own.isEmpty(), state);
        if (plan[1] != remembered) {
            policy.rememberBridges(plan[1]);
        }
        return new TorBridges(plan[0], plan[0] == ServiceRuleSet.PLAN_OWN ? own
                : plan[0] == ServiceRuleSet.PLAN_BUNDLE ? bundle.torBridges : List.of());
    }

    /** Puentes propios; vacío si no hay o no se pueden leer. */
    List<String> ownBridges() {
        byte[] raw = secrets.get(BRIDGES);
        return raw == null ? List.of()
                : Core.rules().parseBridges(new String(raw, StandardCharsets.US_ASCII)).lines;
    }

    /**
     * Guarda puentes ya aceptados por las reglas. Se recuerda antes que se
     * usan: si el proceso muere a mitad, Tor queda bloqueado, no sin puentes.
     */
    boolean setOwnBridges(List<String> lines) {
        if (!secrets.available()) {
            return false;
        }
        int before = policy.rememberedBridges();
        policy.rememberBridges(ServiceRuleSet.REMEMBERED_BRIDGES);
        if (secrets.put(BRIDGES, String.join("\n", lines).getBytes(StandardCharsets.US_ASCII))) {
            return true;
        }
        policy.rememberBridges(before);
        return false;
    }

    /** La persona deja de usar puentes: el único camino de vuelta a Tor directo. */
    boolean clearOwnBridges() {
        if (!secrets.available()) {
            return false;
        }
        secrets.remove(BRIDGES);
        policy.rememberBridges(ServiceRuleSet.REMEMBERED_DIRECT);
        return true;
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
