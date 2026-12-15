// SPDX-License-Identifier: GPL-3.0-or-later
package com.neomambi.unbound.tunnel.core;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;

import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.Random;
import org.junit.Before;
import org.junit.Test;

/**
 * Prueba diferencial de las reglas de los servicios: las mismas entradas al
 * azar (y sus extremos) a Java y a Rust, comparando resultados, estado y
 * consultas al entorno en orden.
 */
public class ServiceRulesDifferentialTest {

    private static final ServiceRuleSet JAVA = ServiceRules.JAVA;
    private static final ServiceRuleSet RUST = NativeServiceRules.RUST;

    private static final int[] UID_EDGES = {
        0, 1, -1, 1000, 10123, 99999, 100000, 100001, 1010123, Integer.MAX_VALUE, Integer.MIN_VALUE,
    };
    private static final long[] TIME_EDGES = {
        0, 1, -1, 119_999, 120_000, 120_001, Long.MAX_VALUE, Long.MIN_VALUE, Long.MAX_VALUE - 120_000,
    };

    @Before
    public void needsRust() {
        Impl.requireNative();
    }

    private static int uid(Random r) {
        return r.nextInt(3) == 0 ? UID_EDGES[r.nextInt(UID_EDGES.length)] : r.nextInt(2_000_000) - 10;
    }

    private static long time(Random r) {
        return r.nextInt(3) == 0 ? TIME_EDGES[r.nextInt(TIME_EDGES.length)] : r.nextInt(400_000);
    }

    /** Resultado o excepción (clase y mensaje), para comparar. */
    private interface Call {
        Object run();
    }

    private static String outcome(Call c) {
        try {
            Object v = c.run();
            return v instanceof long[] ? Arrays.toString((long[]) v) : String.valueOf(v);
        } catch (RuntimeException e) {
            return e.getClass().getName() + ": " + e.getMessage();
        }
    }

    @Test
    public void callerVerdicts() {
        Random r = new Random(0xCA11);
        for (int i = 0; i < 50_000; i++) {
            int caller = uid(r);
            int me = r.nextBoolean() ? caller + r.nextInt(5) - 2 : uid(r);
            int sig = r.nextInt(3);
            List<String> javaCalls = new ArrayList<>();
            List<String> rustCalls = new ArrayList<>();
            String j = outcome(() -> JAVA.callerVerdict(caller, me, () -> signature(sig, javaCalls)));
            String n = outcome(() -> RUST.callerVerdict(caller, me, () -> signature(sig, rustCalls)));
            String at = caller + " " + me + " " + sig;
            assertEquals(at, j, n);
            assertEquals(at, javaCalls, rustCalls);
        }
    }

    private static boolean signature(int kind, List<String> calls) {
        calls.add("sig");
        if (kind == 2) {
            throw new IllegalStateException("pm");
        }
        return kind == 1;
    }

    @Test
    public void gateSequences() {
        Random r = new Random(0x6A7E);
        for (int run = 0; run < 2_000; run++) {
            long[] gj = new long[2];
            long[] gn = new long[2];
            long seed = r.nextLong();
            Random rj = new Random(seed);
            Random rn = new Random(seed);
            for (int step = 0; step < 20; step++) {
                long now = time(r);
                if (r.nextInt(3) == 0) {
                    // Fuente con ceros y algún fallo.
                    String j = outcome(() -> JAVA.gateIssue(gj, now, () -> next(rj)));
                    String n = outcome(() -> RUST.gateIssue(gn, now, () -> next(rn)));
                    assertEquals(j, n);
                } else {
                    long candidate = r.nextBoolean() ? gj[0] : (r.nextBoolean() ? 0 : r.nextLong());
                    assertEquals(JAVA.gateConsume(gj, candidate, now), RUST.gateConsume(gn, candidate, now));
                }
                assertArrayEquals(gj, gn);
            }
        }
    }

    private static long next(Random r) {
        int k = r.nextInt(8);
        if (k == 0) {
            throw new IllegalStateException("rng");
        }
        return k < 3 ? 0 : r.nextLong();
    }

    @Test
    public void modeChanges() {
        Random r = new Random(0x30DE);
        for (int i = 0; i < 30_000; i++) {
            boolean valid = r.nextInt(4) != 0;
            int mode = r.nextInt(3) == 0 ? r.nextInt() : r.nextInt(6) - 1;
            int consent = r.nextInt(3);
            int configured = r.nextInt(3);
            List<String> cj = new ArrayList<>();
            List<String> cn = new ArrayList<>();
            String j = outcome(() -> JAVA.modeChange(valid, mode, env(consent, configured, cj)));
            String n = outcome(() -> RUST.modeChange(valid, mode, env(consent, configured, cn)));
            String at = valid + " " + mode + " " + consent + " " + configured;
            assertEquals(at, j, n);
            assertEquals(at, cj, cn);
        }
    }

