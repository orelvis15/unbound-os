package com.neomambi.unbound.tunnel.core;

import java.nio.charset.StandardCharsets;
import java.security.GeneralSecurityException;
import java.security.InvalidKeyException;
import java.security.KeyFactory;
import java.security.PublicKey;
import java.security.Signature;
import java.security.spec.X509EncodedKeySpec;
import java.util.ArrayList;
import java.util.Base64;
import java.util.Collections;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

/**
 * Paquete de configuración de transportes firmado (§5: "importación local de
 * configuración firmada"; §5.1: "catálogo firmado con direcciones iniciales y
 * claves públicas").
 *
 * <pre>
 * {
 *   "format": "unbound-bundle/1",
 *   "key_id": "lab-2026",
 *   "payload": "&lt;base64 del JSON&gt;",
 *   "signature": "&lt;base64 ECDSA P-256 SHA-256 DER&gt;"
 * }
 * </pre>
 *
 * La firma cubre {@code "unbound-bundle/1\n" || bytes del payload}. Se usa
 * ECDSA P-256 porque está disponible en todas las versiones de Android
 * soportadas sin bibliotecas adicionales. Las claves de confianza vienen de
 * un recurso superponible por producto: las claves de laboratorio solo
 * existen en la variante debug. Solo se confía en claves P-256 en la
 * codificación canónica (SubjectPublicKeyInfo de 91 octetos, punto sin
 * comprimir): cualquier otra curva o codificación se descarta al cargarla y
 * se rechaza al verificar.
 *
 * <p>{@link NativeConfigBundle} es la misma verificación en Rust
 * (net/config); esta clase es el oráculo con el que se compara.
 */
public final class ConfigBundle {

    public static final String FORMAT = "unbound-bundle/1";
    /** Tamaño máximo aceptado antes de analizar nada. */
    public static final int MAX_BYTES = 64 * 1024;

    /** Prefijo DER de una clave P-256 (SubjectPublicKeyInfo, punto sin comprimir). */
    private static final byte[] P256_SPKI_PREFIX = {
        0x30, 0x59, 0x30, 0x13, 0x06, 0x07, 0x2a, (byte) 0x86, 0x48, (byte) 0xce, 0x3d, 0x02, 0x01,
        0x06, 0x08, 0x2a, (byte) 0x86, 0x48, (byte) 0xce, 0x3d, 0x03, 0x01, 0x07, 0x03, 0x42, 0x00, 0x04,
    };
    private static final int P256_SPKI_LEN = 91;

    public enum Error { INVALID, UNKNOWN_KEY, BAD_SIGNATURE, EXPIRED, NOT_YET_VALID }

    public static final class BundleException extends Exception {
        public final Error error;

        public BundleException(Error error, String message) {
            super(message);
            this.error = error;
        }
    }

    /** Proveedor WireGuard del catálogo. */
    public static final class WireGuardProvider {
        public final String name;
        public final String endpoint;
        public final String publicKey;
        public final String presharedKey;
        public final List<String> addresses;
        public final List<String> dns;
        public final List<String> allowedIps;
        public final int mtu;
        public final int persistentKeepalive;
        /** Solo laboratorio: clave privada incluida en el paquete. */
        public final String labPrivateKey;

        /** Proveedor ya verificado (lo usa {@link NativeConfigBundle}). */
        WireGuardProvider(String name, String endpoint, String publicKey, String presharedKey,
                          List<String> addresses, List<String> dns, List<String> allowedIps,
                          int mtu, int persistentKeepalive, String labPrivateKey) {
            this.name = name;
            this.endpoint = endpoint;
            this.publicKey = publicKey;
            this.presharedKey = presharedKey;
            this.addresses = addresses;
            this.dns = dns;
            this.allowedIps = allowedIps;
            this.mtu = mtu;
            this.persistentKeepalive = persistentKeepalive;
            this.labPrivateKey = labPrivateKey;
        }

