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
    @Test
    public void lastFailureIsShownOnlyWhileNotConnected() {
        String t = TunnelStatus.describeWithLastFailure(
                TunnelStatus.STATE_CONNECTING, "bootstrap 0%", "bootstrap-timeout");
        assertTrue(t, t.startsWith("Conectando con Tor"));
        assertTrue(t, t.contains("\nÚltimo fallo: "));
        assertTrue(t, t.endsWith("(bootstrap-timeout)"));
        assertEquals(TunnelStatus.describeCause("verified"), TunnelStatus.describeWithLastFailure(
                TunnelStatus.STATE_READY_TOR, "verified", "bootstrap-timeout"));
        assertEquals("sin repetir la misma causa", TunnelStatus.describeCause("bootstrap-timeout"),
                TunnelStatus.describeWithLastFailure(TunnelStatus.STATE_BLOCKED, "bootstrap-timeout", "bootstrap-timeout"));
        assertEquals("sin red", TunnelStatus.describeWithLastFailure(TunnelStatus.STATE_BLOCKED, "sin red", ""));
    }
}
