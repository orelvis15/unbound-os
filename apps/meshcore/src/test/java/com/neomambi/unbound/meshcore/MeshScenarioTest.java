// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertTrue;
import static org.junit.Assert.fail;

import com.neomambi.unbound.meshcore.envelope.Envelope;
import com.neomambi.unbound.meshcore.envelope.LinkFrame;
import com.neomambi.unbound.meshcore.neomambi.ContactUrl;
import com.neomambi.unbound.meshcore.neomambi.MessageType;
import com.neomambi.unbound.meshcore.neomambi.Packet;
import com.neomambi.unbound.meshcore.neomambi.PacketCodec;
import com.neomambi.unbound.meshcore.neomambi.PeerId;
import com.neomambi.unbound.meshcore.store.FileStore;
import com.neomambi.unbound.meshcore.store.MemoryStore;
import com.neomambi.unbound.meshcore.testutil.SeededRandom;
import com.neomambi.unbound.meshcore.transport.Link;
import java.util.ArrayList;
import java.util.List;
import org.junit.AfterClass;
import org.junit.Rule;
import org.junit.Test;
import org.junit.rules.TemporaryFolder;
import org.junit.rules.TestRule;
import org.junit.runner.RunWith;
import org.junit.runners.Parameterized;
import org.junit.runners.Parameterized.Parameter;
import org.junit.runners.Parameterized.Parameters;

/**
 * Escenarios de la especificación (§10, §13 MESH-01..05) sobre nodos reales y una
 * red en memoria. A y C son contactos verificados; B es un relé.
 */
@RunWith(Parameterized.class)
public class MeshScenarioTest {
    private static final long HOUR = Sim.HOUR;
    private static final long MiB = 1024 * 1024;

    @Parameters(name = "{0}")
    public static List<Object[]> impls() {
        return Impl.parameters();
    }

    /** Implementación de los nodos: cada escenario se ejecuta con Java y con Rust. */
    @Parameter
    public Impl impl;

    @Rule
    public TemporaryFolder tmp = new TemporaryFolder();

    @Rule
    public TestRule transcripts = Transcripts.recorder(() -> impl);

    /** Mismas tramas y eventos con las dos implementaciones. */
    @AfterClass
    public static void sameTranscriptsInJavaAndRust() {
        Transcripts.assertSameAcrossImplementations(MeshScenarioTest.class);
    }

    // ------------------------------------------------------------------ MESH-01

    @Test
    public void offlineRelayWithRestartingRelayDeliversOnceWithAuthenticatedReceipt() throws Exception {
        Sim sim = new Sim(1, impl);
        Sim.Peer a = sim.add("A");
        Sim.Peer b = sim.add("B", new MeshConfig(), new FileStore(tmp.newFolder("B").toPath()));
        Sim.Peer c = sim.add("C");
        Sim.pair(a, c);
        b.consent(4 * MiB);

        sim.connect(a, b);
        String id = a.send(c, "hola C, soy A", 6 * HOUR);
        assertEquals(MessageState.QUEUED, a.states.get(id).get(0).intValue());
        sim.settle();
        assertEquals("un relé que acepta NO es entrega final", MessageState.RELAY_ACCEPTED, a.state(id));
        assertEquals(1, b.node.queueStats().relayItems);

        // A se apaga; B reinicia desde disco (cola, consentimiento, IDs vistos).
        sim.net.isolate("A");
        b.restart();
        assertEquals(1, b.node.queueStats().relayItems);
        assertTrue(b.node.queueStats().relaying);

        sim.connect(b, c);
        sim.settle();
        assertEquals(List.of("hola C, soy A"), c.messages);
        assertEquals(List.of(id), c.messageIds);

        // El recibo de C viaja de vuelta por B, que vuelve a reiniciar con él en cola.
        assertTrue(b.node.queueStats().relayItems >= 2);
        sim.net.isolate("C");
        b.restart();
        sim.connect(a, b);
        sim.settle();
        assertEquals(MessageState.DELIVERED, a.state(id));
        assertEquals(List.of(MessageState.QUEUED, MessageState.RELAY_ACCEPTED, MessageState.DELIVERED), a.states.get(id));
        assertEquals(0, a.node.queueStats().ownItems);
        assertEquals("C no recibe copias extra", 1, c.messages.size());
    }

