package com.neomambi.unbound.tunnel.core;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertTrue;

import com.neomambi.unbound.common.TunnelStatus;
import java.util.List;

import org.junit.Test;
import org.junit.runner.RunWith;
import org.junit.runners.Parameterized;

/** Texto de las causas (TunnelStatus), contra Java y contra Rust. */
@RunWith(Parameterized.class)
public class CauseTextTest {

    @Parameterized.Parameters(name = "{0}")
    public static List<Object[]> impls() {
        return Impl.both();
    }

    private final Impl impl;

    public CauseTextTest(Impl impl) {
        this.impl = impl;
        impl.check();
    }

    @Test
    public void engineCodesAreExplainedAndKeptForSupport() {
        String t = impl.describeCause("bootstrap-timeout");
        assertTrue(t, t.contains("puentes"));
        assertTrue(t, t.endsWith("(bootstrap-timeout)"));
        assertTrue(impl.describeCause("pt-unsupported").contains("obfs4"));
        for (String c : new String[] {"bridges-locked", "bridges-expired", "bridges-lost"}) {
            assertTrue(c, impl.describeCause(c).contains("puentes"));
            assertTrue(c, impl.describeCause(c).endsWith("(" + c + ")"));
        }
        assertTrue(impl.describeCause("invalid-config:tor.bridges").endsWith("(invalid-config:tor.bridges)"));
        assertTrue(impl.describeCause("bootstrap 40%").startsWith("Conectando con Tor"));
    }

    @Test
    public void serviceTextAndUnknownCodesPassThrough() {
        assertEquals("sin red", impl.describeCause("sin red"));
        assertEquals("cambio de modo", impl.describeCause("cambio de modo"));
        assertEquals("algo-nuevo", impl.describeCause("algo-nuevo"));
        assertEquals("", impl.describeCause(null));
        assertEquals("", impl.describeCause(""));
    }
    @Test
    public void lastFailureIsShownOnlyWhileNotConnected() {
        String t = impl.describeWithLastFailure(
                TunnelStatus.STATE_CONNECTING, "bootstrap 0%", "bootstrap-timeout");
        assertTrue(t, t.startsWith("Conectando con Tor"));
        assertTrue(t, t.contains("\nÚltimo fallo: "));
        assertTrue(t, t.endsWith("(bootstrap-timeout)"));
        assertEquals(impl.describeCause("verified"), impl.describeWithLastFailure(
                TunnelStatus.STATE_READY_TOR, "verified", "bootstrap-timeout"));
        assertEquals("sin repetir la misma causa", impl.describeCause("bootstrap-timeout"),
                impl.describeWithLastFailure(TunnelStatus.STATE_BLOCKED, "bootstrap-timeout", "bootstrap-timeout"));
        assertEquals("sin red", impl.describeWithLastFailure(TunnelStatus.STATE_BLOCKED, "sin red", ""));
    }
}
