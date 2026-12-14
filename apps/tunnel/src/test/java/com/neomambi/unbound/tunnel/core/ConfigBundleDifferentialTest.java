package com.neomambi.unbound.tunnel.core;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertTrue;

import java.math.BigInteger;
import java.nio.charset.StandardCharsets;
import java.security.KeyFactory;
import java.security.KeyPair;
import java.security.KeyPairGenerator;
import java.security.PublicKey;
import java.security.SecureRandom;
import java.security.Signature;
import java.security.spec.ECGenParameterSpec;
import java.security.spec.X509EncodedKeySpec;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Base64;
import java.util.Collections;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.Random;
import java.util.TreeMap;

import org.json.JSONObject;
import org.junit.BeforeClass;
import org.junit.Test;

/**
 * Prueba diferencial de los paquetes firmados: la misma decisión (aceptar o
 * rechazar, con el mismo código y mensaje) y el mismo contenido en {@link
 * ConfigBundle} y {@link NativeConfigBundle} para:
 *
 * <ul>
 *   <li>los paquetes de make_bundle.py en los límites de vigencia;</li>
 *   <li>cada octeto de esos paquetes alterado, truncados a cada longitud y
 *       con inserciones al azar;</li>
 *   <li>miles de catálogos generados al azar (tipos cambiados, números en
 *       todas sus formas, claves duplicadas, sintaxis permisiva...) firmados
 *       de verdad, para que pasen la firma y se comparen el análisis y las
 *       comprobaciones de contenido;</li>
 *   <li>codificaciones raras de la firma (s alta, DER no canónico...);</li>
 *   <li>mapas de claves raros (nulo, valores nulos, puntos fuera de la
 *       curva, P-384) y entradas de claves al azar.</li>
 * </ul>
 */
public class ConfigBundleDifferentialTest {

    static final long NOW = 1_800_000_000L;
    static final String FORMAT = ConfigBundle.FORMAT;

    private static KeyPair kp;
    /** Claves y firmas reproducibles: SHA1PRNG con semilla fija es determinista. */
    private static SecureRandom rng;
    private static Map<String, PublicKey> trusted;
    private static final Map<String, Integer> OUTCOMES = new TreeMap<>();

    @BeforeClass
    public static void setUp() throws Exception {
        Impl.requireNative();
        rng = SecureRandom.getInstance("SHA1PRNG");
        rng.setSeed(0x0B0B_1E5EL);
        kp = generate("secp256r1");
        trusted = ConfigBundle.parseTrustedKeys(new String[] {"lab:" + b64(kp.getPublic().getEncoded())});
    }

    static KeyPair generate(String curve) throws Exception {
        KeyPairGenerator g = KeyPairGenerator.getInstance("EC");
        g.initialize(new ECGenParameterSpec(curve), rng);
        return g.generateKeyPair();
    }

    static String b64(byte[] b) {
        return Base64.getEncoder().encodeToString(b);
    }

    static byte[] sign(byte[] payload, KeyPair signer) throws Exception {
        Signature s = Signature.getInstance("SHA256withECDSA");
        s.initSign(signer.getPrivate(), rng);
        s.update((FORMAT + "\n").getBytes(StandardCharsets.UTF_8));
        s.update(payload);
        return s.sign();
    }

    static byte[] outer(byte[] payload, byte[] signature) {
        return ("{\"format\":\"" + FORMAT + "\",\"key_id\":\"lab\",\"payload\":\"" + b64(payload)
                + "\",\"signature\":\"" + b64(signature) + "\"}").getBytes(StandardCharsets.UTF_8);
    }

    static String describe(ConfigBundle b, byte[] raw) {
        StringBuilder sb = new StringBuilder();
        sb.append(b.keyId).append('|').append(b.issuedAt).append('|').append(b.expiresAt).append('|')
                .append(b.torBridges).append('|').append(b.torUseBridges).append('|')
                .append(Arrays.equals(b.raw, raw)).append(b.raw != raw);
        for (ConfigBundle.WireGuardProvider p : b.wireguard) {
            sb.append("|[").append(p.name).append(',').append(p.endpoint).append(',').append(p.publicKey)
                    .append(',').append(p.presharedKey).append(',').append(p.addresses).append(',')
                    .append(p.dns).append(',').append(p.allowedIps).append(',').append(p.mtu).append(',')
                    .append(p.persistentKeepalive).append(',').append(p.labPrivateKey).append(']');
        }
        return sb.toString();
    }

