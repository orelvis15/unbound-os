package com.neomambi.unbound.tunnel.core;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertTrue;

import java.util.List;

import org.junit.Test;
import org.junit.runner.RunWith;
import org.junit.runners.Parameterized;

/** Casos de la espera exponencial, contra Java y contra Rust. */
@RunWith(Parameterized.class)
public class BackoffTest {

    @Parameterized.Parameters(name = "{0}")
    public static List<Object[]> impls() {
        return Impl.both();
    }

    private final Impl impl;

    public BackoffTest(Impl impl) {
        this.impl = impl;
        impl.check();
    }

    @Test
    public void exponentialWithinBounds() {
        RetryDelay b = impl.backoff(() -> 0.5);
        long[] expected = {1000, 2000, 4000, 8000, 16000, 32000, 60000, 60000};
        for (long e : expected) {
            assertEquals(e, b.nextDelayMillis());
        }
    }

    @Test
    public void jitterNeverLeavesRange() {
        for (double r : new double[] {0.0, 0.999999}) {
            RetryDelay b = impl.backoff(() -> r);
            for (int i = 0; i < 20; i++) {
                long d = b.nextDelayMillis();
                assertTrue(d >= Backoff.MIN_MILLIS && d <= Backoff.MAX_MILLIS);
            }
        }
    }

    @Test
    public void resetRestartsAtOneSecond() {
        RetryDelay b = impl.backoff(() -> 0.5);
        b.nextDelayMillis();
        b.nextDelayMillis();
        b.reset();
        assertEquals(1000, b.nextDelayMillis());
    }
}
