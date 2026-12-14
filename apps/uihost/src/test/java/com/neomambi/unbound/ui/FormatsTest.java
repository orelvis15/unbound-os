package com.neomambi.unbound.ui;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertNull;

import org.junit.Test;

public class FormatsTest {

    /** Mismos bytes que {@code formats} en rust/ui/core. */
    @Test
    public void requestsAreKindAndLittleEndianValue() {
        byte[] args = new byte[3 + 18];
        args[0] = 1;
        args[1] = 2;
        args[3] = Formats.TIME;
        args[4] = 1;
        args[12] = Formats.SHORT_FILE_SIZE;
        for (int i = 13; i < 21; i++) {
            args[i] = (byte) 0xff;
        }
        args[13] = (byte) 0xfe;
        long[][] r = Formats.decode(args);
        assertEquals(2, r.length);
        assertEquals(Formats.TIME, r[0][0]);
        assertEquals(1L, r[0][1]);
        assertEquals(Formats.SHORT_FILE_SIZE, r[1][0]);
        assertEquals(-2L, r[1][1]);
        assertEquals(0, Formats.decode(new byte[] {1, 0, 0}).length);
        assertNull("largo", Formats.decode(new byte[] {1, 1, 0, 1}));
        assertNull("tipo", Formats.decode(new byte[] {1, 1, 0, 9, 0, 0, 0, 0, 0, 0, 0, 0}));
        assertNull("versión", Formats.decode(new byte[] {0, 0, 0}));
    }
}
