// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore.noise;

import static com.neomambi.unbound.meshcore.testutil.V.hex;
import static com.neomambi.unbound.meshcore.testutil.V.list;
import static com.neomambi.unbound.meshcore.testutil.V.map;
import static com.neomambi.unbound.meshcore.testutil.V.str;
import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertTrue;
import static org.junit.Assert.fail;

import com.neomambi.unbound.meshcore.crypto.CryptoException;
import com.neomambi.unbound.meshcore.crypto.RandomSource;
import com.neomambi.unbound.meshcore.crypto.X25519KeyPair;
import com.neomambi.unbound.meshcore.testutil.MiniJson;
import com.neomambi.unbound.meshcore.testutil.SeededRandom;
import java.util.List;
import java.util.Map;
import org.junit.Test;

/**
 * Vectores oficiales de Noise (cacophony y snow) para los dos patrones usados:
 * Noise_XX_25519_ChaChaPoly_SHA256 (compatibilidad Neo Mambí) y
 * Noise_X_25519_ChaChaPoly_SHA256 (sobres diferidos). Efímeras fijas.
 */
public class NoiseVectorsTest {
    private static final RandomSource NO_RNG = SeededRandom.none();

    @Test
    public void cacophonyVectors() throws Exception {
        assertEquals(2, runFile("/noise/cacophony-subset.json"));
    }

    @Test
    public void snowVectors() throws Exception {
        assertEquals(2, runFile("/noise/snow-subset.json"));
    }

    @Test
    public void tamperedHandshakeMessageIsRejected() throws Exception {
        Map<String, Object> v = vector("/noise/cacophony-subset.json", HandshakePattern.XX);
        HandshakeState init = initiator(HandshakePattern.XX, v);
        HandshakeState resp = responder(HandshakePattern.XX, v);
        resp.readMessage(init.writeMessage(new byte[0]));
        byte[] m2 = resp.writeMessage(new byte[0]);
        m2[40] ^= 1; // dentro de la estática cifrada
        try {
            init.readMessage(m2);
            fail("mensaje 2 manipulado aceptado");
        } catch (CryptoException expected) {
            // correcto
        }
    }

    @Test
    public void nonceFormatIsFourZeroBytesThenLittleEndianCounter() {
        assertArrayEquals(new byte[] {0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0}, CipherState.formatNonce(1));
        assertArrayEquals(new byte[] {0, 0, 0, 0, 0x08, 0x07, 0x06, 0x05, 0x04, 0x03, 0x02, 0x01},
                CipherState.formatNonce(0x0102030405060708L));
    }

    private static Map<String, Object> vector(String file, HandshakePattern p) {
        for (Object o : list(MiniJson.resource(file), "vectors")) {
            if (p.protocolName().equals(str(map(o), "protocol_name"))) return map(o);
        }
        throw new AssertionError("sin vector " + p);
    }

    private static int runFile(String file) throws Exception {
        Map<String, Object> root = MiniJson.resource(file);
        assertNotNull(root.get("source_url"));
        assertNotNull(root.get("license"));
        int n = 0;
        for (Object o : list(root, "vectors")) {
            Map<String, Object> v = map(o);
            String name = str(v, "protocol_name");
            HandshakePattern p = name.equals(HandshakePattern.XX.protocolName()) ? HandshakePattern.XX
                    : name.equals(HandshakePattern.X.protocolName()) ? HandshakePattern.X : null;
            assertNotNull("patrón no soportado " + name, p);
            run(file + " " + name, p, v);
            n++;
        }
        return n;
    }

    private static HandshakeState initiator(HandshakePattern p, Map<String, Object> v) {
        return HandshakeState.initiator(p, hex(v, "init_prologue"), X25519KeyPair.fromPrivate(hex(v, "init_static")),
                hex(v, "init_remote_static"), NO_RNG).withFixedEphemeral(X25519KeyPair.fromPrivate(hex(v, "init_ephemeral")));
    }

    private static HandshakeState responder(HandshakePattern p, Map<String, Object> v) {
        HandshakeState r = HandshakeState.responder(p, hex(v, "resp_prologue"),
                X25519KeyPair.fromPrivate(hex(v, "resp_static")), NO_RNG);
        byte[] re = hex(v, "resp_ephemeral");
        return re == null ? r : r.withFixedEphemeral(X25519KeyPair.fromPrivate(re));
    }

    private static void run(String label, HandshakePattern p, Map<String, Object> v) throws Exception {
        HandshakeState init = initiator(p, v);
        HandshakeState resp = responder(p, v);
        List<Object> msgs = list(v, "messages");
        assertTrue(label + ": faltan mensajes de transporte", msgs.size() > p.messageCount());
        HandshakeState.TransportPair it = null;
        HandshakeState.TransportPair rt = null;
        for (int i = 0; i < msgs.size(); i++) {
            Map<String, Object> m = map(msgs.get(i));
            byte[] payload = hex(m, "payload");
            byte[] expected = hex(m, "ciphertext");
            boolean fromInitiator = p.isOneWay() || i % 2 == 0;
            String at = label + " mensaje " + i;
            if (i < p.messageCount()) {
                HandshakeState w = fromInitiator ? init : resp;
                HandshakeState r = fromInitiator ? resp : init;
                assertTrue(at, w.isMyTurn());
                byte[] out = w.writeMessage(payload);
                assertArrayEquals(at, expected, out);
                assertArrayEquals(at, payload, r.readMessage(out));
                if (i == p.messageCount() - 1) {
                    assertTrue(init.isFinished());
                    assertTrue(resp.isFinished());
                    assertArrayEquals(init.handshakeHash(), resp.handshakeHash());
                    byte[] hh = hex(v, "handshake_hash");
                    if (hh != null) assertArrayEquals(at + " hash", hh, init.handshakeHash());
                    assertArrayEquals(X25519KeyPair.fromPrivate(hex(v, "init_static")).publicKey(), resp.remoteStatic());
                    it = init.transport();
                    rt = resp.transport();
                } else {
                    assertFalse(init.isFinished());
                }
            } else {
                CipherState send = fromInitiator ? it.send : rt.send;
                CipherState recv = fromInitiator ? rt.receive : it.receive;
                byte[] out = send.encryptWithAd(new byte[0], payload);
                assertArrayEquals(at, expected, out);
                assertArrayEquals(at, payload, recv.decryptWithAd(new byte[0], out));
            }
        }
    }
}