    static String outcome(Impl impl, byte[] raw, Map<String, PublicKey> keys, long now) {
        try {
            return "OK " + describe(impl.verify(raw, keys, now), raw);
        } catch (ConfigBundle.BundleException e) {
            return "ERR " + e.error + " " + e.getMessage();
        } catch (NullPointerException e) {
            return "NPE";
        }
    }

    /** Compara las dos y devuelve el resultado común. */
    static String compare(String where, byte[] raw, Map<String, PublicKey> keys, long now) {
        String java = outcome(Impl.JAVA, raw, keys, now);
        String rust = outcome(Impl.NATIVE, raw, keys, now);
        assertEquals(where, java, rust);
        String kind = java.startsWith("OK") ? "OK" : java;
        synchronized (OUTCOMES) {
            OUTCOMES.merge(kind, 1, Integer::sum);
        }
        return java;
    }

    @Test
    public void vectorsAtValidityBoundaries() throws Exception {
        Map<String, PublicKey> keys = BundleVectors.trusted();
        for (String name : BundleVectors.NAMES) {
            byte[] raw = BundleVectors.read(name);
            ConfigBundle b = ConfigBundle.verify(raw, keys, BundleVectors.NOW);
            for (long now : new long[] {b.issuedAt - 301, b.issuedAt - 300, BundleVectors.NOW, b.expiresAt - 1,
                    b.expiresAt, Long.MIN_VALUE, Long.MAX_VALUE, 0}) {
                compare(name + " @" + now, raw, keys, now);
            }
            assertTrue(compare(name, raw, keys, BundleVectors.NOW).startsWith("OK"));
            compare(name + " sin claves", raw, Collections.emptyMap(), BundleVectors.NOW);
            compare(name + " mapa nulo", raw, null, BundleVectors.NOW);
        }
    }

    @Test
    public void everyByteOfTheVectorsMutated() {
        Map<String, PublicKey> keys = BundleVectors.trusted();
        Random r = new Random(0xB0D1E);
        int cases = 0;
        for (String name : BundleVectors.NAMES) {
            byte[] raw = BundleVectors.read(name);
            for (int i = 0; i < raw.length; i++) {
                for (int bit : new int[] {0x01, 0x20, 0x80, 0xff}) {
                    byte[] m = raw.clone();
                    m[i] ^= (byte) bit;
                    compare(name + " octeto " + i + "^" + bit, m, keys, BundleVectors.NOW);
                    cases++;
                }
                compare(name + " truncado a " + i, Arrays.copyOf(raw, i), keys, BundleVectors.NOW);
                cases++;
            }
            for (int k = 0; k < 600; k++) {
                byte[] m = raw.clone();
                int n = 1 + r.nextInt(4);
                for (int j = 0; j < n; j++) {
                    m[r.nextInt(m.length)] = (byte) r.nextInt(256);
                }
                compare(name + " aleatorio " + k, m, keys, BundleVectors.NOW);
                String s = new String(raw, StandardCharsets.ISO_8859_1);
                int at = r.nextInt(s.length() + 1);
                String ins = s.substring(0, at) + Fuzz.pickOf(r, " ", "\n", "\u0000", ",", "}", "]", "\"", "x",
                        ",\"format\":1", ",\"key_id\":\"lab\"", "\u00ff", "=") + s.substring(at);
                compare(name + " inserción " + k, ins.getBytes(StandardCharsets.ISO_8859_1), keys, BundleVectors.NOW);
                cases += 2;
            }
        }
        System.out.println("ConfigBundleDifferentialTest: " + cases + " mutaciones de los vectores");
    }

    // ------------------------------------------------------------ catálogos al azar

    private static String kv(Random r, String key, String value) {
        String k = r.nextInt(25) == 0 ? "'" + key + "'" : r.nextInt(25) == 0 ? key : "\"" + key + "\"";
        return k + (r.nextInt(30) == 0 ? " : " : ":") + value;
    }

    private static String q(String s) {
        return "\"" + s + "\"";
    }

