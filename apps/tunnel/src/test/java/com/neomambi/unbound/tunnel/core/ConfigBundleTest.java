package com.neomambi.unbound.tunnel.core;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.fail;

import java.nio.charset.StandardCharsets;
import java.security.KeyPair;
import java.security.KeyPairGenerator;
import java.security.PublicKey;
import java.security.Signature;
import java.security.spec.ECGenParameterSpec;
import java.util.Base64;
import java.util.List;
import java.util.Map;

import org.json.JSONObject;
import org.junit.Before;
import org.junit.Test;
import org.junit.runner.RunWith;
import org.junit.runners.Parameterized;

/** Paquetes firmados, contra Java y contra Rust. */
@RunWith(Parameterized.class)
public class ConfigBundleTest {

    @Parameterized.Parameters(name = "{0}")
    public static List<Object[]> impls() {
        return Impl.both();
    }

    private final Impl impl;

    public ConfigBundleTest(Impl impl) {
        this.impl = impl;
        impl.check();
    }

    private static final long NOW = 1_800_000_000L;
    private KeyPair kp;
    private Map<String, PublicKey> trusted;

    @Before
    public void setUp() throws Exception {
        KeyPairGenerator g = KeyPairGenerator.getInstance("EC");
        g.initialize(new ECGenParameterSpec("secp256r1"));
        kp = g.generateKeyPair();
        String entry = "lab:" + Base64.getEncoder().encodeToString(kp.getPublic().getEncoded());
        trusted = impl.parseTrustedKeys(new String[] {entry, "roto", "x:@@@"});
        assertEquals(1, trusted.size());
    }

    private static String key32() {
        return Base64.getEncoder().encodeToString(new byte[32]);
    }

    private String payload(long issued, long expires, int mtu) throws Exception {
        JSONObject provider = new JSONObject()
                .put("name", "lab-1")
                .put("endpoint", "10.0.2.2:51820")
                .put("public_key", key32())
                .put("addresses", new org.json.JSONArray().put("10.66.0.2/32"))
                .put("dns", new org.json.JSONArray().put("10.66.0.1"))
                .put("mtu", mtu);
        return new JSONObject()
                .put("type", "transport-catalog")
                .put("issued_at", issued)
                .put("expires_at", expires)
                .put("wireguard", new JSONObject().put("providers", new org.json.JSONArray().put(provider)))
                .toString();
    }

    private byte[] sign(String payload, KeyPair signer) throws Exception {
        byte[] p = payload.getBytes(StandardCharsets.UTF_8);
        Signature s = Signature.getInstance("SHA256withECDSA");
        s.initSign(signer.getPrivate());
        s.update((ConfigBundle.FORMAT + "\n").getBytes(StandardCharsets.UTF_8));
        s.update(p);
        return new JSONObject()
                .put("format", ConfigBundle.FORMAT)
                .put("key_id", "lab")
                .put("payload", Base64.getEncoder().encodeToString(p))
                .put("signature", Base64.getEncoder().encodeToString(s.sign()))
                .toString().getBytes(StandardCharsets.UTF_8);
    }

    private void expect(byte[] raw, ConfigBundle.Error error) {
        try {
            impl.verify(raw, trusted, NOW);
            fail("se esperaba " + error);
        } catch (ConfigBundle.BundleException e) {
            assertEquals(error, e.error);
        }
    }

    @Test
    public void validBundle() throws Exception {
        ConfigBundle b = impl.verify(sign(payload(NOW - 10, NOW + 3600, 1280), kp), trusted, NOW);
        assertEquals(1, b.wireguard.size());
        assertEquals("10.0.2.2:51820", b.wireguard.get(0).endpoint);
    }

    @Test
    public void tamperedPayloadRejected() throws Exception {
        byte[] raw = sign(payload(NOW - 10, NOW + 3600, 1280), kp);
        JSONObject o = new JSONObject(new String(raw, StandardCharsets.UTF_8));
        String other = payload(NOW - 10, NOW + 999999, 1280);
        o.put("payload", Base64.getEncoder().encodeToString(other.getBytes(StandardCharsets.UTF_8)));
        expect(o.toString().getBytes(StandardCharsets.UTF_8), ConfigBundle.Error.BAD_SIGNATURE);
    }

    @Test
    public void unknownSignerRejected() throws Exception {
        KeyPairGenerator g = KeyPairGenerator.getInstance("EC");
        g.initialize(new ECGenParameterSpec("secp256r1"));
        expect(sign(payload(NOW - 10, NOW + 3600, 1280), g.generateKeyPair()), ConfigBundle.Error.BAD_SIGNATURE);
    }

    @Test
    public void expiredAndWrongClock() throws Exception {
        expect(sign(payload(NOW - 7200, NOW - 1, 1280), kp), ConfigBundle.Error.EXPIRED);
        expect(sign(payload(NOW + 86400, NOW + 90000, 1280), kp), ConfigBundle.Error.NOT_YET_VALID);
    }

    @Test
    public void untestedMtuRejected() throws Exception {
        expect(sign(payload(NOW - 10, NOW + 3600, 1500), kp), ConfigBundle.Error.INVALID);
    }

    @Test
    public void garbageRejected() {
        expect("no es json".getBytes(StandardCharsets.UTF_8), ConfigBundle.Error.INVALID);
        expect(new byte[0], ConfigBundle.Error.INVALID);
        expect(new byte[ConfigBundle.MAX_BYTES + 1], ConfigBundle.Error.INVALID);
    }
}