        WireGuardProvider(JSONObject o) throws JSONException, BundleException {
            name = o.optString("name", "vpn");
            endpoint = o.getString("endpoint");
            publicKey = requireKey(o.getString("public_key"));
            presharedKey = o.isNull("preshared_key") ? null : requireKey(o.optString("preshared_key", null));
            addresses = strings(o.getJSONArray("addresses"));
            dns = strings(o.getJSONArray("dns"));
            allowedIps = o.has("allowed_ips")
                    ? strings(o.getJSONArray("allowed_ips"))
                    : List.of("0.0.0.0/0", "::/0");
            mtu = o.optInt("mtu", 1280);
            persistentKeepalive = o.optInt("persistent_keepalive", 0);
            labPrivateKey = o.isNull("lab_private_key") ? null : o.optString("lab_private_key", null);
            if (addresses.isEmpty() || dns.isEmpty()) {
                throw new BundleException(Error.INVALID, "proveedor sin direcciones o DNS");
            }
            if (mtu != 1280 && mtu != 1360 && mtu != 1420) {
                throw new BundleException(Error.INVALID, "MTU no probada");
            }
            if (!allowedIps.contains("0.0.0.0/0")) {
                throw new BundleException(Error.INVALID, "el túnel debe cubrir 0.0.0.0/0");
            }
        }
    }

    public final String keyId;
    public final long issuedAt;
    public final long expiresAt;
    public final List<WireGuardProvider> wireguard;
    public final List<String> torBridges;
    public final boolean torUseBridges;
    /** Bytes originales, para guardarlos cifrados y volver a verificarlos. */
    public final byte[] raw;

    /** Catálogo ya verificado (lo usa {@link NativeConfigBundle}). */
    ConfigBundle(String keyId, long issuedAt, long expiresAt, List<WireGuardProvider> wireguard,
                 List<String> torBridges, boolean torUseBridges, byte[] raw) {
        this.keyId = keyId;
        this.issuedAt = issuedAt;
        this.expiresAt = expiresAt;
        this.wireguard = wireguard;
        this.torBridges = torBridges;
        this.torUseBridges = torUseBridges;
        this.raw = raw.clone();
    }

    private ConfigBundle(String keyId, JSONObject payload, byte[] raw) throws JSONException, BundleException {
        this.keyId = keyId;
        this.raw = raw.clone();
        if (!"transport-catalog".equals(payload.optString("type"))) {
            throw new BundleException(Error.INVALID, "tipo de paquete desconocido");
        }
        issuedAt = payload.getLong("issued_at");
        expiresAt = payload.getLong("expires_at");
        List<WireGuardProvider> wg = new ArrayList<>();
        JSONObject w = payload.optJSONObject("wireguard");
        if (w != null) {
            JSONArray providers = w.getJSONArray("providers");
            for (int i = 0; i < providers.length(); i++) {
                wg.add(new WireGuardProvider(providers.getJSONObject(i)));
            }
        }
        wireguard = Collections.unmodifiableList(wg);
        JSONObject t = payload.optJSONObject("tor");
        if (t != null) {
            torBridges = strings(t.optJSONArray("bridges"));
            torUseBridges = t.optBoolean("use_bridges", false);
        } else {
            torBridges = List.of();
            torUseBridges = false;
        }
    }

