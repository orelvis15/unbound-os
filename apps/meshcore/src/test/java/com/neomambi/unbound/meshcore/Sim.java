// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore;

import com.neomambi.unbound.meshcore.store.MemoryStore;
import com.neomambi.unbound.meshcore.store.PersistentStore;
import com.neomambi.unbound.meshcore.testutil.SeededRandom;
import com.neomambi.unbound.meshcore.testutil.TestClock;
import com.neomambi.unbound.meshcore.transport.InMemoryNetwork;
import java.io.IOException;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/** Banco de pruebas: varios MeshNode sobre una red en memoria con reloj manual. */
final class Sim {
    static final long START = 1_800_000_000_000L;
    static final long HOUR = 3_600_000L;

    final TestClock clock = new TestClock(START);
    final InMemoryNetwork net;
    final Map<String, Peer> peers = new LinkedHashMap<>();
    private long seed;

    Sim(long seed) {
        this.seed = seed * 1000;
        this.net = new InMemoryNetwork(seed);
    }

    /** Un nodo con su almacén; sobrevive a reinicios del MeshNode. */
    final class Peer implements MeshListener {
        final String name;
        final MeshConfig cfg;
        final PersistentStore store;
        MeshNode node;
        final List<String> messages = new ArrayList<>();
        final List<String> messageIds = new ArrayList<>();
        final List<String> identityChanges = new ArrayList<>();
        final List<String> publicMessages = new ArrayList<>();
        final Map<String, List<Integer>> states = new LinkedHashMap<>();

        Peer(String name, MeshConfig cfg, PersistentStore store) {
            this.name = name;
            this.cfg = cfg;
            this.store = store;
        }

        @Override
        public void onMessage(String contactId, String messageId, byte[] body, long sentAt) {
            messages.add(new String(body, java.nio.charset.StandardCharsets.UTF_8));
            messageIds.add(messageId);
        }

        @Override
        public void onMessageState(String messageId, int state) {
            states.computeIfAbsent(messageId, k -> new ArrayList<>()).add(state);
        }

        @Override
        public void onIdentityChanged(String contactId) {
            identityChanges.add(contactId);
        }

        @Override
        public void onPublicMessage(String peerIdHex, String nickname, String text) {
            publicMessages.add(text);
        }

        void boot() throws IOException {
            node = new MeshNode(cfg, store, clock, new SeededRandom(++seed));
            node.addListener(this);
            net.transport(name).start(node);
        }

        /** Apagado brusco y arranque desde el almacén persistente. */
        void restart() throws IOException {
            net.isolate(name);
            net.pump();
            net.transport(name).stop();
            boot();
        }

        String contactIdOf(Peer other) {
            for (Contact c : node.listContacts()) {
                if (c.peerId().hex().equals(other.node.peerIdHex())) return c.id;
            }
            for (Contact c : node.listContacts()) {
                if (c.status == Contact.IDENTITY_CHANGED) return c.id;
            }
            throw new AssertionError(name + " no tiene a " + other.name);
        }

        String send(Peer to, String text, long ttl) throws MeshException {
            return node.sendLocal(contactIdOf(to), text.getBytes(java.nio.charset.StandardCharsets.UTF_8), ttl);
        }

        void consent(long quota) {
            node.allowRelay(true, quota, clock.nowMillis() + 23 * HOUR);
        }

        int state(String id) {
            return node.getMessageState(id);
        }
    }

    Peer add(String name) throws IOException {
        return add(name, new MeshConfig(), new MemoryStore());
    }

    Peer add(String name, MeshConfig cfg, PersistentStore store) throws IOException {
        Peer p = new Peer(name, cfg, store);
        p.boot();
        peers.put(name, p);
        return p;
    }

    /** Emparejamiento mutuo por QR. */
    static void pair(Peer a, Peer b) {
        if (a.node.addContact(b.node.getIdentityUrl()) != MeshNode.ADD_OK) throw new AssertionError("pair " + a.name);
        if (b.node.addContact(a.node.getIdentityUrl()) != MeshNode.ADD_OK) throw new AssertionError("pair " + b.name);
    }

    void connect(Peer a, Peer b) {
        net.connect(a.name, b.name);
        net.pump();
    }

    void disconnect(Peer a, Peer b) {
        net.disconnect(a.name, b.name);
        net.pump();
    }

    /** Avanza el reloj en pasos, con tick en todos los nodos y entrega de tramas. */
    void run(long millis, long step) {
        for (long t = 0; t < millis; t += step) {
            clock.advance(step);
            for (Peer p : peers.values()) p.node.tick();
            net.pump();
        }
    }

    void settle() {
        net.pump();
        run(30_000, 1_000);
    }
}