    private static String b64Key(Random r) {
        switch (r.nextInt(14)) {
            case 0: return q(b64(new byte[31]));
            case 1: return q(b64(new byte[33]));
            case 2: return q(b64(new byte[32]).replace("=", ""));
            case 3: return q("@" + b64(new byte[32]).substring(1));
            case 4: return "1111111111111111111111111111111111111111111";
            case 5: return "null";
            case 6: return "true";
            case 7: return q(b64(new byte[32]).replace("A=", "B="));
            case 8: return q(" " + b64(new byte[32]));
            default: {
                byte[] k = new byte[32];
                r.nextBytes(k);
                return q(b64(k));
            }
        }
    }

    private static String strings(Random r, String... normal) {
        switch (r.nextInt(14)) {
            case 0: return "[]";
            case 1: return "null";
            case 2: return q("x");
            case 3: return "[1]";
            case 4: return "[null]";
            case 5: return "[\"a\",,\"b\"]";
            case 6: return "[\"a\",]";
            case 7: return "{}";
            case 8: return "['a';'b']";
            default: {
                StringBuilder sb = new StringBuilder("[");
                for (int i = 0; i < normal.length; i++) {
                    sb.append(i == 0 ? "" : ",").append(q(normal[i]));
                }
                return sb.append(']').toString();
            }
        }
    }

    private static String num(Random r, long normal) {
        switch (r.nextInt(12)) {
            case 0: return q(Long.toString(normal));
            case 1: return Fuzz.number(r);
            case 2: return normal + ".9";
            case 3: return new BigInteger(Long.toString(normal)).multiply(BigInteger.TEN).toString() + "e-1";
            case 4: return "null";
            case 5: return q(Long.toString(normal).replace('1', '\u0661'));
            default: return Long.toString(normal);
        }
    }

    private static String provider(Random r) {
        List<String> f = new ArrayList<>();
        if (r.nextInt(12) != 0) {
            f.add(kv(r, "name", Fuzz.pickOf(r, q("lab-1"), q("proveedor ñ"), "7", "null", "{}", "[1]", "12.50",
                    q(Fuzz.text(r, 6)))));
        }
        if (r.nextInt(15) != 0) {
            f.add(kv(r, "endpoint", Fuzz.pickOf(r, q("10.0.2.2:51820"), q("[2001:db8::1]:51820"), "51820", "null",
                    q(Fuzz.text(r, 8)))));
        }
        if (r.nextInt(15) != 0) {
            f.add(kv(r, "public_key", b64Key(r)));
        }
        if (r.nextInt(3) == 0) {
            f.add(kv(r, "preshared_key", b64Key(r)));
        }
        if (r.nextInt(15) != 0) {
            f.add(kv(r, "addresses", strings(r, "10.66.0.2/32", "fd00::2/128")));
        }
        if (r.nextInt(15) != 0) {
            f.add(kv(r, "dns", strings(r, "10.66.0.1")));
        }
        if (r.nextInt(3) == 0) {
            f.add(kv(r, "allowed_ips", r.nextInt(3) == 0 ? strings(r, "::/0") : strings(r, "0.0.0.0/0", "::/0")));
        }
        if (r.nextInt(2) == 0) {
            f.add(kv(r, "mtu", Fuzz.pickOf(r, "1280", "1360", "1420", "1500", q("1360"), "1420.7", "1.42e3",
                    q("x"), "null", "true", "4294968576", "0x500", "-1280", "1360f", q(" 1360"), Fuzz.number(r))));
        }
        if (r.nextInt(3) == 0) {
            f.add(kv(r, "persistent_keepalive", Fuzz.pickOf(r, "0", "25", q("25"), "null", "x", Fuzz.number(r))));
        }
        if (r.nextInt(3) == 0) {
            f.add(kv(r, "lab_private_key", Fuzz.pickOf(r, b64Key(r), "null", "{}", "[]", "1e2", q(Fuzz.text(r, 5)))));
        }
        if (r.nextInt(10) == 0 && !f.isEmpty()) {
            f.add(f.get(r.nextInt(f.size())));
        }
        Collections.shuffle(f, r);
        return "{" + String.join(r.nextInt(15) == 0 ? ";" : ",", f) + (r.nextInt(15) == 0 ? "," : "") + "}";
    }

