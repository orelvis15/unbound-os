// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore.neomambi;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;
import static org.junit.Assert.fail;

import com.neomambi.unbound.meshcore.crypto.Crypto;
import com.neomambi.unbound.meshcore.testutil.SeededRandom;
import com.neomambi.unbound.meshcore.util.ByteWriter;
import com.neomambi.unbound.meshcore.util.Hex;
import com.neomambi.unbound.meshcore.util.WireFormatException;
import java.io.ByteArrayOutputStream;
import java.util.Arrays;
import java.util.List;
import java.util.zip.Deflater;
import org.junit.Test;

/** Reglas de cable de Neo Mambí: límites, compresión, ventana temporal, relé, fragmentos, QR. */
public class WireRulesTest {
    private static final long NOW = 1_800_000_000_000L;
    private static final PeerId A = new PeerId(Hex.decode("0102030405060708"));
    private static final PeerId B = new PeerId(Hex.decode("1112131415161718"));

    @Test
    public void v2IsEmittedAndTruncationsAreRejected() {
        byte[] wire = PacketCodec.encode(Packet.directed(MessageType.MESSAGE, A, B, "hola".getBytes(), 7, NOW));
        assertEquals(2, wire[0]);
        for (int n = 0; n < wire.length; n++) {
            assertNull("prefijo de " + n + " bytes aceptado", PacketCodec.tryDecode(Arrays.copyOf(wire, n), false));
        }
        assertNotNull(PacketCodec.tryDecode(wire, false));
    }

    @Test
    public void ttlAbove15AndUnknownTypesAreRejected() {
        byte[] wire = PacketCodec.encode(Packet.broadcast(MessageType.MESSAGE, A, "x".getBytes(), 15, NOW));
        assertNotNull(PacketCodec.tryDecode(wire, false));
        wire[2] = 16;
        assertNull(PacketCodec.tryDecode(wire, false));
        wire[2] = 7;
        wire[1] = 0x30;
        assertNull("0x30 no existe para un nodo Neo Mambí", PacketCodec.tryDecode(wire, false));
        assertNotNull(PacketCodec.tryDecode(wire, true));
        wire[1] = 0x31;
        assertNull(PacketCodec.tryDecode(wire, true));
    }

    @Test
    public void oversizedPayloadIsRejectedBeforeReading() {
        // Cabecera v2 con longitud declarada de 4 GiB−1 y sin datos: no debe reservar memoria.
        byte[] wire = new ByteWriter().u8(2).u8(MessageType.MESSAGE).u8(7).u64(NOW).u8(0).u32(0xFFFFFFFFL)
                .bytes(A.bytes()).toByteArray();
        assertNull(PacketCodec.tryDecode(wire, false));
        byte[] big = new byte[MessageType.maxPayload(MessageType.LEAVE) + 1];
        try {
            PacketCodec.encode(Packet.broadcast(MessageType.LEAVE, A, big, 7, NOW), false);
        } catch (IllegalArgumentException ok) {
            return;
        }
        byte[] w = PacketCodec.encode(Packet.broadcast(MessageType.LEAVE, A, big, 7, NOW), false);
        assertNull(PacketCodec.tryDecode(w, false));
    }

    @Test
    public void compressionBombAndLyingSizesAreRejected() {
        byte[] zeros = new byte[60_000];
        byte[] deflated = rawDeflate(zeros);
        assertTrue(deflated.length * 1032L < 1_000_000);
        // Tamaño declarado mayor que lo permitido por la razón 1032:1.
        byte[] lie = new ByteWriter().u16(0xFFFF).bytes(Arrays.copyOf(deflated, 8)).toByteArray();
        expectWireError(() -> PayloadCompression.decompress(lie, 1 << 20));
        // Tamaño declarado distinto del real.
        byte[] small = rawDeflate(new byte[1000]);
        byte[] wrong = new ByteWriter().u16(999).bytes(small).toByteArray();
        expectWireError(() -> PayloadCompression.decompress(wrong, 1 << 20));
        byte[] ok = new ByteWriter().u16(1000).bytes(small).toByteArray();
        assertArrayEquals(new byte[1000], PayloadCompression.decompress(ok, 1 << 20));
        expectWireError(() -> PayloadCompression.decompress(ok, 999));
        // Datos que no compensan comprimir.
        assertNull(PayloadCompression.maybeCompress(new SeededRandom(1).bytes(400)));
        assertNull(PayloadCompression.maybeCompress(new byte[100]));
    }

    @Test
    public void timestampWindowIsMinus120PlusThirtySeconds() {
        assertTrue(ProtocolConstants.timestampAcceptable(NOW - 120_000, NOW));
        assertFalse(ProtocolConstants.timestampAcceptable(NOW - 120_001, NOW));
        assertTrue(ProtocolConstants.timestampAcceptable(NOW + 30_000, NOW));
        assertFalse(ProtocolConstants.timestampAcceptable(NOW + 30_001, NOW));
    }

