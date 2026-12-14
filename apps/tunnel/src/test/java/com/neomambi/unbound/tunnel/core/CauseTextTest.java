package com.neomambi.unbound.tunnel.core;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertTrue;

import com.neomambi.unbound.common.TunnelStatus;
import org.junit.Test;

public class CauseTextTest {

    @Test
    public void engineCodesAreExplainedAndKeptForSupport() {
        String t = TunnelStatus.describeCause("bootstrap-timeout");
        assertTrue(t, t.contains("puentes"));
        assertTrue(t, t.endsWith("(bootstrap-timeout)"));
        assertTrue(TunnelStatus.describeCause("pt-unsupported").contains("obfs4"));
        assertTrue(TunnelStatus.describeCause("invalid-config:tor.bridges").endsWith("(invalid-config:tor.bridges)"));
        assertTrue(TunnelStatus.describeCause("bootstrap 40%").startsWith("Conectando con Tor"));
    }

    @Test
    public void serviceTextAndUnknownCodesPassThrough() {
        assertEquals("sin red", TunnelStatus.describeCause("sin red"));
        assertEquals("cambio de modo", TunnelStatus.describeCause("cambio de modo"));
        assertEquals("algo-nuevo", TunnelStatus.describeCause("algo-nuevo"));
        assertEquals("", TunnelStatus.describeCause(null));
        assertEquals("", TunnelStatus.describeCause(""));
    }
}
