// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore;

import static com.neomambi.unbound.meshcore.Impl.JAVA;
import static com.neomambi.unbound.meshcore.Impl.RUST;
import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

import com.neomambi.unbound.meshcore.store.FileStore;
import com.neomambi.unbound.meshcore.store.MemoryStore;
import com.neomambi.unbound.meshcore.testutil.SeededRandom;
import com.neomambi.unbound.meshcore.testutil.TestClock;
import com.neomambi.unbound.meshcore.util.Hex;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.stream.Collectors;
import java.util.stream.Stream;
import org.junit.Before;
import org.junit.Rule;
import org.junit.Test;
import org.junit.rules.TemporaryFolder;

/**
 * Migración del almacén: un usuario que pasa de la implementación Java a la Rust (o
 * vuelve) conserva identidad, contactos, consentimiento, cola, estados e IDs vistos.
 * El FileStore de Rust lee lo que escribe el Java y al revés; con las mismas
 * operaciones los dos escriben exactamente los mismos ficheros.
 */
public class StoreMigrationTest {
    private static final long MiB = 1024 * 1024;

    @Rule
    public TemporaryFolder tmp = new TemporaryFolder();

    @Before
    public void needsNative() {
        Impl.assumeNative();
    }

    private static final class Populated {
        final List<String> ids = new ArrayList<>();
        List<String> transcript;
        long now;
    }

    /**
     * Deja en el almacén de B de todo: identidad, contactos (uno con cambio de
     * identidad pendiente), política de relé, cola propia y ajena, estados de mensajes
     * (incluido uno REJECTED) e IDs vistos.
     */
    private Populated populate(Impl bImpl, Path dir) throws Exception {
        Populated out = new Populated();
        Sim sim = new Sim(51);
        try {
            Sim.Peer a = sim.add("A");
            Sim.Peer b = sim.add("B", new MeshConfig().nickname("Berta"), new FileStore(dir), bImpl);
            Sim.Peer c = sim.add("C", new MeshConfig().nickname("Carlos"), new MemoryStore());
            Sim.Peer d = sim.add("D", new MeshConfig().nickname("Dora"), new MemoryStore());
            Sim.pair(a, c);
            Sim.pair(b, c);
            Sim.pair(b, d);
            b.consent(4 * MiB);
            sim.connect(a, b);
            out.ids.add(a.send(c, "ajeno, guardado por B", 6 * Sim.HOUR));
            sim.settle();
            assertEquals(1, b.node.queueStats().relayItems);
            out.ids.add(b.send(c, "propio para C", 6 * Sim.HOUR));
            out.ids.add(b.send(d, "propio para D", 3 * Sim.HOUR));
            // D reinstala con el mismo apodo: B recibe la tarjeta nueva (MESH-05).
            Sim.Peer d2 = sim.add("D2", new MeshConfig().nickname("Dora"), new MemoryStore());
            assertEquals(MeshNode.ADD_KEY_CHANGED, b.node.addContact(d2.node.getIdentityUrl()));
            sim.run(10_000, 1_000);
            out.transcript = sim.transcript;
            out.now = sim.clock.nowMillis();
            return out;
        } finally {
            sim.close();
        }
    }

    /** Todo lo observable de un nodo recién abierto sobre un almacén. */
    private static String snapshot(Impl impl, Path dir, long now, List<String> ids) throws Exception {
        TestClock clock = new TestClock(now);
        try (MeshNodeApi n = impl.open(new MeshConfig().nickname("Berta"), new FileStore(dir), clock,
                SeededRandom.none())) {
            StringBuilder sb = new StringBuilder();
            sb.append(n.getIdentityUrl()).append('\n').append(n.fingerprint()).append('\n');
            sb.append(n.peerIdHex()).append('\n').append(n.listContactsJson()).append('\n');
            for (Contact c : n.listContacts()) {
                sb.append(c.id).append(' ').append(c.nickname).append(' ').append(c.status).append(' ')
                        .append(c.addedAt).append(' ').append(Hex.encode(c.noiseKey())).append(' ')
                        .append(Hex.encode(c.signingKey())).append(' ').append(c.pendingFingerprint()).append('\n');
            }
            for (String id : ids) sb.append(id).append('=').append(n.getMessageState(id)).append('\n');
            MeshNode.QueueStats q = n.queueStats();
            sb.append(q.ownItems).append(' ').append(q.relayItems).append(' ').append(q.totalBytes).append(' ')
                    .append(q.relayBytes).append(' ').append(q.seenIds).append(' ').append(q.relaying).append(' ')
                    .append(q.storageErrors).append(' ').append(q.frameErrors).append('\n');
            sb.append(n.queueStatsJson()).append(' ').append(n.isDiscoveryActive());
            return sb.toString();
        }
    }

    private static void assertMigrates(Path dir, Populated p) throws Exception {
        String java = snapshot(JAVA, dir, p.now, p.ids);
        String rust = snapshot(RUST, dir, p.now, p.ids);
        assertEquals(java, rust);
        assertTrue(java, java.contains("\"status\":\"IDENTITY_CHANGED\""));
        assertTrue(java, java.contains("=" + MessageState.REJECTED));
        assertTrue(java, java.contains("=" + MessageState.QUEUED));
        assertTrue(java, java.contains("\"relaying\":true"));
        // Abrir con una y otra implementación no cambia el almacén: se puede volver atrás.
        assertEquals(java, snapshot(JAVA, dir, p.now, p.ids));
    }

    @Test
    public void javaStoreOpensInRust() throws Exception {
        Path dir = tmp.newFolder("java").toPath();
        assertMigrates(dir, populate(JAVA, dir));
    }

    @Test
    public void rustStoreOpensInJava() throws Exception {
        Path dir = tmp.newFolder("rust").toPath();
        assertMigrates(dir, populate(RUST, dir));
    }

    @Test
    public void sameOperationsWriteIdenticalFiles() throws Exception {
        Path j = tmp.newFolder("j").toPath();
        Path r = tmp.newFolder("r").toPath();
        Populated pj = populate(JAVA, j);
        Populated pr = populate(RUST, r);
        assertNull(Transcripts.firstDifference(pj.transcript, pr.transcript));
        List<String> names = files(j);
        assertEquals(names, files(r));
        assertTrue(names.toString(), names.size() >= 8);
        assertTrue(names.stream().noneMatch(n -> n.endsWith(".tmp")));
        for (String n : names) assertArrayEquals(n, Files.readAllBytes(j.resolve(n)), Files.readAllBytes(r.resolve(n)));
    }

    private static List<String> files(Path dir) throws Exception {
        try (Stream<Path> s = Files.list(dir)) {
            return s.map(p -> p.getFileName().toString()).sorted().collect(Collectors.toList());
        }
    }
}
