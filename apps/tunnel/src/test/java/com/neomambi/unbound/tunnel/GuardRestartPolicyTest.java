// SPDX-License-Identifier: GPL-3.0-or-later
package com.neomambi.unbound.tunnel;

import static org.junit.Assert.assertEquals;

import org.junit.Test;

/** Rearranques del vigía: inmediatos al principio, espaciados si se repiten. */
public class GuardRestartPolicyTest {

    @Test
    public void threeImmediateRestartsThenBackoffWithinAMinute() {
        GuardService.RestartPolicy p = new GuardService.RestartPolicy();
        assertEquals(0, p.delayFor(1_000));
        assertEquals(0, p.delayFor(5_000));
        assertEquals(0, p.delayFor(9_000));
        assertEquals(GuardService.RestartPolicy.BACKOFF_MS, p.delayFor(12_000));
    }

    @Test
    public void restartsOlderThanTheWindowAreForgotten() {
        GuardService.RestartPolicy p = new GuardService.RestartPolicy();
        p.delayFor(0);
        p.delayFor(1_000);
        p.delayFor(2_000);
        // Un minuto después de los tres primeros, vuelve a ser inmediato.
        assertEquals(0, p.delayFor(62_000));
    }

    @Test
    public void aDeferredRestartCountsAtItsOwnTime() {
        GuardService.RestartPolicy p = new GuardService.RestartPolicy();
        p.delayFor(0);
        p.delayFor(0);
        p.delayFor(0);
        // Diferido a los 30 s: cuenta en la ventana hasta los 90 s.
        assertEquals(GuardService.RestartPolicy.BACKOFF_MS, p.delayFor(0));
        assertEquals(0, p.delayFor(60_000)); // los tres primeros ya caducaron
        assertEquals(0, p.delayFor(60_001));
        assertEquals(GuardService.RestartPolicy.BACKOFF_MS, p.delayFor(60_002));
    }
}