    /** Catálogo con perturbaciones; la mayoría bien formado. */
    static String catalog(Random r) {
        if (r.nextInt(15) == 0) {
            return Fuzz.json(r, 3);
        }
        List<String> f = new ArrayList<>();
        f.add(kv(r, "type", r.nextInt(12) == 0
                ? Fuzz.pickOf(r, q("otro"), "transport-catalog", "'transport-catalog'", "null", "1",
                        q("Transport-catalog"), q("transport-catalog "))
                : q("transport-catalog")));
        long issued = NOW - (r.nextInt(6) == 0 ? r.nextInt(1000) - 500 : 10);
        long expires = NOW + (r.nextInt(6) == 0 ? r.nextInt(200) - 100 : 3600);
        if (r.nextInt(20) != 0) {
            f.add(kv(r, "issued_at", num(r, issued)));
        }
        if (r.nextInt(20) != 0) {
            f.add(kv(r, "expires_at", num(r, expires)));
        }
        switch (r.nextInt(12)) {
            case 0: break;
            case 1: f.add(kv(r, "wireguard", "null")); break;
            case 2: f.add(kv(r, "wireguard", "{}")); break;
            case 3: f.add(kv(r, "wireguard", "{\"providers\":{}}")); break;
            case 4: f.add(kv(r, "wireguard", "{\"providers\":[1]}")); break;
            case 5: f.add(kv(r, "wireguard", "[]")); break;
            default: {
                int n = r.nextInt(3) + (r.nextInt(5) == 0 ? 0 : 1);
                StringBuilder sb = new StringBuilder("{\"providers\":[");
                for (int i = 0; i < n; i++) {
                    sb.append(i == 0 ? "" : ",").append(provider(r));
                }
                f.add(kv(r, "wireguard", sb.append("]}").toString()));
            }
        }
        if (r.nextInt(2) == 0) {
            String bridges = r.nextInt(4) == 0 ? "" : kv(r, "bridges", strings(r, "obfs4 192.0.2.3:443 4352E58420E68F5E40BF7C74FADDCCD9D1349413 cert=x", "192.0.2.4:9001"));
            String use = r.nextInt(3) == 0 ? "" : kv(r, "use_bridges", Fuzz.pickOf(r, "true", "false", q("TRUE"),
                    q("False"), "1", "null", q("si"), "{}"));
            String body = bridges + (bridges.isEmpty() || use.isEmpty() ? "" : ",") + use;
            f.add(kv(r, "tor", r.nextInt(10) == 0 ? "[]" : "{" + body + "}"));
        }
        if (r.nextInt(4) == 0) {
            f.add(kv(r, Fuzz.key(r), Fuzz.json(r, 2)));
        }
        if (r.nextInt(15) == 0) {
            f.add(f.get(r.nextInt(f.size())));
        }
        Collections.shuffle(f, r);
        String body = "{" + String.join(r.nextInt(20) == 0 ? ";" : ",", f) + "}";
        if (r.nextInt(20) == 0) {
            body += Fuzz.pickOf(r, " basura", "}", "\u0000", "\n");
        }
        return body;
    }

    private static String jq(String s) {
        return JSONObject.quote(s);
    }

    private static String textList(Random r, int min, int max, String... always) {
        List<String> items = new ArrayList<>();
        for (String a : always) {
            items.add(jq(a));
        }
        int n = min + r.nextInt(max - min + 1);
        for (int i = 0; i < n; i++) {
            items.add(jq(Fuzz.text(r, 12)));
        }
        Collections.shuffle(items, r);
        return "[" + String.join(",", items) + "]";
    }

