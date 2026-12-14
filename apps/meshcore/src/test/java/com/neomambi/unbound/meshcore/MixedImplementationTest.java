// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore;

import static com.neomambi.unbound.meshcore.Impl.JAVA;
import static com.neomambi.unbound.meshcore.Impl.RUST;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

import com.neomambi.unbound.meshcore.store.FileStore;
import com.neomambi.unbound.meshcore.store.MemoryStore;
import java.util.List;
import org.junit.Before;
import org.junit.Rule;
import org.junit.Test;
import org.junit.rules.TemporaryFolder;

/**
 * Redes mixtas: nodos Java y Rust en la misma red en memoria. Cada nodo es
 * determinista (misma semilla, mismo reloj), así que sustituir cualquier nodo Java por
 * el Rust debe dejar el tráfico idéntico byte a byte: se compara cada ejecución mixta
 * con la misma ejecución solo Java.
 */
public class MixedImplementationTest {
    private static final long HOUR = Sim.HOUR;
    private static final long MiB = 1024 * 1024;
    private static final String TEXT = "hola C, soy A (por B)";

    @Rule
    public TemporaryFolder tmp = new TemporaryFolder();

    @Before
    public void needsNative() {
        Impl.assumeNative();
    }

    /**
     * MESH-01 con relé: A → B (acepta, se reinicia desde disco con su cola) → C, y el
     * recibo autenticado de vuelta por B. {@code bAfter} es la implementación con la
     * que B arranca en cada reinicio (migración del almacén entre implementaciones).
     */
    private List<String> relay(Impl a, Impl b, Impl bAfter, Impl c) throws Exception {
        Sim sim = new Sim(41);
        try {
            Sim.Peer pa = sim.add("A", new MeshConfig(), new MemoryStore(), a);
            Sim.Peer pb = sim.add("B", new MeshConfig(), new FileStore(tmp.newFolder().toPath()), b);
            Sim.Peer pc = sim.add("C", new MeshConfig(), new MemoryStore(), c);
            Sim.pair(pa, pc);
            pb.consent(4 * MiB);
            sim.connect(pa, pb);
            String id = pa.send(pc, TEXT, 6 * HOUR);
            sim.settle();
            assertEquals(MessageState.RELAY_ACCEPTED, pa.state(id));
            assertEquals(1, pb.node.queueStats().relayItems);
            sim.net.isolate("A");
            pb.restartAs(bAfter);
            assertEquals(1, pb.node.queueStats().relayItems);
            sim.connect(pb, pc);
            sim.settle();
            assertEquals(List.of(TEXT), pc.messages);
            assertEquals(List.of(id), pc.messageIds);
            assertTrue(pb.node.queueStats().relayItems >= 2);
            sim.net.isolate("C");
            pb.restartAs(b);
            sim.connect(pa, pb);
            sim.settle();
            assertEquals(MessageState.DELIVERED, pa.state(id));
            assertEquals(List.of(MessageState.QUEUED, MessageState.RELAY_ACCEPTED, MessageState.DELIVERED),
                    pa.states.get(id));
            assertEquals(0, pa.node.queueStats().ownItems);
            assertEquals(1, pc.messages.size());
            assertEquals(0, pb.node.queueStats().frameErrors);
            assertEquals(0, pb.node.queueStats().storageErrors);
            return sim.transcript;
        } finally {
            sim.close();
        }
    }

    private static void assertSameWire(List<String> java, List<String> other) {
        assertNull(Transcripts.firstDifference(java, other));
        assertTrue("transcripción corta (" + java.size() + ")", java.size() > 20);
    }

    @Test
    public void javaToRustRelayToJava() throws Exception {
        assertSameWire(relay(JAVA, JAVA, JAVA, JAVA), relay(JAVA, RUST, RUST, JAVA));
    }

    @Test
    public void rustToJavaRelayToRust() throws Exception {
        List<String> java = relay(JAVA, JAVA, JAVA, JAVA);
        assertSameWire(java, relay(RUST, JAVA, JAVA, RUST));
        assertSameWire(java, relay(RUST, RUST, RUST, RUST));
    }

    /** El relé guarda la cola con una implementación y la entrega con la otra (FileStore compartido). */
    @Test
    public void relayQueueMigratesBetweenImplementations() throws Exception {
        List<String> java = relay(JAVA, JAVA, JAVA, JAVA);
        assertSameWire(java, relay(JAVA, JAVA, RUST, JAVA));
        assertSameWire(java, relay(RUST, RUST, JAVA, RUST));
    }

    /** Entrega en vivo por Noise XX entre una implementación y la otra, en los dos papeles. */
    private List<String> live(Impl a, Impl c) throws Exception {
        Sim sim = new Sim(42);
        try {
            Sim.Peer pa = sim.add("A", new MeshConfig().nickname("Ana"), new MemoryStore(), a);
            Sim.Peer pc = sim.add("C", new MeshConfig().nickname("Carlos"), new MemoryStore(), c);
            Sim.pair(pa, pc);
            long until = sim.clock.nowMillis() + HOUR;
            pa.node.setDiscoveryEnabled(true, until);
            pc.node.setDiscoveryEnabled(true, until);
            sim.connect(pa, pc);
            sim.run(12_000, 1_000);
            assertTrue(pa.node.listContactsJson().contains("\"present\":true"));
            assertTrue(pc.node.listContactsJson().contains("\"present\":true"));
            String id = pa.send(pc, "en vivo ñ", HOUR);
            String back = pc.send(pa, "respuesta", HOUR);
            sim.run(5_000, 500);
            assertEquals(List.of("en vivo ñ"), pc.messages);
            assertEquals(List.of("respuesta"), pa.messages);
            assertEquals(MessageState.DELIVERED, pa.state(id));
            assertEquals(MessageState.DELIVERED, pc.state(back));
            pa.node.shutdown();
            sim.net.pump();
            return sim.transcript;
        } finally {
            sim.close();
        }
    }

    @Test
    public void liveNoiseXxBetweenJavaAndRust() throws Exception {
        List<String> java = live(JAVA, JAVA);
        assertSameWire(java, live(JAVA, RUST));
        assertSameWire(java, live(RUST, JAVA));
        assertSameWire(java, live(RUST, RUST));
    }
}
