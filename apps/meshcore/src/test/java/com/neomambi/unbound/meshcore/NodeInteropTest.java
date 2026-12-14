// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore;

import static com.neomambi.unbound.meshcore.testutil.V.hex;
import static com.neomambi.unbound.meshcore.testutil.V.list;
import static com.neomambi.unbound.meshcore.testutil.V.map;
import static com.neomambi.unbound.meshcore.testutil.V.obj;
import static com.neomambi.unbound.meshcore.testutil.V.str;
import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertNotEquals;
import static org.junit.Assert.assertTrue;

import com.neomambi.unbound.meshcore.neomambi.MessageType;
import com.neomambi.unbound.meshcore.neomambi.Packet;
import com.neomambi.unbound.meshcore.neomambi.PacketCodec;
import com.neomambi.unbound.meshcore.store.FileStore;
import com.neomambi.unbound.meshcore.store.MemoryStore;
import com.neomambi.unbound.meshcore.testutil.MiniJson;
import com.neomambi.unbound.meshcore.testutil.SeededRandom;
import com.neomambi.unbound.meshcore.testutil.TestClock;
import com.neomambi.unbound.meshcore.transport.Link;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import org.junit.Rule;
import org.junit.Test;
import org.junit.rules.TemporaryFolder;
import org.junit.runner.RunWith;
import org.junit.runners.Parameterized;
import org.junit.runners.Parameterized.Parameter;
import org.junit.runners.Parameterized.Parameters;

/** Un MeshNode Java recibe tráfico real de un MeshService Kotlin (transcripción de VECTORS.md). */
@RunWith(Parameterized.class)
public class NodeInteropTest {
    @Parameters(name = "{0}")
    public static List<Object[]> impls() {
        return Impl.parameters();
    }

    /** Implementación del nodo que recibe el tráfico: Java o Rust. */
    @Parameter
    public Impl impl;

    @Rule
    public TemporaryFolder tmp = new TemporaryFolder();

    private static final class Capture implements Link {
        final String id;
        final List<byte[]> sent = new ArrayList<>();

        Capture(String id) {
            this.id = id;
        }

        @Override
        public String id() {
            return id;
        }

        @Override
        public int maxFrameSize() {
            return 509;
        }

        @Override
        public boolean send(byte[] frame) {
            sent.add(frame.clone());
            return true;
        }
    }

    @Test
    public void javaNodeAcceptsAndRelaysKotlinTrafficByteForByte() throws Exception {
        Map<String, Object> root = MiniJson.resource("/vectors/neomambi-v2.json");
        Map<String, Object> alice = map(list(root, "identities").get(0));
        assertEquals("alice", str(alice, "name"));
        List<Object> frames = list(obj(root, "meshservice_transcript"), "frames");
        byte[] announce = hex(map(frames.get(0)), "wire");
        byte[] message = hex(map(frames.get(4)), "wire");
        byte[] relayedByKotlinBob = hex(map(frames.get(5)), "wire");
        Packet msg = PacketCodec.decode(message, false);
        assertEquals(MessageType.MESSAGE, msg.type);

        TestClock clock = new TestClock(msg.timestamp + 1_000);
        MeshNodeApi carol = impl.open(new MeshConfig(), new MemoryStore(), clock, new SeededRandom(5));
        List<String> publics = new ArrayList<>();
        carol.addListener(new MeshListener() {
            @Override
            public void onPublicMessage(String peerIdHex, String nickname, String text) {
                publics.add(nickname + ": " + text);
            }
        });
        assertEquals(MeshNode.ADD_OK, carol.addContact(str(alice, "contact_url")));
        Capture fromAlice = new Capture("L1");
        Capture other = new Capture("L2");
        carol.onLinkUp(fromAlice);
        carol.onLinkUp(other);
        other.sent.clear();

        carol.onFrame("L1", announce);
        assertTrue(carol.listContactsJson(), carol.listContactsJson().contains("\"present\":true"));
        assertEquals("sin consentimiento no se reenvía nada", 0, other.sent.size());

        carol.allowRelay(true, 1 << 20, clock.nowMillis() + Sim.HOUR);
        carol.onFrame("L1", message);
        assertEquals(1, publics.size());
        assertTrue(publics.get(0), publics.get(0).startsWith(str(alice, "nickname") + ": "));
        assertEquals(1, other.sent.size());
        assertArrayEquals("el reenvío Java es idéntico al de Kotlin", relayedByKotlinBob, other.sent.get(0));
        assertEquals("nunca de vuelta por el enlace de llegada", 0, fromAlice.sent.size());

        carol.onFrame("L1", message);
        assertEquals("duplicado descartado", 1, publics.size());

        // Fuera de la ventana temporal (−120 s): descartado.
        TestClock late = new TestClock(msg.timestamp + 121_000);
        MeshNodeApi dave = impl.open(new MeshConfig(), new MemoryStore(), late, new SeededRandom(6));
        List<String> davePublics = new ArrayList<>();
        dave.addListener(new MeshListener() {
            @Override
            public void onPublicMessage(String peerIdHex, String nickname, String text) {
                davePublics.add(text);
            }
        });
        dave.onFrame("L1", message);
        assertEquals(0, davePublics.size());
    }