    /**
     * Catálogo con estructura válida y contenido al azar (textos con escapes,
     * Unicode y sustitutos sueltos, listas de distintas longitudes, campos
     * opcionales presentes o no): la mayoría se acepta y se compara el
     * contenido leído campo a campo.
     */
    static String cleanCatalog(Random r) {
        List<String> f = new ArrayList<>();
        f.add("\"type\":\"transport-catalog\"");
        f.add("\"issued_at\":" + (NOW - r.nextInt(250)));
        f.add("\"expires_at\":" + (NOW + 1 + r.nextInt(1_000_000)));
        int n = r.nextInt(4);
        List<String> providers = new ArrayList<>();
        for (int i = 0; i < n; i++) {
            List<String> p = new ArrayList<>();
            if (r.nextInt(4) != 0) {
                p.add("\"name\":" + (r.nextInt(10) == 0 ? Fuzz.pickOf(r, "7", "12.50", "true", "1e2") : jq(Fuzz.text(r, 10))));
            }
            p.add("\"endpoint\":" + jq(Fuzz.text(r, 20)));
            byte[] k = new byte[32];
            r.nextBytes(k);
            p.add("\"public_key\":" + jq(b64(k)));
            if (r.nextBoolean()) {
                r.nextBytes(k);
                p.add("\"preshared_key\":" + (r.nextInt(4) == 0 ? "null" : jq(b64(k))));
            }
            p.add("\"addresses\":" + (r.nextInt(25) == 0 ? "[]" : textList(r, 1, 3)));
            p.add("\"dns\":" + textList(r, 1, 2));
            if (r.nextBoolean()) {
                // De vez en cuando sin 0.0.0.0/0: tiene que rechazarse.
                p.add("\"allowed_ips\":" + (r.nextInt(12) == 0 ? textList(r, 0, 2) : textList(r, 0, 2, "0.0.0.0/0")));
            }
            if (r.nextBoolean()) {
                p.add("\"mtu\":" + Fuzz.pickOf(r, "1280", "1360", "1420", "\"1360\"", "1420.0", "1.42e3", "1280",
                        "1360", "1420", "1500", "1281"));
            }
            if (r.nextBoolean()) {
                p.add("\"persistent_keepalive\":" + Fuzz.pickOf(r, "0", "25", Integer.toString(r.nextInt()),
                        "\"25\"", "2.5", Long.toString(r.nextLong())));
            }
            if (r.nextInt(3) == 0) {
                p.add("\"lab_private_key\":" + (r.nextInt(4) == 0 ? "null" : jq(Fuzz.text(r, 44))));
            }
            Collections.shuffle(p, r);
            providers.add("{" + String.join(",", p) + "}");
        }
        if (n > 0 || r.nextBoolean()) {
            f.add("\"wireguard\":{\"providers\":[" + String.join(",", providers) + "]}");
        }
        if (r.nextBoolean()) {
            List<String> t = new ArrayList<>();
            if (r.nextInt(4) != 0) {
                t.add("\"bridges\":" + textList(r, 0, 4));
            }
            if (r.nextInt(4) != 0) {
                t.add("\"use_bridges\":" + Fuzz.pickOf(r, "true", "false", "\"true\"", "\"FALSE\""));
            }
            f.add("\"tor\":{" + String.join(",", t) + "}");
        }
        Collections.shuffle(f, r);
        return "{" + String.join(",", f) + "}";
    }

    @Test
    public void signedRandomCatalogs() throws Exception {
        Random r = new Random(0xCA7A);
        int cases = 6_000;
        int accepted = 0;
        for (int i = 0; i < cases; i++) {
            String text = i % 2 == 0 ? cleanCatalog(r) : catalog(r);
            byte[] payload = r.nextInt(30) == 0
                    ? Fuzz.utf8ish(r, 200)
                    : text.getBytes(StandardCharsets.UTF_8);
            byte[] raw = outer(payload, sign(payload, kp));
            if (compare("catálogo " + i + ": " + text, raw, trusted, NOW).startsWith("OK")) {
                accepted++;
            }
        }
        System.out.println("ConfigBundleDifferentialTest: " + cases + " catálogos firmados, " + accepted + " aceptados");
        assertTrue("aceptados: " + accepted, accepted > cases / 3);
    }

    // ------------------------------------------------------------ firmas

    private static final BigInteger N = new BigInteger(
            "FFFFFFFF00000000FFFFFFFFFFFFFFFFBCE6FAADA7179E84F3B9CAC2FC632551", 16);

    private static byte[] derInt(byte[] magnitude, boolean pad) {
        byte[] v = magnitude;
        if (pad || (v.length > 0 && (v[0] & 0x80) != 0)) {
            byte[] p = new byte[v.length + 1];
            System.arraycopy(v, 0, p, 1, v.length);
            v = p;
        }
        byte[] out = new byte[v.length + 2];
        out[0] = 0x02;
        out[1] = (byte) v.length;
        System.arraycopy(v, 0, out, 2, v.length);
        return out;
    }

