// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore.envelope;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;
import static org.junit.Assert.fail;

import com.neomambi.unbound.meshcore.crypto.CryptoException;
import com.neomambi.unbound.meshcore.crypto.X25519KeyPair;
import com.neomambi.unbound.meshcore.testutil.SeededRandom;
import com.neomambi.unbound.meshcore.util.ByteWriter;
import com.neomambi.unbound.meshcore.util.WireFormatException;
import java.util.Arrays;
import java.util.List;
import org.junit.Test;

/** Sobre 0x30: Noise_X con cabecera inmutable como AD, hops_left mutable, límites. */
public class EnvelopeTest {
    private static final long NOW = 1_800_000_000_000L;
    private final SeededRandom rnd = new SeededRandom(7);
    private final X25519KeyPair alice = X25519KeyPair.generate(rnd);
    private final X25519KeyPair carol = X25519KeyPair.generate(rnd);
    private final X25519KeyPair mallory = X25519KeyPair.generate(rnd);

    private Envelope seal(byte[] body, int maxHops) throws Exception {
        byte[] k = DestinationTokens.pairKey(alice.privateKey(), alice.publicKey(), carol.publicKey());
        byte[] id = rnd.bytes(Envelope.ID_SIZE);
        byte[] token = DestinationTokens.token(k, carol.publicKey(), DestinationTokens.epochHour(NOW));
        byte[] header = Envelope.header(id, token, NOW + 3_600_000, maxHops);
        byte[] ct = EnvelopeCrypto.seal(alice, carol.publicKey(), header, EnvelopeCrypto.messagePayload(NOW, body), rnd);
        return new Envelope(id, token, NOW + 3_600_000, maxHops, maxHops, ct);
    }

    @Test
    public void roundTripAuthenticatesSender() throws Exception {
        Envelope e = Envelope.decode(seal("hola C".getBytes(), 4).encode());
        EnvelopeCrypto.Opened o = EnvelopeCrypto.open(carol, e);
        assertArrayEquals(alice.publicKey(), o.senderStatic);
        assertEquals(EnvelopeCrypto.KIND_MESSAGE, o.kind);
        assertEquals(NOW, o.time);
        assertArrayEquals("hola C".getBytes(), o.body);
    }

    @Test
    public void everyByteFlipInHeaderOrCiphertextIsDetected() throws Exception {
        byte[] wire = seal("integridad".getBytes(), 4).encode();
        int hopsLeftOffset = Envelope.HEADER_SIZE;
        int detected = 0;
        for (int i = 0; i < wire.length; i++) {
            if (i == hopsLeftOffset) continue;
            byte[] t = wire.clone();
            t[i] ^= 0x01;
            Envelope e;
            try {
                e = Envelope.decode(t);
            } catch (WireFormatException structural) {
                detected++;
                continue;
            }
            try {
                EnvelopeCrypto.open(carol, e);
                fail("byte " + i + " alterado y aceptado");
            } catch (CryptoException expected) {
                detected++;
            }
        }
        assertEquals(wire.length - 1, detected);
    }

    @Test
    public void hopsLeftIsMutableOutsideTheAd() throws Exception {
        Envelope e = seal("saltos".getBytes(), 4);
        EnvelopeCrypto.Opened o = EnvelopeCrypto.open(carol, e.withHopsLeft(1));
        assertArrayEquals("saltos".getBytes(), o.body);
    }

    @Test
    public void otherRecipientCannotOpen() throws Exception {
        try {
            EnvelopeCrypto.open(mallory, seal("secreto".getBytes(), 4));
            fail("otra identidad abrió el sobre");
        } catch (CryptoException expected) {
            // correcto: MESH-05, sin revelar contenido a otra identidad
        }
    }

    @Test
    public void lengthIsValidatedBeforeAllocating() {
        byte[] header = Envelope.header(new byte[16], new byte[16], NOW, 4);
        byte[] huge = new ByteWriter().bytes(header).u8(4).u16(0xFFFF).toByteArray();
        expectWire(() -> Envelope.decode(huge));
        byte[] lying = new ByteWriter().bytes(header).u8(4).u16(100).bytes(new byte[10]).toByteArray();
        expectWire(() -> Envelope.decode(lying));
        byte[] hops5 = Envelope.header(new byte[16], new byte[16], NOW, 4);
        hops5[hops5.length - 1] = 5;
        byte[] bad = new ByteWriter().bytes(hops5).u8(4).u16(1).bytes(new byte[1]).toByteArray();
        expectWire(() -> Envelope.decode(bad));
        expectWire(() -> Envelope.decode(new byte[Envelope.MAX_ENCODED + 1]));
    }