    // ------------------------------------------------------------------ §10 modelo

    @Test
    public void relayWithoutConsentDeliversNothing() throws Exception {
        Sim sim = new Sim(2, impl);
        Sim.Peer a = sim.add("A");
        Sim.Peer b = sim.add("B");
        Sim.Peer c = sim.add("C");
        Sim.pair(a, c);
        sim.connect(a, b);
        String id = a.send(c, "sin permiso", 6 * HOUR);
        sim.settle();
        assertEquals(0, b.node.queueStats().relayItems);
        assertEquals(MessageState.QUEUED, a.state(id));
        sim.net.isolate("A");
        sim.connect(b, c);
        sim.settle();
        assertEquals(0, c.messages.size());

        // El consentimiento se puede revocar: borra lo retenido.
        b.consent(4 * MiB);
        sim.net.isolate("C");
        sim.connect(a, b);
        sim.run(90_000, 1_000);
        assertEquals(1, b.node.queueStats().relayItems);
        b.node.allowRelay(false, 0, 0);
        assertEquals(0, b.node.queueStats().relayItems);
        assertFalse(b.node.queueStats().relaying);
    }

    @Test
    public void expiredEnvelopesArePurgedAndNeverDelivered() throws Exception {
        Sim sim = new Sim(3, impl);
        Sim.Peer a = sim.add("A");
        Sim.Peer b = sim.add("B");
        Sim.Peer c = sim.add("C");
        Sim.pair(a, c);
        b.consent(4 * MiB);
        sim.connect(a, b);
        String id = a.send(c, "caduca pronto", 60_000);
        sim.settle();
        assertEquals(1, b.node.queueStats().relayItems);
        sim.net.isolate("A");
        sim.run(60_000, 5_000);
        assertEquals("el relé purga al caducar", 0, b.node.queueStats().relayItems);
        assertEquals(MessageState.EXPIRED, a.state(id));
        sim.connect(b, c);
        sim.settle();
        assertEquals(0, c.messages.size());
    }

    @Test
    public void hopLimitIsEnforced() throws Exception {
        // Control positivo: max_hops=2 llega a distancia 2 (A→R1→C).
        Sim ok = new Sim(4, impl);
        Sim.Peer a = ok.add("A", new MeshConfig().maxHops(2), new MemoryStore());
        Sim.Peer r1 = ok.add("R1");
        Sim.Peer c = ok.add("C");
        Sim.pair(a, c);
        r1.consent(4 * MiB);
        ok.connect(a, r1);
        a.send(c, "dos saltos", 6 * HOUR);
        ok.settle();
        ok.net.isolate("A");
        ok.connect(r1, c);
        ok.settle();
        assertEquals(1, c.messages.size());

        // Saltos agotados: A→R1→R2→C no llega.
        Sim far = new Sim(5, impl);
        Sim.Peer a2 = far.add("A", new MeshConfig().maxHops(2), new MemoryStore());
        Sim.Peer s1 = far.add("R1");
        Sim.Peer s2 = far.add("R2");
        Sim.Peer c2 = far.add("C");
        Sim.pair(a2, c2);
        s1.consent(4 * MiB);
        s2.consent(4 * MiB);
        far.connect(a2, s1);
        far.settle();
        a2.send(c2, "tres saltos", 6 * HOUR);
        far.settle();
        far.net.isolate("A");
        far.connect(s1, s2);
        far.settle();
        assertEquals("R2 no guarda un sobre sin saltos", 0, s2.node.queueStats().relayItems);
        far.net.isolate("R1");
        far.connect(s2, c2);
        far.settle();
        assertEquals(0, c2.messages.size());
    }

