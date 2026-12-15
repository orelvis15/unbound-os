// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;

import java.util.Random;
import org.junit.Before;
import org.junit.Test;

/**
 * Java ({@link ServiceRules}) y Rust ({@link NativeServiceRules}) con las
 * mismas entradas al azar (semilla fija), incluidos los extremos de cada tipo.
 */
public class ServiceRulesDifferentialTest {

    private static final int[] EDGE_INTS = {
        Integer.MIN_VALUE, -100_001, -100_000, -99_999, -1, 0, 1, 2, 5, 99, 100, 101,
        99_999, 100_000, 100_001, 16_274, 16_275, 16_276, 21_474_836, 21_474_837, Integer.MAX_VALUE,
    };
    private static final long[] EDGE_LONGS = {
        Long.MIN_VALUE, -1, 0, 1, 86_399_999, 86_400_000, 86_400_001, Long.MAX_VALUE,
    };

    private final ServiceRuleSet java = ServiceRules.JAVA;
    private ServiceRuleSet rust;

    @Before
    public void loadRust() {
        rust = Impl.RUST.rules();
    }

    private static int anyInt(Random r) {
        switch (r.nextInt(4)) {
            case 0:
                return EDGE_INTS[r.nextInt(EDGE_INTS.length)];
            case 1:
                return r.nextInt();
            case 2:
                return r.nextInt(201) - 100;
            default:
                return r.nextInt(3) * 100_000 + r.nextInt(20_000);
        }
    }

    private static long anyLong(Random r) {
        switch (r.nextInt(3)) {
            case 0:
                return EDGE_LONGS[r.nextInt(EDGE_LONGS.length)];
            case 1:
                return r.nextLong();
            default:
                return r.nextInt(200_000_000) - 50_000_000L;
        }
    }

    @Test
    public void callerVerdicts() {
        Random r = new Random(0x5e57);
        for (int i = 0; i < 50_000; i++) {
            int caller = anyInt(r);
            int mine = r.nextBoolean() ? caller : anyInt(r);
            boolean sig = r.nextBoolean();
            int[] askedJava = {0};
            int[] askedRust = {0};
            int vj = java.callerVerdict(caller, mine, () -> ++askedJava[0] > 0 && sig);
            int vr = rust.callerVerdict(caller, mine, () -> ++askedRust[0] > 0 && sig);
            String what = caller + " " + mine + " " + sig;
            assertEquals(what, vj, vr);
            assertEquals(what, askedJava[0], askedRust[0]);
        }
    }

    @Test
    public void sendArguments() {
        Random r = new Random(0x5e58);
        for (int i = 0; i < 100_000; i++) {
            boolean contact = r.nextInt(8) != 0;
            int len = anyInt(r);
            long ttl = anyLong(r);
            assertEquals(contact + " " + len + " " + ttl,
                    java.sendArgsValid(contact, len, ttl), rust.sendArgsValid(contact, len, ttl));
        }
    }

    @Test
    public void batteryLevels() {
        Random r = new Random(0x5e59);
        for (int i = 0; i < 100_000; i++) {
            int level = anyInt(r);
            int scale = anyInt(r);
            int status = r.nextInt(3) == 0 ? anyInt(r) : r.nextInt(7) - 1;
            assertArrayEquals(level + " " + scale + " " + status,
                    java.battery(level, scale, status), rust.battery(level, scale, status));
        }
    }
}
