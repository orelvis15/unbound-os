package com.neomambi.unbound.tunnel.core;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertTrue;

import org.junit.Test;

public class BackoffTest {

    @Test
    public void exponentialWithinBounds() {
        Backoff b = new Backoff(() -> 0.5);
        long[] expected = {1000, 2000, 4000, 8000, 16000, 32000, 60000, 60000};
        for (long e : expected) {
            assertEquals(e, b.nextDelayMillis());
        }
    }

    @Test
    public void jitterNeverLeavesRange() {
        for (double r : new double[] {0.0, 0.999999}) {
            Backoff b = new Backoff(() -> r);
            for (int i = 0; i < 20; i++) {
                long d = b.nextDelayMillis();
                assertTrue(d >= Backoff.MIN_MILLIS && d <= Backoff.MAX_MILLIS);
            }
        }
    }

    @Test
    public void resetRestartsAtOneSecond() {
        Backoff b = new Backoff(() -> 0.5);
        b.nextDelayMillis();
        b.nextDelayMillis();
        b.reset();
        assertEquals(1000, b.nextDelayMillis());
    }
}
