// SPDX-License-Identifier: GPL-3.0-or-later
package com.neomambi.unbound.tunnel;

import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

import org.junit.Test;

/** R-05: el receptor de arranque solo atiende las difusiones del sistema. */
public class BootReceiverTest {

    @Test
    public void onlyTheProtectedBootBroadcastsStartTheTunnel() {
        assertTrue(BootReceiver.isSystemBoot("android.intent.action.LOCKED_BOOT_COMPLETED"));
        assertTrue(BootReceiver.isSystemBoot("android.intent.action.BOOT_COMPLETED"));
        assertTrue(BootReceiver.isSystemBoot("android.intent.action.MY_PACKAGE_REPLACED"));
        // Lo que puede mandar cualquier app con un intent explícito.
        assertFalse(BootReceiver.isSystemBoot(null));
        assertFalse(BootReceiver.isSystemBoot(""));
        assertFalse(BootReceiver.isSystemBoot("com.example.START"));
        assertFalse(BootReceiver.isSystemBoot("android.intent.action.boot_completed"));
        assertFalse(BootReceiver.isSystemBoot("android.intent.action.PACKAGE_REPLACED"));
    }
}