    @Test
    public void duplicatesAcrossPathsAndReplaysYieldOneCopy() throws Exception {
        Sim sim = new Sim(6, impl);
        sim.net.withLoss(0, 0.3);
        Sim.Peer a = sim.add("A");
        Sim.Peer b1 = sim.add("B1");
        Sim.Peer b2 = sim.add("B2");
        Sim.Peer c = sim.add("C");
        Sim.pair(a, c);
        b1.consent(4 * MiB);
        b2.consent(4 * MiB);
        sim.connect(a, b1);
        sim.connect(a, b2);
        String id = a.send(c, "una sola vez", 6 * HOUR);
        sim.settle();
        assertEquals(1, b1.node.queueStats().relayItems);
        assertEquals(1, b2.node.queueStats().relayItems);
        sim.net.isolate("A");
        sim.connect(b1, c);
        sim.connect(b2, c);
        sim.settle();
        assertEquals(List.of("una sola vez"), c.messages);

        // Reinyección directa del mismo sobre: DUPLICATE y sin segunda entrega.
        Raw raw = Raw.attach(c.node, sim);
        Envelope copy = Raw.pull(a.node, sim).get(0);
        assertEquals(id, copy.idHex());
        assertEquals(LinkFrame.ACK_DUPLICATE, raw.push(copy, sim));
        assertEquals(1, c.messages.size());
    }

    // ------------------------------------------------------------------ MESH-02

    @Test
    public void tamperedEnvelopesAreDiscardedWithoutBlockingTheAuthenticOne() throws Exception {
        Sim sim = new Sim(7, impl);
        Sim.Peer a = sim.add("A");
        Sim.Peer c = sim.add("C");
        Sim.pair(a, c);
        String id = a.send(c, "íntegro", 6 * HOUR);
        Envelope env = Raw.pull(a.node, sim).get(0);
        Raw raw = Raw.attach(c.node, sim);

        byte[] ct = env.ciphertext();
        ct[ct.length / 2] ^= 0x01;
        Envelope flipped = new Envelope(env.id(), env.token(), env.expiresAt, env.maxHops, env.hopsLeft, ct);
        assertEquals(LinkFrame.ACK_REJECTED_INVALID, raw.push(flipped, sim));
        Envelope shifted = new Envelope(env.id(), env.token(), env.expiresAt + 1, env.maxHops, env.hopsLeft,
                env.ciphertext());
        assertEquals("la cabecera es AD", LinkFrame.ACK_REJECTED_INVALID, raw.push(shifted, sim));
        assertEquals(0, c.messages.size());

        assertEquals(LinkFrame.ACK_ACCEPTED, raw.push(env, sim));
        assertEquals(List.of("íntegro"), c.messages);
        assertEquals(id, c.messageIds.get(0));
    }

    @Test
    public void structurallyInvalidEnvelopesAreNotStoredByRelays() throws Exception {
        Sim sim = new Sim(8, impl);
        Sim.Peer b = sim.add("B");
        b.consent(4 * MiB);
        Raw raw = Raw.attach(b.node, sim);
        long now = sim.clock.nowMillis();
        SeededRandom r = new SeededRandom(9);
        assertEquals("caducado", LinkFrame.ACK_REJECTED_INVALID,
                raw.push(new Envelope(r.bytes(16), r.bytes(16), now - 1, 4, 4, r.bytes(200)), sim));
        assertEquals("caducidad lejana (reloj adelantado)", LinkFrame.ACK_REJECTED_INVALID,
                raw.push(new Envelope(r.bytes(16), r.bytes(16), now + 48 * HOUR, 4, 4, r.bytes(200)), sim));
        assertEquals("hops_left > max_hops", LinkFrame.ACK_REJECTED_INVALID,
                raw.push(new Envelope(r.bytes(16), r.bytes(16), now + HOUR, 2, 3, r.bytes(200)), sim));
        assertEquals("sin saltos", LinkFrame.ACK_REJECTED_INVALID,
                raw.push(new Envelope(r.bytes(16), r.bytes(16), now + HOUR, 4, 0, r.bytes(200)), sim));
        assertEquals("último salto: solo para el destinatario", LinkFrame.ACK_REJECTED_POLICY,
                raw.push(new Envelope(r.bytes(16), r.bytes(16), now + HOUR, 4, 1, r.bytes(200)), sim));
        assertEquals(0, b.node.queueStats().relayItems);
        // Dentro del margen de reloj (24 h + 10 min) sí se acepta.
        Envelope skewed = new Envelope(r.bytes(16), r.bytes(16), now + 24 * HOUR + 5 * 60_000, 4, 4, r.bytes(200));
        assertEquals(LinkFrame.ACK_ACCEPTED, raw.push(skewed, sim));
        assertEquals(1, b.node.queueStats().relayItems);
        assertEquals(LinkFrame.ACK_DUPLICATE, raw.push(skewed, sim));
    }