    /** 0 = no, 1 = sí, 2 = lanza. */
    private static ServiceRuleSet.ModeEnv env(int consent, int configured, List<String> calls) {
        return new ServiceRuleSet.ModeEnv() {
            @Override
            public boolean needsConsent() {
                calls.add("consent");
                if (consent == 2) {
                    throw new IllegalStateException("prepare");
                }
                return consent == 1;
            }

            @Override
            public boolean vpnConfigured() {
                calls.add("configured");
                if (configured == 2) {
                    throw new SecurityException("keystore");
                }
                return configured == 1;
            }

            @Override
            public void apply(int mode) {
                calls.add("apply " + mode);
            }
        };
    }

    @Test
    public void restartSequences() {
        Random r = new Random(0x6A2D);
        for (int run = 0; run < 3_000; run++) {
            long[] recentJ = new long[0];
            long[] recentN = new long[0];
            long now = r.nextInt(3) == 0 ? TIME_EDGES[r.nextInt(TIME_EDGES.length)] : r.nextInt(100_000);
            for (int step = 0; step < 15; step++) {
                long[] j = JAVA.restartDelay(recentJ, now);
                long[] n = RUST.restartDelay(recentN, now);
                assertArrayEquals(j, n);
                recentJ = Arrays.copyOfRange(j, 1, j.length);
                recentN = Arrays.copyOfRange(n, 1, n.length);
                now += r.nextInt(4) == 0 ? r.nextInt(120_000) : r.nextInt(20_000);
            }
        }
        // Estados arbitrarios, desordenados incluidos.
        for (int i = 0; i < 20_000; i++) {
            long[] recent = new long[r.nextInt(6)];
            for (int k = 0; k < recent.length; k++) {
                recent[k] = time(r);
            }
            long now = time(r);
            assertArrayEquals(JAVA.restartDelay(recent, now), RUST.restartDelay(recent, now));
        }
    }

    @Test
    public void addressesForAllSeedBytes() {
        Random r = new Random(0x7A5E);
        for (int i = 0; i < 40_000; i++) {
            byte[] seed = new byte[r.nextInt(12) == 0 ? r.nextInt(10) : TunAddresses.SEED_BYTES];
            r.nextBytes(seed);
            assertEquals(outcome(() -> JAVA.tunAddresses(seed)), outcome(() -> RUST.tunAddresses(seed)));
        }
        assertEquals(outcome(() -> JAVA.tunAddresses(null)), outcome(() -> RUST.tunAddresses(null)));
    }

    @Test
    public void smallRules() {
        for (int sdk = -1; sdk <= 40; sdk++) {
            assertEquals(JAVA.ownerRestrictions(sdk), RUST.ownerRestrictions(sdk));
        }
        for (int sdk : new int[] {Integer.MIN_VALUE, Integer.MAX_VALUE}) {
            assertEquals(JAVA.ownerRestrictions(sdk), RUST.ownerRestrictions(sdk));
        }
        String[] values = {null, "", "off", "OFF", "off ", "opportunistic", "hostname", "lite", "Lite", "lite\u0000",
            "android.intent.action.BOOT_COMPLETED", "android.intent.action.LOCKED_BOOT_COMPLETED",
            "android.intent.action.MY_PACKAGE_REPLACED", "android.intent.action.BOOT_COMPLETED ",
            "\ud800", "lité"};
        long[] mems = {Long.MIN_VALUE, -1, 0, 1, ServiceRules.LOW_MEMORY_BYTES - 1, ServiceRules.LOW_MEMORY_BYTES,
            ServiceRules.LOW_MEMORY_BYTES + 1, Long.MAX_VALUE};
        for (String v : values) {
            assertEquals(v, JAVA.isSystemBoot(v), RUST.isSystemBoot(v));
            for (int sdk = 20; sdk <= 40; sdk++) {
                assertEquals(v + " " + sdk, JAVA.privateDnsWanted(sdk, v), RUST.privateDnsWanted(sdk, v));
            }
            for (int flags = 0; flags < 4; flags++) {
                for (long m : mems) {
                    boolean am = (flags & 1) != 0;
                    boolean low = (flags & 2) != 0;
                    assertEquals(v + " " + flags + " " + m, JAVA.lowMemory(v, am, low, m), RUST.lowMemory(v, am, low, m));
                }
            }
        }
        for (ConfigBundle.Error e : ConfigBundle.Error.values()) {
            assertEquals(e.name(), JAVA.importResult(e), RUST.importResult(e));
        }
        assertEquals(JAVA.importResult(null), RUST.importResult(null));
        for (boolean b : new boolean[] {false, true}) {
            assertEquals(JAVA.configuredModes(b), RUST.configuredModes(b));
            assertEquals(JAVA.stoppedCause(b), RUST.stoppedCause(b));
            for (boolean c : new boolean[] {false, true}) {
                assertEquals(JAVA.useLabKey(b, c), RUST.useLabKey(b, c));
            }
        }
    }
}
