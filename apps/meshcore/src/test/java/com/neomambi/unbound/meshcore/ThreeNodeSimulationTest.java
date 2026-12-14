// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertTrue;

import com.neomambi.unbound.meshcore.store.FileStore;
import com.neomambi.unbound.meshcore.store.MemoryStore;
import java.util.ArrayList;
import java.util.HashSet;
import java.util.List;
import java.util.Set;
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
 * Objetivo §8: A y C nunca coinciden. Fase 1 solo enlace A–B, A se apaga; fase 2 solo
 * enlace B–C. 100 mensajes con pérdida y duplicación de tramas: ≥ 95 entregados y
 * ninguno dos veces.
 */
@RunWith(Parameterized.class)
public class ThreeNodeSimulationTest {
    @Parameters(name = "{0}")
    public static List<Object[]> impls() {
        return Impl.parameters();
    }

    @Parameter
    public Impl impl;

    @Rule
    public TestRule transcripts = Transcripts.recorder(() -> impl);

    @AfterClass
    public static void sameTranscriptsInJavaAndRust() {
        Transcripts.assertSameAcrossImplementations(ThreeNodeSimulationTest.class);
    }

    @Rule
    public TemporaryFolder tmp = new TemporaryFolder();

    @Test
    public void hundredMessagesThroughAnIntermittentRelay() throws Exception {
        for (long seed : new long[] {21, 22, 23}) runOnce(seed, seed == 22);
    }

    private void runOnce(long seed, boolean restartRelay) throws Exception {
        Sim sim = new Sim(seed, impl);
        sim.net.withLoss(0.05, 0.05);
        Sim.Peer a = sim.add("A");
        Sim.Peer b = sim.add("B", new MeshConfig(), restartRelay
                ? new FileStore(tmp.newFolder("B" + seed).toPath()) : new MemoryStore());
        Sim.Peer c = sim.add("C");
        Sim.pair(a, c);
        b.consent(8L * 1024 * 1024);

        sim.connect(a, b);
        List<String> ids = new ArrayList<>();
        for (int i = 0; i < 100; i++) {
            ids.add(a.send(c, "mensaje " + i + " " + "·".repeat(i % 40), 12 * Sim.HOUR));
            if (i % 10 == 9) sim.run(2_000, 500);
        }
        sim.run(120_000, 1_000);
        long accepted = ids.stream().filter(id -> a.state(id) == MessageState.RELAY_ACCEPTED).count();
        sim.net.isolate("A");
        if (restartRelay) b.restart();

        sim.connect(b, c);
        sim.run(180_000, 1_000);

        Set<String> unique = new HashSet<>(c.messageIds);
        assertEquals("seed " + seed + ": duplicados visibles", unique.size(), c.messageIds.size());
        assertTrue("seed " + seed + ": entregados " + unique.size(), unique.size() >= 95);
        assertTrue(ids.containsAll(unique));
        assertTrue("seed " + seed + ": aceptados por B " + accepted, accepted >= 95);
        for (int i = 0; i < c.messages.size(); i++) assertTrue(c.messages.get(i).startsWith("mensaje "));
        for (Sim.Peer p : sim.peers.values()) {
            assertEquals(p.name + ": tramas con error interno", 0, p.node.queueStats().frameErrors);
            assertEquals(p.name + ": errores de almacenamiento", 0, p.node.queueStats().storageErrors);
        }
        System.out.printf("simulación %s seed=%d reinicio=%b: aceptados por B=%d, entregados a C=%d, tramas perdidas=%d%n",
                impl, seed, restartRelay, accepted, unique.size(), sim.net.droppedFrames());
    }
}
