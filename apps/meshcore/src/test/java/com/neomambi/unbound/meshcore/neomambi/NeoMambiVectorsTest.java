// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore.neomambi;

import static com.neomambi.unbound.meshcore.testutil.V.bool;
import static com.neomambi.unbound.meshcore.testutil.V.hex;
import static com.neomambi.unbound.meshcore.testutil.V.list;
import static com.neomambi.unbound.meshcore.testutil.V.map;
import static com.neomambi.unbound.meshcore.testutil.V.num;
import static com.neomambi.unbound.meshcore.testutil.V.obj;
import static com.neomambi.unbound.meshcore.testutil.V.str;
import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

import com.neomambi.unbound.meshcore.crypto.Crypto;
import com.neomambi.unbound.meshcore.crypto.RandomSource;
import com.neomambi.unbound.meshcore.crypto.X25519KeyPair;
import com.neomambi.unbound.meshcore.noise.HandshakePattern;
import com.neomambi.unbound.meshcore.noise.HandshakeState;
import com.neomambi.unbound.meshcore.testutil.MiniJson;
import com.neomambi.unbound.meshcore.testutil.SeededRandom;
import com.neomambi.unbound.meshcore.util.Bytes;
import com.neomambi.unbound.meshcore.util.Hex;
import java.util.ArrayList;
import java.util.Collections;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import org.junit.BeforeClass;
import org.junit.Test;

/**
 * Vectores dorados emitidos por la implementación de referencia en Kotlin
 * (freedom-mesh 0.1.0, ver VECTORS.md). Cada caso decodifica, verifica y vuelve a
 * codificar exactamente los mismos bytes; la sesión Noise se completa con los
 * mensajes que produjo el lado Kotlin.
 */
public class NeoMambiVectorsTest {
    private static final RandomSource NO_RNG = SeededRandom.none();
    private static Map<String, Object> root;
    private static final Map<String, Map<String, Object>> byName = new HashMap<>();
    private static final Map<String, Map<String, Object>> byPeer = new HashMap<>();

    @BeforeClass
    public static void load() {
        root = MiniJson.resource("/vectors/neomambi-v2.json");
        for (Object o : list(root, "identities")) {
            Map<String, Object> id = map(o);
            byName.put(str(id, "name"), id);
            byPeer.put(str(id, "peer_id"), id);
        }
        assertEquals(2, byName.size());
    }

    // ------------------------------------------------------------------ identidades y QR

    @Test
    public void identitiesDeriveLikeKotlin() {
        for (Map<String, Object> id : byName.values()) {
            byte[] noisePub = hex(id, "noise_public");
            assertArrayEquals(noisePub, X25519KeyPair.fromPrivate(hex(id, "noise_private")).publicKey());
            assertArrayEquals(hex(id, "signing_public"), Crypto.ed25519PublicKey(hex(id, "signing_seed")));
            assertEquals(str(id, "peer_id"), PeerId.fromNoiseKey(noisePub).hex());
            assertEquals(str(id, "fingerprint"), Hex.encode(PeerId.fingerprint(noisePub)));
        }
    }

    @Test
    public void contactUrlIsByteIdenticalAndVerifies() {
        for (Map<String, Object> id : byName.values()) {
            String url = ContactUrl.of(hex(id, "noise_public"), hex(id, "signing_public"), str(id, "nickname")).encode();
            assertEquals(str(id, "contact_url"), url);
            ContactUrl parsed = ContactUrl.parseVerified(str(id, "contact_url"));
            assertNotNull(parsed);
            assertEquals(str(id, "peer_id"), parsed.peerIdHex);
            assertEquals(str(id, "fingerprint"), parsed.fingerprintHex);
            assertEquals(str(id, "nickname"), parsed.nickname);
            assertArrayEquals(hex(id, "noise_public"), parsed.noiseKey());
            assertArrayEquals(hex(id, "signing_public"), parsed.signingKey());
        }
    }

    // ------------------------------------------------------------------ paquetes