    /**
     * Verifica firma, formato y vigencia.
     *
     * @param trusted claves de confianza por key_id
     * @param nowSeconds hora actual; un reloj incorrecto produce EXPIRED o
     *                   NOT_YET_VALID y el túnel queda bloqueado (NET-07)
     */
    public static ConfigBundle verify(byte[] raw, Map<String, PublicKey> trusted, long nowSeconds)
            throws BundleException {
        if (raw == null || raw.length == 0 || raw.length > MAX_BYTES) {
            throw new BundleException(Error.INVALID, "tamaño no válido");
        }
        try {
            JSONObject outer = new JSONObject(new String(raw, StandardCharsets.UTF_8));
            if (!FORMAT.equals(outer.optString("format"))) {
                throw new BundleException(Error.INVALID, "formato desconocido");
            }
            String keyId = outer.getString("key_id");
            PublicKey key = trusted.get(keyId);
            if (key == null) {
                throw new BundleException(Error.UNKNOWN_KEY, "clave de firma no reconocida");
            }
            byte[] payloadBytes = Base64.getDecoder().decode(outer.getString("payload"));
            byte[] signature = Base64.getDecoder().decode(outer.getString("signature"));
            if (!isP256(key.getEncoded())) {
                throw new InvalidKeyException("solo se admiten claves P-256");
            }
            Signature verifier = Signature.getInstance("SHA256withECDSA");
            verifier.initVerify(key);
            verifier.update((FORMAT + "\n").getBytes(StandardCharsets.UTF_8));
            verifier.update(payloadBytes);
            if (!verifier.verify(signature)) {
                throw new BundleException(Error.BAD_SIGNATURE, "firma no válida");
            }
            JSONObject payload = new JSONObject(new String(payloadBytes, StandardCharsets.UTF_8));
            ConfigBundle bundle = new ConfigBundle(keyId, payload, raw);
            if (nowSeconds < bundle.issuedAt - 300) {
                throw new BundleException(Error.NOT_YET_VALID, "reloj anterior a la emisión");
            }
            if (nowSeconds >= bundle.expiresAt) {
                throw new BundleException(Error.EXPIRED, "catálogo vencido");
            }
            return bundle;
        } catch (JSONException | IllegalArgumentException e) {
            throw new BundleException(Error.INVALID, "paquete mal formado");
        } catch (GeneralSecurityException e) {
            throw new BundleException(Error.BAD_SIGNATURE, "firma no verificable");
        }
    }

    /**
     * Carga claves de confianza con formato {@code "key_id:base64(SPKI DER)"}.
     * Las entradas mal formadas o que no son claves P-256 canónicas se ignoran.
     */
    public static Map<String, PublicKey> parseTrustedKeys(String[] entries) {
        Map<String, PublicKey> keys = new HashMap<>();
        if (entries == null) {
            return keys;
        }
        for (String entry : entries) {
            int sep = entry.indexOf(':');
            if (sep <= 0) {
                continue;
            }
            try {
                byte[] der = Base64.getDecoder().decode(entry.substring(sep + 1).trim());
                if (!isP256(der)) {
                    continue;
                }
                PublicKey key = KeyFactory.getInstance("EC").generatePublic(new X509EncodedKeySpec(der));
                keys.put(entry.substring(0, sep).trim(), key);
            } catch (GeneralSecurityException | IllegalArgumentException ignored) {
                // Entrada inválida: no se confía en ella.
            }
        }
        return keys;
    }

    /** Clave P-256 en la codificación canónica (no comprueba que el punto esté en la curva). */
    static boolean isP256(byte[] spki) {
        if (spki == null || spki.length != P256_SPKI_LEN) {
            return false;
        }
        for (int i = 0; i < P256_SPKI_PREFIX.length; i++) {
            if (spki[i] != P256_SPKI_PREFIX[i]) {
                return false;
            }
        }
        return true;
    }

    private static String requireKey(String b64) throws BundleException {
        if (b64 == null) {
            return null;
        }
        try {
            if (Base64.getDecoder().decode(b64).length == 32) {
                return b64;
            }
        } catch (IllegalArgumentException ignored) {
            // cae al error
        }
        throw new BundleException(Error.INVALID, "clave WireGuard no válida");
    }

    private static List<String> strings(JSONArray a) throws JSONException {
        List<String> out = new ArrayList<>();
        if (a == null) {
            return out;
        }
        for (int i = 0; i < a.length(); i++) {
            out.add(a.getString(i));
        }
        return Collections.unmodifiableList(out);
    }
}
