package com.neomambi.unbound.tunnel.core;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertTrue;

import java.util.List;
import java.util.Random;

import org.json.JSONException;
import org.json.JSONObject;
import org.junit.BeforeClass;
import org.junit.Test;

/**
 * Prueba diferencial del JSON del motor: entradas al azar (cadenas con
 * caracteres de escape, sustitutos sueltos, nulls en listas y campos,
 * generaciones extremas) dan el mismo texto, octeto a octeto, en
 * {@link EngineConfig} y {@link NativeEngineConfig}. Además se comprueba
 * que los dos textos son el mismo objeto JSON una vez analizados.
 */
public class EngineConfigDifferentialTest {

    static final int CASES = 20_000;

    @BeforeClass
    public static void requireNative() {
        Impl.requireNative();
    }

    private static long generation(Random r) {
        return Fuzz.pickOf(r, 0L, 1L, -1L, Long.MAX_VALUE, Long.MIN_VALUE, r.nextLong(), (long) r.nextInt(1000));
    }

    static ConfigBundle.WireGuardProvider provider(Random r) {
        if (r.nextInt(12) == 0) {
            return null;
        }
        return new ConfigBundle.WireGuardProvider(Fuzz.textOrNull(r, 8), Fuzz.textOrNull(r, 20),
                Fuzz.textOrNull(r, 44), Fuzz.textOrNull(r, 44), Fuzz.list(r, 4), Fuzz.list(r, 3),
                Fuzz.list(r, 3), r.nextInt(), Fuzz.pick(r, 0, 25, -1, Integer.MAX_VALUE, Integer.MIN_VALUE),
                Fuzz.textOrNull(r, 44));
    }

    /** Direcciones del túnel: las de referencia, unas al azar válidas o cadenas cualesquiera y nulls. */
    static TunAddresses tun(Random r) {
        switch (r.nextInt(3)) {
            case 0:
                return TunAddresses.FIXED;
            case 1:
                return TunAddresses.random(r);
            default:
                return new TunAddresses(Fuzz.textOrNull(r, 16), Fuzz.textOrNull(r, 16),
                        Fuzz.textOrNull(r, 16), Fuzz.textOrNull(r, 16));
        }
    }

    private static void same(String where, String java, String rust) {
        assertEquals(where, java, rust);
        if (java != null) {
            // Canonicalización: los dos textos analizados y reescritos coinciden.
            try {
                assertEquals(where, new JSONObject(java).toString(), new JSONObject(rust).toString());
            } catch (JSONException e) {
                throw new AssertionError(where, e);
            }
        }
    }

    @Test
    public void torConfigIsIdentical() {
        Random r = new Random(0xE7C0);
        for (int i = 0; i < CASES; i++) {
            long g = generation(r);
            String state = Fuzz.textOrNull(r, 20);
            String cache = Fuzz.textOrNull(r, 20);
            List<String> bridges = Fuzz.list(r, 4);
            boolean use = r.nextBoolean();
            boolean low = r.nextBoolean();
            TunAddresses t = tun(r);
            boolean mesh = r.nextBoolean();
            same("caso " + i, EngineConfig.tor(g, state, cache, bridges, use, low, t, mesh),
                    NativeEngineConfig.tor(g, state, cache, bridges, use, low, t, mesh));
        }
    }

    @Test
    public void vpnConfigIsIdentical() {
        Random r = new Random(0xE7C1);
        int produced = 0;
        for (int i = 0; i < CASES; i++) {
            long g = generation(r);
            ConfigBundle.WireGuardProvider p = provider(r);
            String key = Fuzz.textOrNull(r, 44);
            String state = Fuzz.textOrNull(r, 20);
            String cache = Fuzz.textOrNull(r, 20);
            TunAddresses t = tun(r);
            String java = EngineConfig.vpn(g, p, key, state, cache, t);
            same("caso " + i, java, NativeEngineConfig.vpn(g, p, key, state, cache, t));
            if (java != null) {
                produced++;
            }
        }
        assertTrue(produced > CASES / 2);
    }

    @Test
    public void realProviderFromABundle() throws Exception {
        ConfigBundle b = ConfigBundle.verify(BundleVectors.read("full.unbound"), BundleVectors.trusted(),
                BundleVectors.NOW);
        ConfigBundle.WireGuardProvider p = b.wireguard.get(0);
        String java = EngineConfig.vpn(9, p, p.labPrivateKey, "/datos/vpn", "/cache");
        assertNotNull(java);
        assertEquals(java, NativeEngineConfig.vpn(9, p, p.labPrivateKey, "/datos/vpn", "/cache"));
    }
}
