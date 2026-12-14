package com.neomambi.unbound.ui;

import static org.junit.Assert.assertArrayEquals;

import org.junit.Test;

/** Señales de {@code onNewIntent} como las calcula {@code Launcher.onNewIntent}. */
public class NewIntentsTest {

    private static final int BROUGHT_TO_FRONT = 0x00400000;

    @Test
    public void homeWhileOnTopIsAlreadyOnHome() {
        assertArrayEquals(new byte[] {1, 7}, NewIntents.encode(true, 0, "android.intent.action.MAIN", true));
    }

    @Test
    public void broughtToFrontOrWithoutFocusIsNot() {
        assertArrayEquals(new byte[] {1, 6},
                NewIntents.encode(true, BROUGHT_TO_FRONT, "android.intent.action.MAIN", true));
        assertArrayEquals(new byte[] {1, 6}, NewIntents.encode(false, 0, "android.intent.action.MAIN", true));
    }

    @Test
    public void otherIntentsCarryOnlyFocus() {
        assertArrayEquals(new byte[] {1, 1}, NewIntents.encode(true, 0, "android.intent.action.VIEW", false));
        assertArrayEquals(new byte[] {1, 0}, NewIntents.encode(false, 0, null, false));
    }
}