    // ------------------------------------------------------------------ MESH-03

    @Test
    public void queueLimitsAreRespected() throws Exception {
        Sim sim = new Sim(10, impl);
        Sim.Peer a = sim.add("A", new MeshConfig().profileQueueBytes(100_000), new MemoryStore());
        Sim.Peer b = sim.add("B", new MeshConfig().neighbourQueueBytes(40_000).profileQueueBytes(50_000),
                new MemoryStore());
        Sim.Peer c = sim.add("C");
        Sim.pair(a, c);
        Sim.pair(b, c);
        b.consent(4 * MiB);
        String big = "x".repeat(15_000);
        List<String> ids = new ArrayList<>();
        for (int i = 0; i < 6; i++) ids.add(a.send(c, big, 6 * HOUR));
        try {
            a.send(c, big, 6 * HOUR);
            fail("la cola propia de 100 kB admitió 7 sobres de 16 kB");
        } catch (MeshException e) {
            assertEquals(MeshException.Reason.QUEUE_FULL, e.reason);
        }
        sim.connect(a, b);
        sim.settle();
        MeshNode.QueueStats bs = b.node.queueStats();
        assertEquals("límite por vecino (2 MiB por defecto, aquí 40 kB)", 2, bs.relayItems);
        assertTrue(bs.relayBytes <= 40_000);
        long accepted = ids.stream().filter(id -> a.state(id) == MessageState.RELAY_ACCEPTED).count();
        assertEquals(2, accepted);

        // Lo propio tiene prioridad: B desplaza sobres ajenos para sus mensajes, nunca al revés.
        b.send(c, big, 6 * HOUR);
        b.send(c, big, 6 * HOUR);
        bs = b.node.queueStats();
        assertEquals(2, bs.ownItems);
        assertEquals(1, bs.relayItems);
        assertTrue(bs.totalBytes <= 50_000);
        b.send(c, big, 6 * HOUR);
        assertEquals(0, b.node.queueStats().relayItems);
        try {
            b.send(c, big, 6 * HOUR);
            fail("perfil de 50 kB con 4 sobres propios de 16 kB");
        } catch (MeshException e) {
            assertEquals(MeshException.Reason.QUEUE_FULL, e.reason);
        }

        // Cuota de consentimiento: con 20 kB solo cabe un sobre ajeno.
        Sim.Peer q = sim.add("Q");
        q.consent(20_000);
        sim.connect(a, q);
        sim.settle();
        assertEquals(1, q.node.queueStats().relayItems);
        // Bajar la cuota descarta lo que sobra.
        q.consent(1_000);
        assertEquals(0, q.node.queueStats().relayItems);
    }