    @Test
    public void everyPacketDecodesVerifiesAndReencodesIdentically() {
        int signed = 0;
        int compressed = 0;
        int v1 = 0;
        for (Object o : list(root, "packets")) {
            Map<String, Object> pv = map(o);
            Packet p = checkPacket(pv);
            if (p.signature() != null) {
                signed++;
                Map<String, Object> id = byPeer.get(str(pv, "sender"));
                assertArrayEquals(str(pv, "name"), hex(pv, "signing_preimage"), PacketSigning.preimage(p));
                assertEquals(bool(pv, "signature_valid"), PacketSigning.verify(p, hex(id, "signing_public")));
                // Ed25519 es determinista: firmar de nuevo da la misma firma.
                Packet unsigned = p.withSignature(null);
                assertArrayEquals(p.signature(), PacketSigning.sign(unsigned, hex(id, "signing_seed")).signature());
                assertFalse(PacketSigning.verify(p.withTtl(p.ttl), hex(byName.get(
                        str(id, "name").equals("alice") ? "bob" : "alice"), "signing_public")));
            }
            if (bool(pv, "compressed")) compressed++;
            if (p.version == 1) v1++;
            if (p.type == MessageType.ANNOUNCE) {
                Announcement a = Announcement.decode(p.payload());
                assertEquals(p.sender, PeerId.fromNoiseKey(a.noiseKey()));
                assertArrayEquals(p.payload(), a.encode());
            }
        }
        assertTrue(signed >= 6);
        assertEquals(2, compressed);
        assertEquals(2, v1);
    }

    @Test
    public void ttlIsNotCoveredBySignature() {
        Map<String, Object> pv = packet("announce_signed");
        Packet p = PacketCodec.decode(hex(pv, "wire"), false);
        Map<String, Object> id = byPeer.get(str(pv, "sender"));
        assertTrue(PacketSigning.verify(RelayRule.decrement(p), hex(id, "signing_public")));
        byte[] wire = hex(pv, "wire");
        wire[wire.length - 70] ^= 0x01; // un byte del payload firmado
        Packet tampered = PacketCodec.tryDecode(wire, false);
        assertTrue(tampered == null || !PacketSigning.verify(tampered, hex(id, "signing_public")));
    }

    @Test
    public void compressionMatchesKotlin() {
        Map<String, Object> c = obj(root, "compression");
        assertTrue(bool(c, "compressed"));
        byte[] input = hex(c, "input");
        assertArrayEquals(hex(c, "output"), PayloadCompression.maybeCompress(input));
        assertArrayEquals(input, PayloadCompression.decompress(hex(c, "output"), MessageType.maxPayload(MessageType.MESSAGE)));
    }

    @Test
    public void tlvSplitMatchesKotlin() {
        Map<String, Object> t = obj(root, "tlv8_split");
        byte[] value = hex(t, "value");
        int type = (int) num(t, "type");
        List<Tlv.Entry> entries = List.of(new Tlv.Entry(type, value), new Tlv.Entry(2, new byte[0]),
                new Tlv.Entry(3, new byte[] {9}));
        assertArrayEquals(hex(t, "encoded"), Tlv.encode8(entries));
        Map<Integer, byte[]> back = Tlv.decode8(hex(t, "encoded"));
        assertArrayEquals(value, back.get(type));
        assertArrayEquals(new byte[0], back.get(2));
        assertArrayEquals(new byte[] {9}, back.get(3));
    }

    @Test
    public void fragmentationMatchesKotlinAndReassembles() {
        Map<String, Object> f = obj(root, "fragmentation");
        byte[] original = hex(f, "original_wire");
        Packet op = PacketCodec.decode(original, false);
        assertArrayEquals(original, PacketCodec.encode(op));
        List<byte[]> frames = Fragmenter.wireFrames(op, ProtocolConstants.FRAGMENT_THRESHOLD, hex(f, "fragment_id"));
        List<Object> expected = list(f, "fragments");
        assertEquals(expected.size(), frames.size());
        for (int i = 0; i < frames.size(); i++) {
            Map<String, Object> fv = map(expected.get(i));
            assertArrayEquals(str(fv, "name"), hex(fv, "wire"), frames.get(i));
            checkPacket(fv);
        }
        List<Object> shuffled = new ArrayList<>(expected);
        Collections.reverse(shuffled);
        FragmentReassembler r = new FragmentReassembler();
        FragmentReassembler.Reassembled done = null;
        for (Object o : shuffled) {
            Packet fp = PacketCodec.decode(hex(map(o), "wire"), false);
            assertNull(done);
            done = r.accept(fp.sender, FragmentPayload.decode(fp.payload(), false), fp.timestamp);
        }
        assertNotNull(done);
        assertEquals(op.type, done.originalType);
        assertArrayEquals(original, done.encoded);
        FilePacket file = FilePacket.decode(PacketCodec.decode(done.encoded, false).payload());
        assertArrayEquals(op.payload(), file.encode());
    }

    // ------------------------------------------------------------------ Noise XX