    @Test
    public void mutatedFramesNeverCrashTheNode() throws Exception {
        Map<String, Object> root = MiniJson.resource("/vectors/neomambi-v2.json");
        List<byte[]> seeds = new ArrayList<>();
        for (Object o : list(obj(root, "meshservice_transcript"), "frames")) seeds.add(hex(map(o), "wire"));
        // Tramas 0x30 reales de dos nodos Unbound.
        Sim sim = new Sim(30, impl);
        Sim.Peer a = sim.add("A");
        Sim.Peer c = sim.add("C");
        Sim.pair(a, c);
        a.send(c, "semilla", Sim.HOUR);
        MeshScenarioTest.Raw raw = MeshScenarioTest.Raw.attach(a.node, sim);
        a.node.tick();
        seeds.addAll(raw.sent);

        Map<String, Object> alice = map(list(root, "identities").get(0));
        TestClock clock = new TestClock(PacketCodec.decode(seeds.get(0), false).timestamp);
        MeshNodeApi victim = impl.open(new MeshConfig(), new MemoryStore(), clock, new SeededRandom(8));
        victim.addContact(str(alice, "contact_url"));
        victim.allowRelay(true, 1 << 20, clock.nowMillis() + Sim.HOUR);
        victim.onLinkUp(new Capture("F"));
        SeededRandom r = new SeededRandom(99);
        java.util.Random pick = new java.util.Random(4);
        for (int i = 0; i < 8_000; i++) {
            byte[] f = seeds.get(pick.nextInt(seeds.size())).clone();
            int flips = 1 + pick.nextInt(4);
            for (int k = 0; k < flips; k++) f[pick.nextInt(f.length)] ^= (byte) (1 << pick.nextInt(8));
            if (pick.nextInt(10) == 0) f = java.util.Arrays.copyOf(f, pick.nextInt(f.length + 1));
            if (pick.nextInt(50) == 0) f = r.bytes(pick.nextInt(600));
            victim.onFrame("F", f);
            if (i % 1000 == 0) victim.tick();
        }
        assertEquals("excepciones inesperadas con tramas manipuladas", 0, victim.queueStats().frameErrors);
    }

    @Test
    public void identityContactsAndStatesSurviveRestart() throws Exception {
        Path dir = tmp.newFolder("A").toPath();
        TestClock clock = new TestClock(Sim.START);
        MeshNodeApi a = impl.open(new MeshConfig(), new FileStore(dir), clock, new SeededRandom(1));
        MeshNodeApi c = impl.open(new MeshConfig(), new MemoryStore(), clock, new SeededRandom(2));
        assertEquals(MeshNode.ADD_OK, a.addContact(c.getIdentityUrl()));
        String url = a.getIdentityUrl();
        String cid = a.listContacts().get(0).id;
        String id = a.sendLocal(cid, "persistente".getBytes(), Sim.HOUR);

        MeshNodeApi again = impl.open(new MeshConfig(), new FileStore(dir), clock, new SeededRandom(3));
        assertEquals(url, again.getIdentityUrl());
        assertEquals(cid, again.listContacts().get(0).id);
        assertEquals(MessageState.QUEUED, again.getMessageState(id));
        assertEquals(1, again.queueStats().ownItems);
        assertNotEquals(id, again.sendLocal(cid, "otro".getBytes(), Sim.HOUR));
    }
}
