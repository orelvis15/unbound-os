package com.neomambi.unbound.ui;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;

import java.io.ByteArrayInputStream;
import java.io.IOException;
import org.junit.Test;

public class DocumentsTest {

    @Test
    public void openArgumentsAreVersionAndLimit() {
        assertEquals(65536, Documents.decodeOpen(new byte[] {1, 0, 0, 1, 0}));
        assertEquals(0, Documents.decodeOpen(new byte[] {1, 0, 0, 0, 0}));
        assertEquals(-1, Documents.decodeOpen(new byte[] {2, 0, 0, 1, 0}));
        assertEquals(-1, Documents.decodeOpen(new byte[] {1, 0, 0, 1}));
        assertEquals(-1, Documents.decodeOpen(new byte[] {1, -1, -1, -1, -1}));
    }

    /** Mismos bytes que {@code open_document_of} en rust/ui/core. */
    @Test
    public void openMayNameAMimeType() {
        byte[] args = {1, 0, 0, 0, 2, 'i', 'm', 'a', 'g', 'e', '/', '*'};
        assertEquals(32 << 20, Documents.decodeOpen(args));
        assertEquals("image/*", Documents.decodeType(args));
        assertEquals("*/*", Documents.decodeType(new byte[] {1, 0, 0, 1, 0}));
    }

    @Test
    public void readsUpToTheLimitAndNoMore() throws IOException {
        byte[] data = new byte[20000];
        for (int i = 0; i < data.length; i++) {
            data[i] = (byte) i;
        }
        byte[] got = Documents.readLimited(new ByteArrayInputStream(data), 20000);
        assertEquals(20002, got.length);
        assertEquals(1, got[0]);
        assertEquals(Documents.READ, got[1]);
        assertEquals(data[19999], got[20001]);
        assertArrayEquals(new byte[] {1, Documents.TOO_LARGE},
                Documents.readLimited(new ByteArrayInputStream(data), 19999));
        assertArrayEquals(new byte[] {1, Documents.READ}, Documents.readLimited(new ByteArrayInputStream(new byte[0]), 0));
        assertArrayEquals(new byte[] {1, Documents.TOO_LARGE},
                Documents.readLimited(new ByteArrayInputStream(new byte[1]), 0));
    }

    @Test
    public void statusLayoutMatchesTheRustSide() {
        // rust/ui/core/src/platform.rs, Document::decode.
        assertArrayEquals(new byte[] {1, 1}, Documents.encode(Documents.CANCELLED, null));
        assertArrayEquals(new byte[] {1, 0, 7}, Documents.encode(Documents.READ, new byte[] {7}));
        assertArrayEquals(new byte[] {1, 3}, Documents.encode(Documents.UNREADABLE, new byte[0]));
    }
}