    private static byte[] unsigned(BigInteger x) {
        byte[] b = x.toByteArray();
        return b.length > 1 && b[0] == 0 ? Arrays.copyOfRange(b, 1, b.length) : b;
    }

    private static byte[] seq(byte[]... parts) {
        int len = 0;
        for (byte[] p : parts) {
            len += p.length;
        }
        byte[] out = new byte[len + 2];
        out[0] = 0x30;
        out[1] = (byte) len;
        int at = 2;
        for (byte[] p : parts) {
            System.arraycopy(p, 0, out, at, p.length);
            at += p.length;
        }
        return out;
    }

    /** (r, s) de una firma DER bien formada. */
    private static BigInteger[] rs(byte[] der) {
        int rl = der[3];
        BigInteger rr = new BigInteger(1, Arrays.copyOfRange(der, 4, 4 + rl));
        int sl = der[5 + rl];
        BigInteger ss = new BigInteger(1, Arrays.copyOfRange(der, 6 + rl, 6 + rl + sl));
        return new BigInteger[] {rr, ss};
    }

    @Test
    public void signatureEncodings() throws Exception {
        Random rnd = new Random(0x51C);
        for (int i = 0; i < 300; i++) {
            byte[] payload = catalog(rnd).getBytes(StandardCharsets.UTF_8);
            byte[] sig = sign(payload, kp);
            BigInteger[] v = rs(sig);
            BigInteger r = v[0];
            BigInteger s = v[1];
            List<byte[]> variants = new ArrayList<>();
            variants.add(sig);
            variants.add(seq(derInt(unsigned(r), false), derInt(unsigned(s), false)));
            variants.add(seq(derInt(unsigned(r), false), derInt(unsigned(N.subtract(s)), false)));
            variants.add(seq(derInt(unsigned(r), true), derInt(unsigned(s), false)));
            variants.add(seq(derInt(unsigned(s), false), derInt(unsigned(r), false)));
            variants.add(seq(derInt(new byte[] {0}, false), derInt(unsigned(s), false)));
            variants.add(seq(derInt(unsigned(r), false), derInt(unsigned(N), false)));
            variants.add(seq(derInt(unsigned(r.add(N)), false), derInt(unsigned(s), false)));
            variants.add(seq(derInt(unsigned(r), false)));
            variants.add(seq(derInt(unsigned(r), false), derInt(unsigned(s), false), derInt(new byte[] {1}, false)));
            byte[] trailing = Arrays.copyOf(sig, sig.length + 1);
            variants.add(trailing);
            byte[] longForm = new byte[sig.length + 1];
            longForm[0] = 0x30;
            longForm[1] = (byte) 0x81;
            System.arraycopy(sig, 1, longForm, 2, sig.length - 1);
            variants.add(longForm);
            byte[] p1363 = new byte[64];
            byte[] ru = unsigned(r);
            byte[] su = unsigned(s);
            System.arraycopy(ru, 0, p1363, 32 - ru.length, ru.length);
            System.arraycopy(su, 0, p1363, 64 - su.length, su.length);
            variants.add(p1363);
            variants.add(new byte[0]);
            variants.add(Arrays.copyOf(sig, rnd.nextInt(sig.length)));
            byte[] junk = new byte[rnd.nextInt(80)];
            rnd.nextBytes(junk);
            variants.add(junk);
            byte[] bitflip = sig.clone();
            bitflip[rnd.nextInt(bitflip.length)] ^= (byte) (1 << rnd.nextInt(8));
            variants.add(bitflip);
            for (int k = 0; k < variants.size(); k++) {
                compare("firma " + i + " variante " + k, outer(payload, variants.get(k)), trusted, NOW);
            }
        }
    }

    // ------------------------------------------------------------ claves de confianza

    private static PublicKey spkiKey(byte[] xy) throws Exception {
        byte[] prefix = Arrays.copyOf(kp.getPublic().getEncoded(), 27);
        byte[] der = Arrays.copyOf(prefix, 91);
        System.arraycopy(xy, 0, der, 27, 64);
        return KeyFactory.getInstance("EC").generatePublic(new X509EncodedKeySpec(der));
    }