    @Test
    public void lowBatteryStopsRelayingAndResumesWhenCharged() throws Exception {
        Sim sim = new Sim(11, impl);
        Sim.Peer a = sim.add("A");
        Sim.Peer b = sim.add("B");
        Sim.Peer c = sim.add("C");
        Sim.pair(a, c);
        b.consent(4 * MiB);
        b.node.setBatteryLevel(15, false);
        assertFalse(b.node.queueStats().relaying);
        sim.connect(a, b);
        String id = a.send(c, "batería", 6 * HOUR);
        sim.settle();
        assertEquals(0, b.node.queueStats().relayItems);
        assertEquals(MessageState.QUEUED, a.state(id));

        b.node.setBatteryLevel(60, false);
        sim.run(70_000, 1_000); // reintento tras el rechazo por política
        assertEquals(1, b.node.queueStats().relayItems);
        assertEquals(MessageState.RELAY_ACCEPTED, a.state(id));

        sim.net.isolate("A");
        b.node.setBatteryLevel(19, false);
        sim.connect(b, c);
        sim.settle();
        assertEquals("con batería baja no se reenvía", 0, c.messages.size());
        b.node.setBatteryLevel(19, true);
        sim.settle();
        assertEquals(1, c.messages.size());
    }

    // ------------------------------------------------------------------ MESH-05

    @Test
    public void keyChangeWarnsRequiresVerificationAndNeverRevealsContent() throws Exception {
        Sim sim = new Sim(12, impl);
        Sim.Peer a = sim.add("A");
        Sim.Peer b = sim.add("B");
        Sim.Peer c = sim.add("C", new MeshConfig().nickname("Carmen"), new MemoryStore());
        Sim.pair(a, c);
        String cid = a.contactIdOf(c);
        b.consent(4 * MiB);

        // C reinstala: identidad nueva con el mismo nombre. Conoce a A de nuevo.
        sim.net.isolate("C");
        Sim.Peer c2 = sim.add("C2", new MeshConfig().nickname("Carmen"), new MemoryStore());
        assertEquals(MeshNode.ADD_OK, c2.node.addContact(a.node.getIdentityUrl()));

        sim.connect(a, b);
        String old = a.send(c, "sobre antiguo", 6 * HOUR);
        sim.settle();
        sim.net.isolate("A");
        sim.connect(b, c2);
        sim.settle();
        assertEquals("otra identidad no puede leerlo", 0, c2.messages.size());

        // A escanea la tarjeta nueva: aviso, pendientes cancelados, envíos bloqueados.
        assertEquals(MeshNode.ADD_KEY_CHANGED, a.node.addContact(c2.node.getIdentityUrl()));
        assertEquals(List.of(cid), a.identityChanges);
        assertEquals(MessageState.REJECTED, a.state(old));
        try {
            a.node.sendLocal(cid, "bloqueado".getBytes(), HOUR);
            fail("envío a identidad cambiada sin verificar");
        } catch (MeshException e) {
            assertEquals(MeshException.Reason.IDENTITY_CHANGED, e.reason);
        }
        String json = a.node.listContactsJson();
        assertTrue(json, json.contains("\"status\":\"IDENTITY_CHANGED\""));
        assertTrue(json, json.contains("\"pendingFingerprint\":\"" + c2.node.fingerprint() + "\""));

        // Nueva verificación explícita: a partir de aquí se cifra para la clave nueva.
        assertTrue(a.node.confirmIdentityChange(cid));
        assertEquals(cid, a.contactIdOf(c2));
        sim.net.isolate("B");
        sim.connect(a, c2);
        a.node.sendLocal(cid, "tras verificar".getBytes(), HOUR);
        sim.settle();
        assertEquals(List.of("tras verificar"), c2.messages);
    }