    @Test
    public void noiseXxHandshakeAndTransportMatchKotlin() throws Exception {
        Map<String, Object> n = obj(root, "noise_xx");
        assertEquals(HandshakePattern.XX.protocolName(), str(n, "protocol"));
        X25519KeyPair is = X25519KeyPair.fromPrivate(hex(n, "initiator_static"));
        X25519KeyPair ie = X25519KeyPair.fromPrivate(hex(n, "initiator_ephemeral"));
        X25519KeyPair rs = X25519KeyPair.fromPrivate(hex(n, "responder_static"));
        X25519KeyPair re = X25519KeyPair.fromPrivate(hex(n, "responder_ephemeral"));

        // Estado de bajo nivel: hash del handshake (prólogo vacío mezclado).
        HandshakeState hi = HandshakeState.initiator(HandshakePattern.XX, new byte[0], is, null, NO_RNG).withFixedEphemeral(ie);
        HandshakeState hr = HandshakeState.responder(HandshakePattern.XX, new byte[0], rs, NO_RNG).withFixedEphemeral(re);
        hr.readMessage(hi.writeMessage(new byte[0]));
        hi.readMessage(hr.writeMessage(new byte[0]));
        hr.readMessage(hi.writeMessage(new byte[0]));
        assertArrayEquals(hex(n, "handshake_hash"), hi.handshakeHash());

        // Sesión Neo Mambí: tamaños 32/96/64 y mensajes idénticos.
        NoiseSession alice = new NoiseSession(is, NO_RNG).withFixedEphemeral(ie);
        NoiseSession bob = new NoiseSession(rs, NO_RNG).withFixedEphemeral(re);
        byte[] m1 = alice.initiate();
        assertEquals(32, m1.length);
        assertArrayEquals(hex(n, "msg1"), m1);
        NoiseSession.Step s2 = bob.process(m1);
        assertEquals(96, s2.outgoing.length);
        assertArrayEquals(hex(n, "msg2"), s2.outgoing);
        NoiseSession.Step s3 = alice.process(s2.outgoing);
        assertTrue(s3.established);
        assertEquals(64, s3.outgoing.length);
        assertArrayEquals(hex(n, "msg3"), s3.outgoing);
        NoiseSession.Step s4 = bob.process(s3.outgoing);
        assertTrue(s4.established);
        assertNull(s4.outgoing);
        assertArrayEquals(is.publicKey(), bob.remoteStatic());
        assertArrayEquals(rs.publicKey(), alice.remoteStatic());

        int pm = 0;
        for (Object o : list(n, "transport")) {
            Map<String, Object> t = map(o);
            boolean i2r = "i2r".equals(str(t, "dir"));
            byte[] pt = hex(t, "plaintext");
            byte[] ct = (i2r ? alice : bob).encrypt(pt);
            assertArrayEquals(hex(t, "ciphertext"), ct);
            assertArrayEquals(pt, (i2r ? bob : alice).decrypt(ct));
            NoisePayload np = NoisePayload.decode(pt);
            assertArrayEquals(pt, np.encode());
            if (np.type == NoisePayload.PRIVATE_MESSAGE) {
                PrivateMessage m = PrivateMessage.decode(np.body());
                assertArrayEquals(np.body(), m.encode());
                pm++;
            } else if (np.type == NoisePayload.FILE_TRANSFER) {
                assertArrayEquals(np.body(), FilePacket.decode(np.body()).encode());
            }
        }
        assertEquals(2, pm);

        String[] names = {"msg1", "msg2", "msg3"};
        List<Object> hp = list(n, "handshake_packets");
        assertEquals(3, hp.size());
        for (int i = 0; i < 3; i++) {
            Packet p = checkPacket(map(hp.get(i)));
            assertEquals(MessageType.NOISE_HANDSHAKE, p.type);
            assertArrayEquals(hex(n, names[i]), p.payload());
        }
    }

    // ------------------------------------------------------------------ transcripción MeshService

