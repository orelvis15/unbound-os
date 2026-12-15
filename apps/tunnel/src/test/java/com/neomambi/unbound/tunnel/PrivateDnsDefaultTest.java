// SPDX-License-Identifier: GPL-3.0-or-later
package com.neomambi.unbound.tunnel;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertNull;

import org.junit.Test;

/** §2: el DNS privado del sistema queda desactivado por defecto, sin pisar la elección del usuario. */
public class PrivateDnsDefaultTest {

    @Test
    public void usesTheAospDefaultModeKeyAndOffValue() {
        // ConnectivitySettingsManager.PRIVATE_DNS_DEFAULT_MODE y PRIVATE_DNS_MODE_OFF_STRING.
        assertEquals("private_dns_default_mode", PrivateDnsDefault.KEY);
        assertEquals("off", PrivateDnsDefault.OFF);
    }

    @Test
    public void android8HasNoPrivateDnsAndIsLeftAlone() {
        assertNull(PrivateDnsDefault.wanted(26, null));
        assertNull(PrivateDnsDefault.wanted(27, "opportunistic"));
    }

    @Test
    public void unsetOrOtherDefaultsBecomeOff() {
        assertEquals("off", PrivateDnsDefault.wanted(28, null));
        assertEquals("off", PrivateDnsDefault.wanted(35, ""));
        assertEquals("off", PrivateDnsDefault.wanted(35, "opportunistic"));
        assertEquals("off", PrivateDnsDefault.wanted(35, "hostname"));
        assertEquals("off", PrivateDnsDefault.wanted(37, "OFF"));
    }

    @Test
    public void alreadyOffWritesNothing() {
        assertNull(PrivateDnsDefault.wanted(28, "off"));
        assertNull(PrivateDnsDefault.wanted(35, "off"));
    }
}