    @Test
    public void partialKeyMatchIsAKeyChangeAndSameNameCanBeForcedAsNew() throws Exception {
        Sim sim = new Sim(13, impl);
        Sim.Peer a = sim.add("A");
        Sim.Peer c = sim.add("C", new MeshConfig().nickname("Luis"), new MemoryStore());
        Sim.pair(a, c);
        ContactUrl real = ContactUrl.parseVerified(c.node.getIdentityUrl());
        byte[] otherSigning = com.neomambi.unbound.meshcore.crypto.Crypto.ed25519PublicKey(new byte[32]);
        String forged = ContactUrl.of(real.noiseKey(), otherSigning, "Luis").encode();
        assertEquals(MeshNode.ADD_KEY_CHANGED, a.node.addContact(forged));
        assertEquals(1, a.identityChanges.size());
        // Escanear de nuevo la tarjeta auténtica restablece la verificación.
        assertEquals(MeshNode.ADD_ALREADY_KNOWN, a.node.addContact(c.node.getIdentityUrl()));
        assertTrue(a.node.listContactsJson().contains("\"status\":\"VERIFIED\""));

        Sim.Peer otherLuis = sim.add("L2", new MeshConfig().nickname("Luis"), new MemoryStore());
        assertEquals(MeshNode.ADD_OK, a.node.addContactAsNew(otherLuis.node.getIdentityUrl()));
        assertEquals(2, a.node.listContacts().size());
        assertEquals(MeshNode.ADD_SELF, a.node.addContact(a.node.getIdentityUrl()));
        assertEquals(MeshNode.ADD_INVALID, a.node.addContact("neomambi://contact?p=00"));
    }

    // ------------------------------------------------------------------ revocación y en vivo

    @Test
    public void revokePeerCancelsAndPurges() throws Exception {
        Sim sim = new Sim(14, impl);
        Sim.Peer a = sim.add("A");
        Sim.Peer c = sim.add("C");
        Sim.pair(a, c);
        String cid = a.contactIdOf(c);
        String id = a.send(c, "pendiente", 6 * HOUR);
        assertEquals(1, a.node.queueStats().ownItems);
        assertTrue(a.node.revokePeer(cid));
        assertEquals(MessageState.REJECTED, a.state(id));
        assertEquals(0, a.node.queueStats().ownItems);
        assertTrue(a.node.listContacts().isEmpty());
        try {
            a.node.sendLocal(cid, "x".getBytes(), HOUR);
            fail();
        } catch (MeshException e) {
            assertEquals(MeshException.Reason.UNKNOWN_CONTACT, e.reason);
        }
        sim.connect(a, c);
        sim.settle();
        assertEquals(0, c.messages.size());
    }

    @Test
    public void liveDeliveryOverNoiseXxIsExactlyOnce() throws Exception {
        Sim sim = new Sim(15, impl);
        Sim.Peer a = sim.add("A");
        Sim.Peer c = sim.add("C");
        Sim.pair(a, c);
        long until = sim.clock.nowMillis() + HOUR;
        a.node.setDiscoveryEnabled(true, until);
        c.node.setDiscoveryEnabled(true, until);
        sim.connect(a, c);
        sim.run(12_000, 1_000);
        assertTrue(a.node.listContactsJson().contains("\"present\":true"));
        String id = a.send(c, "en vivo", HOUR);
        sim.run(5_000, 500);
        assertEquals(List.of("en vivo"), c.messages);
        assertEquals(MessageState.DELIVERED, a.state(id));
        assertEquals(0, a.node.queueStats().ownItems);

        // Sin extensión 0x30 (como un nodo Neo Mambí) sigue funcionando por Noise.
        Sim nm = new Sim(16, impl);
        Sim.Peer x = nm.add("X", new MeshConfig().unboundExtensions(false), new MemoryStore());
        Sim.Peer y = nm.add("Y", new MeshConfig().unboundExtensions(false), new MemoryStore());
        Sim.pair(x, y);
        x.node.setDiscoveryEnabled(true, until);
        y.node.setDiscoveryEnabled(true, until);
        nm.connect(x, y);
        nm.run(12_000, 1_000);
        String id2 = x.send(y, "solo Noise", HOUR);
        nm.run(5_000, 500);
        assertEquals(List.of("solo Noise"), y.messages);
        assertEquals(MessageState.DELIVERED, x.state(id2));
    }