    @Test
    public void meshServiceTranscriptInteroperates() throws Exception {
        Map<String, Object> tr = obj(root, "meshservice_transcript");
        List<Object> frames = list(tr, "frames");
        Map<String, Object> a = byName.get("alice");
        Map<String, Object> b = byName.get("bob");
        PeerId alicePeer = PeerId.fromHex(str(a, "peer_id"));
        PeerId bobPeer = PeerId.fromHex(str(b, "peer_id"));
        String firstId = new String(hex(tr, "private_message_id"), java.nio.charset.StandardCharsets.US_ASCII);

        Map<String, Packet> originals = new HashMap<>();
        List<Packet> packets = new ArrayList<>();
        List<String> from = new ArrayList<>();
        List<byte[]> ephemerals = new ArrayList<>();
        int relays = 0;
        for (Object o : frames) {
            Map<String, Object> f = map(o);
            byte[] wire = hex(f, "wire");
            Packet p = PacketCodec.decode(wire, false);
            assertArrayEquals(wire, PacketCodec.encode(p));
            assertTrue(ProtocolConstants.MAX_TTL >= p.ttl);
            String pid = Hex.encode(p.packetId());
            String owner = str(byPeer.get(p.sender.hex()), "name");
            if (!owner.equals(str(f, "from"))) {
                // Reenvío: mismo paquete con TTL−1 y firma intacta.
                Packet orig = originals.get(pid);
                assertNotNull("reenvío sin original", orig);
                assertArrayEquals(wire, PacketCodec.encode(RelayRule.decrement(orig)));
                assertTrue(RelayRule.shouldRelay(orig, PeerId.fromHex(str(byName.get(str(f, "from")), "peer_id"))));
                relays++;
                continue;
            }
            originals.put(pid, p);
            if (p.type == MessageType.ANNOUNCE) {
                Announcement an = Announcement.decode(p.payload());
                assertEquals(p.sender, PeerId.fromNoiseKey(an.noiseKey()));
                assertTrue(PacketSigning.verify(p, an.signingKey()));
                assertEquals(Announcement.CAP_SIGNED_PUBLIC, an.capabilities & Announcement.CAP_SIGNED_PUBLIC);
            }
            if (p.type == MessageType.LEAVE || p.type == MessageType.MESSAGE && p.isBroadcast()) {
                assertTrue(PacketSigning.verify(p, hex(byPeer.get(p.sender.hex()), "signing_public")));
            }
            packets.add(p);
            from.add(owner);
            ephemerals.add(hex(f, "sender_ephemeral_private"));
        }
        assertTrue(relays >= 3);

        // Handshake: Java-Bob responde a la Alice Kotlin y Java-Alice inicia como la Kotlin.
        List<Integer> hs = new ArrayList<>();
        for (int i = 0; i < packets.size(); i++) if (packets.get(i).type == MessageType.NOISE_HANDSHAKE) hs.add(i);
        assertEquals(3, hs.size());
        Packet h1 = packets.get(hs.get(0));
        Packet h2 = packets.get(hs.get(1));
        Packet h3 = packets.get(hs.get(2));
        assertEquals(alicePeer, h1.sender);
        assertEquals(bobPeer, h1.recipient);
        X25519KeyPair aliceStatic = X25519KeyPair.fromPrivate(hex(a, "noise_private"));
        X25519KeyPair bobStatic = X25519KeyPair.fromPrivate(hex(b, "noise_private"));
        NoiseSession javaBob = new NoiseSession(bobStatic, NO_RNG)
                .withFixedEphemeral(X25519KeyPair.fromPrivate(ephemerals.get(hs.get(1))));
        NoiseSession.Step r2 = javaBob.process(h1.payload());
        assertArrayEquals(h2.payload(), r2.outgoing);
        assertArrayEquals(PacketCodec.encode(h2), PacketCodec.encode(Packet.directed(MessageType.NOISE_HANDSHAKE, bobPeer,
                alicePeer, r2.outgoing, h2.ttl, h2.timestamp)));
        assertTrue(javaBob.process(h3.payload()).established);
        assertArrayEquals(aliceStatic.publicKey(), javaBob.remoteStatic());

        NoiseSession javaAlice = new NoiseSession(aliceStatic, NO_RNG)
                .withFixedEphemeral(X25519KeyPair.fromPrivate(ephemerals.get(hs.get(0))));
        assertArrayEquals(h1.payload(), javaAlice.initiate());
        NoiseSession.Step a3 = javaAlice.process(h2.payload());
        assertTrue(a3.established);
        assertArrayEquals(h3.payload(), a3.outgoing);

        // Tráfico cifrado (incluido el PRIVATE_MESSAGE fragmentado) en orden.
        FragmentReassembler reassembler = new FragmentReassembler();
        List<String> events = new ArrayList<>();
        List<byte[]> fragmentWires = new ArrayList<>();
        for (int i = hs.get(2) + 1; i < packets.size(); i++) {
            Packet p = packets.get(i);
            if (p.type == MessageType.FRAGMENT) {
                fragmentWires.add(PacketCodec.encode(p));
                FragmentReassembler.Reassembled r = reassembler.accept(p.sender,
                        FragmentPayload.decode(p.payload(), false), p.timestamp);
                if (r == null) continue;
                Packet orig = PacketCodec.decode(r.encoded, false);
                // Java fragmenta igual que Kotlin con el mismo fragmentID.
                List<byte[]> again = Fragmenter.wireFrames(orig, ProtocolConstants.FRAGMENT_THRESHOLD,
                        FragmentPayload.decode(PacketCodec.decode(fragmentWires.get(0), false).payload(), false).fragmentId());
                assertEquals(fragmentWires.size(), again.size());
                for (int k = 0; k < again.size(); k++) assertArrayEquals(fragmentWires.get(k), again.get(k));
                p = orig;
            }
            if (p.type != MessageType.NOISE_ENCRYPTED) continue;
            boolean fromAlice = p.sender.equals(alicePeer);
            NoiseSession receiver = fromAlice ? javaBob : javaAlice;
            NoiseSession sender = fromAlice ? javaAlice : javaBob;
            byte[] pt = receiver.decrypt(p.payload());
            assertArrayEquals(p.payload(), sender.encrypt(pt));
            PeerId to = fromAlice ? bobPeer : alicePeer;
            assertArrayEquals(PacketCodec.encode(p), PacketCodec.encode(Packet.directed(MessageType.NOISE_ENCRYPTED,
                    p.sender, to, p.payload(), p.ttl, p.timestamp)));
            NoisePayload np = NoisePayload.decode(pt);
            switch (np.type) {
                case NoisePayload.PRIVATE_MESSAGE: {
                    PrivateMessage m = PrivateMessage.decode(np.body());
                    assertArrayEquals(np.body(), m.encode());
                    events.add("PM:" + m.messageId + ":" + m.content.length());
                    break;
                }
                case NoisePayload.DELIVERED:
                    events.add("DELIVERED:" + Bytes.fromUtf8(np.body()));
                    assertArrayEquals(pt, new NoisePayload(NoisePayload.DELIVERED, np.body()).encode());
                    break;
                case NoisePayload.READ_RECEIPT:
                    events.add("READ:" + Bytes.fromUtf8(np.body()));
                    break;
                default:
                    events.add("OTHER:" + np.type);
            }
        }
        assertEquals(5, events.size());
        assertTrue(events.get(0), events.get(0).startsWith("PM:" + firstId + ":"));
        assertEquals("DELIVERED:" + firstId, events.get(1));
        assertEquals("READ:" + firstId, events.get(2));
        // Segundo mensaje: texto largo (40 líneas) que viajó fragmentado.
        String secondId = Hex.encode(Bytes.utf8("Unbound-vector-2"));
        assertTrue(events.get(3), events.get(3).startsWith("PM:" + secondId + ":"));
        assertTrue(events.get(3), Integer.parseInt(events.get(3).substring(events.get(3).lastIndexOf(':') + 1)) > 1000);
        assertEquals("DELIVERED:" + secondId, events.get(4));
        assertEquals(13, fragmentWires.size());
    }