    @Test
    public void trustedMapVariants() throws Exception {
        Random r = new Random(0x7E57);
        KeyPair p384 = generate("secp384r1");
        byte[] payload = catalog(new Random(1)).getBytes(StandardCharsets.UTF_8);
        byte[] raw = outer(payload, sign(payload, kp));
        byte[] raw384 = outer(payload, sign(payload, p384));
        List<Map<String, PublicKey>> maps = new ArrayList<>();
        maps.add(null);
        maps.add(Collections.emptyMap());
        maps.add(trusted);
        Map<String, PublicKey> nullValue = new HashMap<>();
        nullValue.put("lab", null);
        maps.add(nullValue);
        Map<String, PublicKey> nullKey = new HashMap<>(trusted);
        nullKey.put(null, kp.getPublic());
        maps.add(nullKey);
        Map<String, PublicKey> foreign = new HashMap<>();
        foreign.put("lab", p384.getPublic());
        maps.add(foreign);
        byte[] ff = new byte[64];
        Arrays.fill(ff, (byte) 0xff);
        Map<String, PublicKey> outOfField = new HashMap<>();
        outOfField.put("lab", spkiKey(ff));
        maps.add(outOfField);
        for (int i = 0; i < 20; i++) {
            byte[] xy = new byte[64];
            r.nextBytes(xy);
            Map<String, PublicKey> offCurve = new HashMap<>();
            offCurve.put("lab", spkiKey(xy));
            maps.add(offCurve);
        }
        for (int i = 0; i < maps.size(); i++) {
            compare("mapa " + i, raw, maps.get(i), NOW);
            compare("mapa " + i + " firma P-384", raw384, maps.get(i), NOW);
            compare("mapa " + i + " firma ilegible", outer(payload, new byte[] {0x30, 0x00}), maps.get(i), NOW);
        }
    }

    private static String describeKeys(Map<String, PublicKey> keys) {
        Map<String, String> sorted = new TreeMap<>();
        for (Map.Entry<String, PublicKey> e : keys.entrySet()) {
            sorted.put(e.getKey(), b64(e.getValue().getEncoded()));
        }
        return sorted.toString();
    }

    private static String parsed(Impl impl, String[] entries) {
        try {
            return describeKeys(impl.parseTrustedKeys(entries));
        } catch (NullPointerException e) {
            return "NPE";
        }
    }

    @Test
    public void trustedKeyEntries() throws Exception {
        Random r = new Random(0xC1A5E);
        KeyPair other = generate("secp256r1");
        KeyPair p384 = generate("secp384r1");
        String good = b64(kp.getPublic().getEncoded());
        String good2 = b64(other.getPublic().getEncoded());
        byte[] compressed = Arrays.copyOf(kp.getPublic().getEncoded(), 91);
        compressed[26] = 0x02;
        assertEquals("NPE", parsed(Impl.JAVA, new String[] {"lab:" + good, null}));
        assertEquals("NPE", parsed(Impl.NATIVE, new String[] {"lab:" + good, null}));
        assertEquals(parsed(Impl.JAVA, null), parsed(Impl.NATIVE, null));
        for (int i = 0; i < 3_000; i++) {
            int n = r.nextInt(5);
            String[] entries = new String[n];
            for (int k = 0; k < n; k++) {
                String id = Fuzz.pickOf(r, "lab", " lab ", "otra", "", "a:b", Fuzz.text(r, 4));
                String key;
                switch (r.nextInt(12)) {
                    case 0: key = b64(p384.getPublic().getEncoded()); break;
                    case 1: key = b64(compressed); break;
                    case 2: key = good.substring(0, r.nextInt(good.length())); break;
                    case 3: key = " " + good + "\t"; break;
                    case 4: key = good.replace("=", ""); break;
                    case 5: key = "@@@"; break;
                    case 6: key = good2; break;
                    case 7: {
                        byte[] der = kp.getPublic().getEncoded().clone();
                        der[27 + r.nextInt(64)] ^= (byte) (1 + r.nextInt(255));
                        key = b64(der);
                        break;
                    }
                    case 8: key = Fuzz.text(r, 10); break;
                    default: key = good; break;
                }
                entries[k] = r.nextInt(15) == 0 ? id + key : id + ":" + key;
            }
            assertEquals("entradas " + Arrays.toString(entries), parsed(Impl.JAVA, entries),
                    parsed(Impl.NATIVE, entries));
        }
    }

