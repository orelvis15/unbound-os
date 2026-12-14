package com.neomambi.unbound.ui;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertNull;

import org.junit.Test;

/** Formato de los argumentos de las órdenes genéricas (platform.rs). */
public class BuiltinActionsTest {

    @Test
    public void clipboardArgumentsAreTwoLengthPrefixedStrings() {
        // clipboard_copy("wg", "ñ") en rust/ui/core/src/platform.rs.
        byte[] b = {2, 0, 0, 0, 'w', 'g', 2, 0, 0, 0, (byte) 0xc3, (byte) 0xb1};
        assertArrayEquals(new String[] {"wg", "ñ"}, BuiltinActions.strings(b, 2));
    }

    @Test
    public void truncatedPaddedOrHugeArgumentsAreRejected() {
        assertNull(BuiltinActions.strings(new byte[] {2, 0, 0, 0, 'w'}, 2));
        assertNull(BuiltinActions.strings(new byte[] {0, 0, 0, 0, 0, 0, 0, 0, 9}, 2));
        assertNull(BuiltinActions.strings(new byte[] {(byte) 0xff, (byte) 0xff, (byte) 0xff, (byte) 0xff}, 1));
        assertNull(BuiltinActions.strings(new byte[] {0, 0, 0}, 1));
    }

    /** Mismos bytes que {@code clipboard_text} en rust/ui/core. */
    @Test
    public void clipboardTextIsFlaggedUtf8() {
        org.junit.Assert.assertArrayEquals(new byte[] {1, (byte) 0xc3, (byte) 0xb1}, BuiltinActions.clipboardText("ñ"));
        org.junit.Assert.assertArrayEquals(new byte[] {1}, BuiltinActions.clipboardText(""));
        org.junit.Assert.assertArrayEquals(new byte[] {0}, BuiltinActions.clipboardText(null));
    }
}