    @Test
    public void bodyLimitAndPaddingBuckets() throws Exception {
        assertEquals(seal(new byte[1], 4).ciphertextLength(), seal(new byte[100], 4).ciphertextLength());
        assertTrue(seal(new byte[EnvelopeCrypto.MAX_BODY], 4).ciphertextLength() <= Envelope.MAX_CIPHERTEXT);
        // El recibo ocupa lo mismo que un mensaje corto: un relé no los distingue por tamaño.
        byte[] header = Envelope.header(new byte[16], new byte[16], NOW, 4);
        byte[] receipt = EnvelopeCrypto.seal(alice, carol.publicKey(), header,
                EnvelopeCrypto.receiptPayload(new byte[16], NOW), rnd);
        assertEquals(seal(new byte[10], 4).ciphertextLength(), receipt.length);
        try {
            EnvelopeCrypto.messagePayload(NOW, new byte[EnvelopeCrypto.MAX_BODY + 1]);
            fail("cuerpo demasiado grande aceptado");
        } catch (IllegalArgumentException expected) {
            // correcto
        }
    }

    @Test
    public void destinationTokensRotateAndMatchOnBothSides() throws Exception {
        byte[] ka = DestinationTokens.pairKey(alice.privateKey(), alice.publicKey(), carol.publicKey());
        byte[] kc = DestinationTokens.pairKey(carol.privateKey(), carol.publicKey(), alice.publicKey());
        assertArrayEquals(ka, kc);
        long h = DestinationTokens.epochHour(NOW);
        byte[] toCarol = DestinationTokens.token(ka, carol.publicKey(), h);
        assertArrayEquals(toCarol, DestinationTokens.token(kc, carol.publicKey(), h));
        assertFalse("cambia cada hora", Arrays.equals(toCarol, DestinationTokens.token(ka, carol.publicKey(), h + 1)));
        assertFalse("distinto por sentido", Arrays.equals(toCarol, DestinationTokens.token(ka, alice.publicKey(), h)));
        byte[] km = DestinationTokens.pairKey(mallory.privateKey(), mallory.publicKey(), carol.publicKey());
        assertFalse("distinto por pareja", Arrays.equals(toCarol, DestinationTokens.token(km, carol.publicKey(), h)));
        assertEquals(Envelope.TOKEN_SIZE, toCarol.length);
    }

    @Test
    public void linkFramesRoundTripAndAreBounded() {
        Envelope e = new Envelope(new byte[16], new byte[16], NOW, 4, 3, new byte[40]);
        LinkFrame f = LinkFrame.decode(LinkFrame.envelope(e));
        assertEquals(LinkFrame.ENVELOPE, f.subtype);
        assertArrayEquals(e.encode(), f.envelope.encode());
        LinkFrame.OfferEntry oe = new LinkFrame.OfferEntry(new byte[16], new byte[16], 40, NOW, 3);
        LinkFrame of = LinkFrame.decode(LinkFrame.offer(List.of(oe, oe)));
        assertEquals(2, of.offers.size());
        assertEquals(40, of.offers.get(0).ciphertextLength);
        LinkFrame ack = LinkFrame.decode(LinkFrame.hopAck(List.of(new byte[16]), List.of(LinkFrame.ACK_DUPLICATE)));
        assertEquals(LinkFrame.ACK_DUPLICATE, ack.ackCodes.get(0)[0]);
        byte[] nine = new ByteWriter().u8(LinkFrame.EXT_VERSION).u8(LinkFrame.REQUEST).u8(9).bytes(new byte[9 * 16])
                .toByteArray();
        expectAnyFailure(() -> LinkFrame.decode(nine));
        expectAnyFailure(() -> LinkFrame.decode(new byte[] {2, 1, 0}));
    }

    private static void expectWire(Runnable r) {
        try {
            r.run();
            fail("se esperaba WireFormatException");
        } catch (WireFormatException expected) {
            // correcto
        }
    }

    private static void expectAnyFailure(Runnable r) {
        try {
            r.run();
            fail("se esperaba un rechazo");
        } catch (WireFormatException | IllegalArgumentException expected) {
            // correcto
        }
    }
}