    // ------------------------------------------------------------------ ayudas

    private static Map<String, Object> packet(String name) {
        for (Object o : list(root, "packets")) if (name.equals(str(map(o), "name"))) return map(o);
        throw new AssertionError(name);
    }

    /** Decodifica con y sin extensiones, compara cada campo y exige re-codificación idéntica. */
    private static Packet checkPacket(Map<String, Object> pv) {
        String name = str(pv, "name");
        byte[] wire = hex(pv, "wire");
        Packet p = PacketCodec.decode(wire, false);
        assertEquals(name, p, PacketCodec.decode(wire, true));
        assertEquals(name, num(pv, "version"), p.version);
        assertEquals(name, num(pv, "type"), p.type);
        assertEquals(name, num(pv, "ttl"), p.ttl);
        assertEquals(name, num(pv, "timestamp"), p.timestamp);
        assertEquals(name, num(pv, "wire_flags"), wire[11] & 0xFF); // offset de flags en v1 y v2
        assertEquals(name, bool(pv, "compressed"), (wire[11] & PacketFlags.IS_COMPRESSED) != 0);
        assertEquals(name, str(pv, "sender"), p.sender.hex());
        assertEquals(name, str(pv, "recipient"), p.recipient == null ? null : p.recipient.hex());
        assertArrayEquals(name, hex(pv, "payload"), p.payload());
        assertArrayEquals(name, hex(pv, "signature"), p.signature());
        assertEquals(name, str(pv, "packet_id"), Hex.encode(p.packetId()));
        assertArrayEquals(name + " re-codificado", wire, PacketCodec.encode(p));
        return p;
    }
}
