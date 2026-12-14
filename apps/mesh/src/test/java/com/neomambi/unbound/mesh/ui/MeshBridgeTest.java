// SPDX-License-Identifier: GPL-3.0-or-later
package com.neomambi.unbound.mesh.ui;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertNull;

import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.charset.StandardCharsets;

import org.junit.Test;

/** Formatos del puente con rust/apps/mesh (los mismos que src/lib.rs y data.rs). */
public class MeshBridgeTest {

    private static byte[] send(String contact, long ttl, String body) {
        byte[] c = contact.getBytes(StandardCharsets.UTF_8);
        byte[] b = body.getBytes(StandardCharsets.UTF_8);
        return ByteBuffer.allocate(2 + c.length + 8 + b.length).order(ByteOrder.LITTLE_ENDIAN)
                .putShort((short) c.length).put(c).putLong(ttl).put(b).array();
    }

    @Test
    public void sendArgumentsAreDecoded() {
        MeshBridge.Send s = MeshBridge.Send.decode(send("aa01", 3_600_000L, "hola ñ"));
        assertEquals("aa01", s.contact);
        assertEquals(3_600_000L, s.ttl);
        assertArrayEquals("hola ñ".getBytes(StandardCharsets.UTF_8), s.body);
    }

    @Test
    public void malformedSendIsRefused() {
        assertNull(MeshBridge.Send.decode(new byte[0]));
        assertNull(MeshBridge.Send.decode(new byte[] {0, 0}));
        // Sin cuerpo: el servicio exige al menos un byte.
        assertNull(MeshBridge.Send.decode(send("aa01", 1, "")));
        byte[] cut = send("aa01", 1, "x");
        assertNull(MeshBridge.Send.decode(java.util.Arrays.copyOf(cut, 7)));
    }

    @Test
    public void reasonIsTheJavaConstantName() {
        assertEquals("QUEUE_FULL", MeshBridge.reason("QUEUE_FULL: cola llena"));
        assertEquals("STORAGE", MeshBridge.reason("STORAGE: almacén no disponible"));
        assertEquals("UNKNOWN_CONTACT", MeshBridge.reason("UNKNOWN_CONTACT"));
        assertEquals("STORAGE", MeshBridge.reason(null));
        assertEquals("STORAGE", MeshBridge.reason(""));
    }

    @Test
    public void snapshotIsFiveLengthPrefixedStrings() {
        byte[] b = MeshBridge.strings("u", "ñ", null, "", "{}");
        assertArrayEquals(new byte[] {1, 1, 0, 0, 0, 'u', 2, 0, 0, 0, (byte) 0xc3, (byte) 0xb1, 0, 0, 0, 0, 0, 0, 0,
                0, 2, 0, 0, 0, '{', '}'}, b);
    }

    @Test
    public void historyAndRepliesAreFlagged() {
        assertArrayEquals(new byte[] {1, '[', ']'}, MeshBridge.history("[]"));
        assertArrayEquals(new byte[] {1, '[', ']'}, MeshBridge.history(null));
        assertArrayEquals(new byte[] {0, 'i', 'd'}, MeshBridge.flagged(0, "id"));
    }
}
