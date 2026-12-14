package com.neomambi.unbound.ui;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

import java.util.ArrayList;
import java.util.List;
import org.junit.Test;

public class ActivityResultsTest {

    /** Mismos bytes que {@code platform::launch("consent")} en rust/ui/core. */
    @Test
    public void launchArgumentsAreVersionAndName() {
        assertEquals("consent", ActivityResults.decodeLaunch(new byte[] {1, 'c', 'o', 'n', 's', 'e', 'n', 't'}));
        assertEquals("ñ", ActivityResults.decodeLaunch(new byte[] {1, (byte) 0xc3, (byte) 0xb1}));
        assertNull(ActivityResults.decodeLaunch(new byte[] {1}));
        assertNull(ActivityResults.decodeLaunch(new byte[] {2, 'a'}));
        assertNull(ActivityResults.decodeLaunch(new byte[0]));
    }

    /** Mismos bytes que decodifica {@code platform::ActivityResult::decode}. */
    @Test
    public void resultIsCodeThenName() {
        assertArrayEquals(new byte[] {1, -1, -1, -1, -1, 'v', 'p', 'n'}, ActivityResults.encode("vpn", -1));
        assertArrayEquals(new byte[] {1, 0, 0, 0, 0, 'v'}, ActivityResults.encode("v", 0));
    }

    @Test
    public void otherRequestCodesAreNotOurs() {
        assertFalse(ActivityResults.onActivityResult(ActivityResults.REQUEST + 1, -1));
        assertTrue(ActivityResults.onActivityResult(ActivityResults.REQUEST, -1));
    }

    /** Sin petición pendiente el resultado se descarta; con ella, espera en el buzón. */
    @Test
    public void resultWaitsForTheFirstSubscriber() throws Exception {
        List<byte[]> got = new ArrayList<>();
        PlatformSource.Emitter e = new PlatformSource.Emitter() {
            @Override
            public void data(byte[] payload) {
                got.add(payload);
            }

            @Override
            public void lost() {}
        };
        ActivityResults.onActivityResult(ActivityResults.REQUEST, -1);
        AutoCloseable sub = ActivityResults.INSTANCE.start(null, new byte[0], e);
        assertTrue(got.isEmpty());
        sub.close();

        android.os.Bundle none = null;
        ActivityResults.restore(none);
        synchronized (ActivityResults.INSTANCE) {
            java.lang.reflect.Field f = ActivityResults.class.getDeclaredField("pending");
            f.setAccessible(true);
            f.set(ActivityResults.INSTANCE, "consent");
        }
        ActivityResults.onActivityResult(ActivityResults.REQUEST, 0);
        sub = ActivityResults.INSTANCE.start(null, new byte[0], e);
        assertEquals(1, got.size());
        assertArrayEquals(ActivityResults.encode("consent", 0), got.get(0));
        // Una sola entrega.
        sub.close();
        ActivityResults.INSTANCE.start(null, new byte[0], e).close();
        assertEquals(1, got.size());
    }
}