    @Test
    public void invalidArgumentsAreRefused() throws Exception {
        Sim sim = new Sim(17, impl);
        Sim.Peer a = sim.add("A");
        Sim.Peer c = sim.add("C");
        Sim.pair(a, c);
        String cid = a.contactIdOf(c);
        for (long ttl : new long[] {0, -1, 24 * HOUR + 1}) {
            try {
                a.node.sendLocal(cid, "x".getBytes(), ttl);
                fail("ttl " + ttl);
            } catch (MeshException e) {
                assertEquals(MeshException.Reason.INVALID_ARGUMENT, e.reason);
            }
        }
        try {
            a.node.sendLocal(cid, new byte[20_000], HOUR);
            fail("cuerpo > 16 KiB");
        } catch (MeshException e) {
            assertEquals(MeshException.Reason.INVALID_ARGUMENT, e.reason);
        }
        assertEquals(MessageState.UNKNOWN, a.node.getMessageState("00".repeat(16)));
        a.send(c, "a purgar", HOUR);
        a.node.purgeQueue();
        assertEquals(0, a.node.queueStats().ownItems);
    }

    // ------------------------------------------------------------------ enlace de laboratorio

    /** Enlace manual que captura lo que el nodo envía y permite inyectar tramas 0x30. */
    static final class Raw implements Link {
        final String id;
        final List<byte[]> sent = new ArrayList<>();
        final MeshNodeApi node;
        final PeerId hop;
        private final Sim sim;

        Raw(MeshNodeApi node, String id, Sim sim) {
            this.node = node;
            this.id = id;
            this.hop = new PeerId(new SeededRandom(id.hashCode()).bytes(8));
            this.sim = sim;
        }

        static Raw attach(MeshNodeApi node, Sim sim) {
            Raw r = new Raw(node, "raw-" + sim.nextLinkNumber(), sim);
            node.onLinkUp(r);
            r.sent.clear();
            return r;
        }

        /** Saca del nodo los sobres que ofrece (OFFER → REQUEST → ENVELOPE). */
        static List<Envelope> pull(MeshNodeApi node, Sim sim) {
            Raw r = new Raw(node, "pull-" + sim.nextLinkNumber(), sim);
            node.onLinkUp(r);
            List<byte[]> ids = new ArrayList<>();
            for (LinkFrame f : r.frames()) if (f.subtype == LinkFrame.OFFER) for (var o : f.offers) ids.add(o.id);
            r.sent.clear();
            r.inject(LinkFrame.request(ids), sim);
            List<Envelope> out = new ArrayList<>();
            for (LinkFrame f : r.frames()) if (f.subtype == LinkFrame.ENVELOPE) out.add(f.envelope);
            node.onLinkDown(r.id);
            return out;
        }

        int push(Envelope e, Sim sim) {
            sent.clear();
            inject(LinkFrame.envelope(e), sim);
            for (LinkFrame f : frames()) {
                if (f.subtype == LinkFrame.HOP_ACK) {
                    for (int i = 0; i < f.ids.size(); i++) {
                        if (java.util.Arrays.equals(f.ids.get(i), e.id())) return f.ackCodes.get(i)[0];
                    }
                }
            }
            throw new AssertionError("sin HOP_ACK");
        }

        void inject(byte[] linkPayload, Sim sim) {
            Packet p = Packet.broadcast(MessageType.UNBOUND_ENVELOPE, hop, linkPayload, 1, sim.clock.nowMillis());
            node.onFrame(id, PacketCodec.encode(p));
            sim.clock.advance(1); // packetId distinto para la siguiente inyección
        }

        List<LinkFrame> frames() {
            List<LinkFrame> out = new ArrayList<>();
            for (byte[] w : sent) {
                Packet p = PacketCodec.tryDecode(w, true);
                assertNotNull(p);
                if (p.type == MessageType.UNBOUND_ENVELOPE) {
                    assertEquals("las tramas de la extensión son de un salto", 1, p.ttl);
                    assertEquals(null, PacketCodec.tryDecode(w, false));
                    out.add(LinkFrame.decode(p.payload()));
                }
            }
            return out;
        }

        @Override
        public String id() {
            return id;
        }

        @Override
        public int maxFrameSize() {
            return 65_535;
        }

        @Override
        public boolean send(byte[] frame) {
            sent.add(frame.clone());
            sim.transcript.add(id + " > " + com.neomambi.unbound.meshcore.util.Hex.encode(frame));
            return true;
        }
    }
}
