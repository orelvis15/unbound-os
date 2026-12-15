// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore;

import static com.neomambi.unbound.meshcore.ServiceRuleSet.CALLER_BAD_SIGNATURE;
import static com.neomambi.unbound.meshcore.ServiceRuleSet.CALLER_OK;
import static com.neomambi.unbound.meshcore.ServiceRuleSet.CALLER_OTHER_USER;
import static com.neomambi.unbound.meshcore.ServiceRules.MAX_BODY_BYTES;
import static com.neomambi.unbound.meshcore.ServiceRules.MAX_TTL_MILLIS;
import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertSame;
import static org.junit.Assert.assertTrue;
import static org.junit.Assert.fail;

import java.util.List;
import java.util.concurrent.atomic.AtomicInteger;
import org.junit.Test;
import org.junit.runner.RunWith;
import org.junit.runners.Parameterized;
import org.junit.runners.Parameterized.Parameter;
import org.junit.runners.Parameterized.Parameters;

/** Las reglas de {@code MeshService}, con Java y con Rust. */
@RunWith(Parameterized.class)
public class ServiceRulesTest {

    @Parameters(name = "{0}")
    public static List<Object[]> impls() {
        return Impl.parameters();
    }

    @Parameter
    public Impl impl;

    private static final int ME = 10_123;

    /** Veredicto y cuántas veces se consultó la firma. */
    private int[] verdict(int caller, int mine, boolean signature) {
        AtomicInteger asked = new AtomicInteger();
        int v = impl.rules().callerVerdict(caller, mine, () -> {
            asked.incrementAndGet();
            return signature;
        });
        return new int[] {v, asked.get()};
    }

    @Test
    public void ownProcessWithoutAskingTheSignature() {
        assertArrayEquals(new int[] {CALLER_OK, 0}, verdict(ME, ME, false));
    }

    @Test
    public void sameUserDependsOnTheSignature() {
        assertArrayEquals(new int[] {CALLER_OK, 1}, verdict(10_001, ME, true));
        assertArrayEquals(new int[] {CALLER_BAD_SIGNATURE, 1}, verdict(10_001, ME, false));
        assertArrayEquals(new int[] {CALLER_BAD_SIGNATURE, 1}, verdict(1000, ME, false));
        assertArrayEquals(new int[] {CALLER_OK, 1}, verdict(99_999, ME, true));
    }

    @Test
    public void otherUsersAreRejectedWithoutAskingTheSignature() {
        assertArrayEquals(new int[] {CALLER_OTHER_USER, 0}, verdict(1_010_123, ME, true));
        assertArrayEquals(new int[] {CALLER_OTHER_USER, 0}, verdict(ME, 1_010_123, true));
        assertArrayEquals(new int[] {CALLER_OTHER_USER, 0}, verdict(100_000, ME, true));
    }

    @Test
    public void negativeUidsTruncateTowardZero() {
        assertArrayEquals(new int[] {CALLER_BAD_SIGNATURE, 1}, verdict(-1, ME, false));
        assertArrayEquals(new int[] {CALLER_OTHER_USER, 0}, verdict(-100_000, ME, true));
        assertArrayEquals(new int[] {CALLER_OTHER_USER, 0}, verdict(Integer.MIN_VALUE, ME, true));
    }

    @Test
    public void signatureExceptionsReachTheCaller() {
        IllegalStateException thrown = new IllegalStateException("gestor de paquetes");
        try {
            impl.rules().callerVerdict(10_001, ME, () -> {
                throw thrown;
            });
            fail("sin excepción");
        } catch (IllegalStateException e) {
            assertSame(thrown, e);
        }
        // Si no hace falta, ni la excepción ni un proveedor nulo importan.
        assertEquals(CALLER_OTHER_USER, impl.rules().callerVerdict(1_010_001, ME, () -> {
            throw thrown;
        }));
        assertEquals(CALLER_OK, impl.rules().callerVerdict(ME, ME, null));
        try {
            impl.rules().callerVerdict(10_001, ME, null);
            fail("sin excepción");
        } catch (NullPointerException expected) {
            // igual que Java
        }
    }

    @Test
    public void sendArguments() {
        ServiceRuleSet r = impl.rules();
        assertTrue(r.sendArgsValid(true, 1, 1));
        assertTrue(r.sendArgsValid(true, MAX_BODY_BYTES, MAX_TTL_MILLIS));
        assertFalse("sin contacto", r.sendArgsValid(false, 1, 1));
        assertFalse("cuerpo nulo", r.sendArgsValid(true, -1, 1));
        assertFalse("cuerpo vacío", r.sendArgsValid(true, 0, 1));
        assertFalse(r.sendArgsValid(true, MAX_BODY_BYTES + 1, 1));
        assertFalse(r.sendArgsValid(true, 1, 0));
        assertFalse(r.sendArgsValid(true, 1, -1));
        assertFalse(r.sendArgsValid(true, 1, MAX_TTL_MILLIS + 1));
        assertFalse(r.sendArgsValid(true, Integer.MAX_VALUE, Long.MAX_VALUE));
        assertFalse(r.sendArgsValid(true, Integer.MIN_VALUE, Long.MIN_VALUE));
    }

    @Test
    public void batteryLevels() {
        ServiceRuleSet r = impl.rules();
        assertArrayEquals(new int[] {50, 0}, r.battery(50, 100, 1));
        assertArrayEquals(new int[] {42, 1}, r.battery(3, 7, ServiceRules.BATTERY_STATUS_CHARGING));
        assertArrayEquals(new int[] {100, 1}, r.battery(100, 100, ServiceRules.BATTERY_STATUS_FULL));
        assertArrayEquals(new int[] {0, 0}, r.battery(0, 100, 3));
        assertNull(r.battery(-1, 100, 2));
        assertNull(r.battery(50, 0, 2));
        assertNull(r.battery(50, -100, 2));
        // Desbordamiento de int, el mismo en las dos.
        assertArrayEquals(new int[] {30_000_000 * 100, 0}, r.battery(30_000_000, 1, 4));
        assertArrayEquals(new int[] {Integer.MAX_VALUE * 100 / 3, 1}, r.battery(Integer.MAX_VALUE, 3, 2));
    }
}
