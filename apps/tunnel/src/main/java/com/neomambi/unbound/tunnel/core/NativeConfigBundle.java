package com.neomambi.unbound.tunnel.core;

import java.security.GeneralSecurityException;
import java.security.KeyFactory;
import java.security.PublicKey;
import java.security.spec.X509EncodedKeySpec;
import java.util.ArrayList;
import java.util.Collections;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

/**
 * {@link ConfigBundle} verificado en Rust (net/config, {@code bundle}): mismo
 * análisis JSON, mismas comprobaciones en el mismo orden, mismos códigos y
 * mensajes de error. La firma la verifica {@code ring} (ECDSA P-256).
 */
public final class NativeConfigBundle {

    private NativeConfigBundle() {}

    /** Igual que {@link ConfigBundle#verify}. */
    public static ConfigBundle verify(byte[] raw, Map<String, PublicKey> trusted, long nowSeconds)
            throws ConfigBundle.BundleException {
        String[] ids = null;
        byte[][] keys = null;
        if (trusted != null) {
            ids = new String[trusted.size()];
            keys = new byte[trusted.size()][];
            int i = 0;
            for (Map.Entry<String, PublicKey> e : trusted.entrySet()) {
                ids[i] = e.getKey();
                keys[i] = e.getValue() == null ? null : e.getValue().getEncoded();
                i++;
            }
        }
        String[] r = NativeCore.bundleVerify(raw, ids, keys, nowSeconds);
        return decode(r, raw);
    }

    /** Igual que {@link ConfigBundle#parseTrustedKeys}. */
    public static Map<String, PublicKey> parseTrustedKeys(String[] entries) {
        Object[] pairs = NativeCore.bundleParseTrustedKeys(entries);
        if (pairs == null) {
            throw new NullPointerException("entrada nula");
        }
        Map<String, PublicKey> keys = new HashMap<>();
        for (int i = 0; i < pairs.length; i += 2) {
            try {
                // Rust ya comprobó que es P-256 canónica; KeyFactory solo
                // construye el objeto (acepta lo mismo que en ConfigBundle).
                PublicKey key = KeyFactory.getInstance("EC")
                        .generatePublic(new X509EncodedKeySpec((byte[]) pairs[i + 1]));
                keys.put((String) pairs[i], key);
            } catch (GeneralSecurityException | IllegalArgumentException ignored) {
                // Igual que en ConfigBundle: entrada no válida, no se confía.
            }
        }
        return keys;
    }

    private static ConfigBundle decode(String[] r, byte[] raw) throws ConfigBundle.BundleException {
        String status = r[0];
        if ("NPE".equals(status)) {
            throw new NullPointerException("trusted");
        }
        if (status.startsWith("E")) {
            ConfigBundle.Error error = ConfigBundle.Error.values()[Integer.parseInt(status.substring(1))];
            throw new ConfigBundle.BundleException(error, r[1]);
        }
        Cursor c = new Cursor(r);
        c.next(); // "OK"
        String keyId = c.next();
        long issuedAt = Long.parseLong(c.next());
        long expiresAt = Long.parseLong(c.next());
        boolean torUseBridges = Boolean.parseBoolean(c.next());
        List<String> torBridges = c.list();
        int providers = Integer.parseInt(c.next());
        List<ConfigBundle.WireGuardProvider> wg = new ArrayList<>();
        for (int i = 0; i < providers; i++) {
            String name = c.next();
            String endpoint = c.next();
            String publicKey = c.next();
            String presharedKey = c.next();
            String labPrivateKey = c.next();
            int mtu = Integer.parseInt(c.next());
            int keepalive = Integer.parseInt(c.next());
            List<String> addresses = c.list();
            List<String> dns = c.list();
            List<String> allowedIps = c.list();
            wg.add(new ConfigBundle.WireGuardProvider(name, endpoint, publicKey, presharedKey,
                    addresses, dns, allowedIps, mtu, keepalive, labPrivateKey));
        }
        return new ConfigBundle(keyId, issuedAt, expiresAt, Collections.unmodifiableList(wg),
                torBridges, torUseBridges, raw);
    }

    private static final class Cursor {
        private final String[] items;
        private int at;

        Cursor(String[] items) {
            this.items = items;
        }

        String next() {
            return items[at++];
        }

        List<String> list() {
            int n = Integer.parseInt(next());
            List<String> out = new ArrayList<>(n);
            for (int i = 0; i < n; i++) {
                out.add(next());
            }
            return Collections.unmodifiableList(out);
        }
    }
}