    @Test
    public void deduplicatorIsBoundedLru() {
        PacketDeduplicator d = new PacketDeduplicator();
        for (int i = 0; i < 3000; i++) assertFalse(d.shouldDrop(id(i)));
        assertEquals(ProtocolConstants.DEDUP_CAPACITY, d.size());
        assertTrue(d.shouldDrop(id(2999)));
        assertFalse("el más antiguo ya se olvidó", d.shouldDrop(id(0)));
    }

    @Test
    public void relayRule() {
        Packet b7 = Packet.broadcast(MessageType.MESSAGE, A, "x".getBytes(), 7, NOW);
        assertTrue(RelayRule.shouldRelay(b7, B));
        assertEquals(6, RelayRule.decrement(b7).ttl);
        assertFalse(RelayRule.shouldRelay(b7.withTtl(1), B));
        assertTrue(RelayRule.shouldRelay(b7.withTtl(2), B));
        assertFalse("lo propio no se reenvía", RelayRule.shouldRelay(b7, A));
        Packet toMe = Packet.directed(MessageType.NOISE_ENCRYPTED, A, B, new byte[20], 7, NOW);
        assertFalse(RelayRule.shouldRelay(toMe, B));
        assertTrue(RelayRule.shouldRelay(toMe, new PeerId(new byte[8])));
    }

    @Test
    public void reassemblyLimits() {
        Packet big = Packet.broadcast(MessageType.MESSAGE, A, new SeededRandom(2).bytes(2000), 7, NOW);
        List<byte[]> frames = Fragmenter.wireFrames(big, 512, new SeededRandom(3));
        assertTrue(frames.size() > 10);
        FragmentReassembler r = new FragmentReassembler(4, 1 << 20);
        FragmentPayload first = FragmentPayload.decode(PacketCodec.decode(frames.get(0), false).payload(), false);
        assertNull(r.accept(A, first, NOW));
        // Mismo índice con datos distintos: descartado.
        byte[] other = first.data();
        other[0] ^= 1;
        assertNull(r.accept(A, new FragmentPayload(first.fragmentId(), first.index, first.total, first.originalType, other), NOW));
        // Total absurdo para el tipo: descartado sin reservar.
        assertNull(r.accept(A, new FragmentPayload(new byte[8], 0, 0xFFFF, MessageType.LEAVE, new byte[10]), NOW));
        // Tope de ensamblados simultáneos.
        for (int i = 0; i < 10; i++) {
            byte[] fid = new byte[8];
            fid[0] = (byte) (i + 1);
            r.accept(A, new FragmentPayload(fid, 0, 3, MessageType.MESSAGE, new byte[10]), NOW);
        }
        assertTrue(r.pendingCount() <= 4);
        r.cleanup(NOW + ProtocolConstants.FRAGMENT_TIMEOUT_MS + 1);
        assertEquals(0, r.pendingCount());
        // Tipo original desconocido (0x30 sin extensiones): inválido.
        byte[] p30 = new FragmentPayload(new byte[8], 0, 1, MessageType.UNBOUND_ENVELOPE, new byte[1]).encode();
        expectWireError(() -> FragmentPayload.decode(p30, false));
        assertNotNull(FragmentPayload.decode(p30, true));
    }

    @Test
    public void contactUrlCrossChecks() {
        byte[] np = Crypto.sha256("np".getBytes());
        byte[] sp = Crypto.ed25519PublicKey(Crypto.sha256("sp".getBytes()));
        ContactUrl good = ContactUrl.of(np, sp, "Ana");
        String url = good.encode();
        assertNotNull(ContactUrl.parseVerified(url));
        String wrongP = url.replace("p=" + good.peerIdHex, "p=" + "00".repeat(8));
        assertNull("p no coincide con SHA-256(np)", ContactUrl.parseVerified(wrongP));
        String wrongF = url.replace("f=" + good.fingerprintHex, "f=" + "00".repeat(32));
        assertNull("f no coincide con SHA-256(np)", ContactUrl.parseVerified(wrongF));
        String noNp = url.replaceAll("&np=[0-9a-f]+", "");
        assertNull("sin clave Noise no se puede verificar", ContactUrl.parseVerified(noNp));
        assertNull(ContactUrl.parseVerified(url.replace("neomambi://contact", "https://contact")));
        assertNull(ContactUrl.parseVerified("neomambi://contact"));
        assertNull(ContactUrl.parseVerified(url.replace("np=", "np=zz")));
    }

    private static byte[] id(int i) {
        return Arrays.copyOf(Crypto.sha256(new byte[] {(byte) i, (byte) (i >> 8)}), 16);
    }

    private static byte[] rawDeflate(byte[] in) {
        Deflater d = new Deflater(Deflater.DEFAULT_COMPRESSION, true);
        d.setInput(in);
        d.finish();
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        byte[] buf = new byte[4096];
        while (!d.finished()) out.write(buf, 0, d.deflate(buf));
        d.end();
        return out.toByteArray();
    }

    private static void expectWireError(Runnable r) {
        try {
            r.run();
            fail("se esperaba WireFormatException");
        } catch (WireFormatException expected) {
            // correcto
        }
    }
}