    // ------------------------------------------------------------ envoltorio exterior

    @Test
    public void outerWrapperVariants() throws Exception {
        Random r = new Random(0x0E7E);
        byte[] payload = ("{\"type\":\"transport-catalog\",\"issued_at\":" + (NOW - 10) + ",\"expires_at\":"
                + (NOW + 3600) + "}").getBytes(StandardCharsets.UTF_8);
        String sig = b64(sign(payload, kp));
        String pay = b64(payload);
        for (int i = 0; i < 4_000; i++) {
            List<String> f = new ArrayList<>();
            if (r.nextInt(15) != 0) {
                f.add(kv(r, "format", Fuzz.pickOf(r, q(FORMAT), q(FORMAT), q(FORMAT + " "), "null", "1",
                        "unbound-bundle/1", "'unbound-bundle/1'", q("unbound-bundle\\/1"), q("Unbound-bundle/1"))));
            }
            if (r.nextInt(15) != 0) {
                f.add(kv(r, "key_id", Fuzz.pickOf(r, q("lab"), q("lab"), "lab", "'lab'", q("LAB"), "7", "null",
                        q("lab "), q("l\\u0061b"), "[\"lab\"]", q(Fuzz.text(r, 3)))));
            }
            if (r.nextInt(15) != 0) {
                f.add(kv(r, "payload", Fuzz.pickOf(r, q(pay), q(pay), q(pay.replace("=", "")), q(pay + "="),
                        q(" " + pay), q(pay.substring(1)), "null", "1", q(pay.replace("/", "\\/")))));
            }
            if (r.nextInt(15) != 0) {
                f.add(kv(r, "signature", Fuzz.pickOf(r, q(sig), q(sig), q(sig.replace("=", "")),
                        q(sig.substring(0, sig.length() - 4)), "null", "0", q(sig.replace("/", "\\/")))));
            }
            if (r.nextInt(8) == 0) {
                f.add(kv(r, Fuzz.key(r), Fuzz.json(r, 1)));
            }
            if (r.nextInt(12) == 0 && !f.isEmpty()) {
                f.add(f.get(r.nextInt(f.size())));
            }
            Collections.shuffle(f, r);
            String text = "{" + String.join(",", f) + "}" + (r.nextInt(10) == 0 ? " x" : "");
            compare("exterior " + i + ": " + text, text.getBytes(StandardCharsets.UTF_8), trusted, NOW);
        }
    }

    // ------------------------------------------------------------ diferencias conocidas

    @Test
    public void nestingBeyond512LevelsIsRejectedByRust() throws Exception {
        // Diferencia documentada (net/README.md): Rust rechaza más de 512
        // niveles; en Java el límite depende de la pila. Solo puede ocurrir
        // en un paquete firmado por la clave de confianza.
        String deep = "[".repeat(600) + "]".repeat(600);
        byte[] payload = ("{\"type\":\"transport-catalog\",\"issued_at\":" + (NOW - 10) + ",\"expires_at\":"
                + (NOW + 3600) + ",\"x\":" + deep + "}").getBytes(StandardCharsets.UTF_8);
        byte[] raw = outer(payload, sign(payload, kp));
        assertEquals("ERR INVALID paquete mal formado", outcome(Impl.NATIVE, raw, trusted, NOW));
        String java = outcome(Impl.JAVA, raw, trusted, NOW);
        assertTrue(java, java.startsWith("OK") || java.equals("ERR INVALID paquete mal formado"));
    }

    @Test
    public void oversizedBundle() throws Exception {
        byte[] payload = ("{\"type\":\"transport-catalog\",\"pad\":\"" + "x".repeat(ConfigBundle.MAX_BYTES)
                + "\"}").getBytes(StandardCharsets.UTF_8);
        compare("grande", outer(payload, sign(payload, kp)), trusted, NOW);
        compare("vacío", new byte[0], trusted, NOW);
        compare("nulo", null, trusted, NOW);
    }

    @org.junit.AfterClass
    public static void summary() {
        System.out.println("ConfigBundleDifferentialTest: resultados " + OUTCOMES);
    }
}
