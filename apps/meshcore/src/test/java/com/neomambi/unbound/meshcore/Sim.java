// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore;

import com.neomambi.unbound.meshcore.store.MemoryStore;
import com.neomambi.unbound.meshcore.store.PersistentStore;
import com.neomambi.unbound.meshcore.testutil.SeededRandom;
import com.neomambi.unbound.meshcore.testutil.TestClock;
import com.neomambi.unbound.meshcore.transport.InMemoryNetwork;
import com.neomambi.unbound.meshcore.transport.Link;
import com.neomambi.unbound.meshcore.transport.TransportListener;
import com.neomambi.unbound.meshcore.util.Hex;
import java.io.IOException;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * Banco de pruebas: varios nodos sobre una red en memoria con reloj manual. Cada nodo
 * es Java o Rust ({@link Impl}); la transcripción reúne lo que la red entrega y los
 * eventos de los oyentes, para comparar implementaciones.
 */
final class Sim {
    static final long START = 1_800_000_000_000L;
    static final long HOUR = 3_600_000L;

    final TestClock clock = new TestClock(START);
    final InMemoryNetwork net;
    final Map<String, Peer> peers = new LinkedHashMap<>();
    /** Implementación de los nodos que no indican otra. */
    final Impl impl;
    /** Tramas entregadas, enlaces y eventos, en orden. */
    final List<String> transcript = new ArrayList<>();
    private long seed;
    private int linkNumber;

    Sim(long seed) {
        this(seed, Impl.JAVA);
    }

    Sim(long seed, Impl impl) {
        this.seed = seed * 1000;
        this.net = new InMemoryNetwork(seed);
        this.impl = impl;
        Transcripts.register(this);
    }

    /** Identificador determinista para enlaces de laboratorio. */
    int nextLinkNumber() {
        return ++linkNumber;
    }

    /** Un nodo con su almacén; sobrevive a reinicios del nodo. */
    final class Peer implements MeshListener {
        final String name;
        final MeshConfig cfg;
        final PersistentStore store;
        /** Implementación actual; puede cambiar al reiniciar ({@link #restartAs}). */
        Impl impl;
        MeshNodeApi node;
        final List<String> messages = new ArrayList<>();
        final List<String> messageIds = new ArrayList<>();
        final List<String> identityChanges = new ArrayList<>();
        final List<String> publicMessages = new ArrayList<>();
        final Map<String, List<Integer>> states = new LinkedHashMap<>();

        Peer(String name, MeshConfig cfg, PersistentStore store, Impl impl) {
            this.name = name;
            this.cfg = cfg;
            this.store = store;
            this.impl = impl;
        }

        @Override
        public void onMessage(String contactId, String messageId, byte[] body, long sentAt) {
            messages.add(new String(body, java.nio.charset.StandardCharsets.UTF_8));
            messageIds.add(messageId);
            transcript.add(name + " message " + contactId + " " + messageId + " " + sentAt + " " + Hex.encode(body));
        }

        @Override
        public void onMessageState(String messageId, int state) {
            states.computeIfAbsent(messageId, k -> new ArrayList<>()).add(state);
            transcript.add(name + " state " + messageId + " " + state);
        }

        @Override
        public void onIdentityChanged(String contactId) {
            identityChanges.add(contactId);
            transcript.add(name + " identity-changed " + contactId);
        }

        @Override
        public void onPublicMessage(String peerIdHex, String nickname, String text) {
            publicMessages.add(text);
            transcript.add(name + " public " + peerIdHex + " " + nickname + " " + text);
        }

        void boot() throws IOException {
            node = impl.open(cfg, store, clock, new SeededRandom(++seed));
            node.addListener(this);
            net.transport(name).start(new Tap(this));
        }

        /** Apagado brusco y arranque desde el almacén persistente. */
        void restart() throws IOException {
            restartAs(impl);
        }

        /** Reinicio que arranca con otra implementación sobre el mismo almacén (migración). */
        void restartAs(Impl next) throws IOException {
            net.isolate(name);
            net.pump();
            net.transport(name).stop();
            node.close();
            impl = next;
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

    /** Anota lo que la red entrega y lo pasa al nodo actual del par (sobrevive a reinicios). */
    private final class Tap implements TransportListener {
        private final Peer peer;

        Tap(Peer peer) {
            this.peer = peer;
        }

        @Override
        public void onLinkUp(Link link) {
            transcript.add(peer.name + " up " + link.id());
            peer.node.onLinkUp(link);
        }

        @Override
        public void onLinkDown(String linkId) {
            transcript.add(peer.name + " down " + linkId);
            peer.node.onLinkDown(linkId);
        }

        @Override
        public void onFrame(String linkId, byte[] frame) {
            transcript.add(peer.name + " < " + linkId + " " + Hex.encode(frame));
            peer.node.onFrame(linkId, frame);
        }
    }

    Peer add(String name) throws IOException {
        return add(name, new MeshConfig(), new MemoryStore());
    }

    Peer add(String name, MeshConfig cfg, PersistentStore store) throws IOException {
        return add(name, cfg, store, impl);
    }

    Peer add(String name, MeshConfig cfg, PersistentStore store, Impl nodeImpl) throws IOException {
        Peer p = new Peer(name, cfg, store, nodeImpl);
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

    /** Cierra los nodos nativos (los Java no tienen nada que liberar). */
    void close() {
        for (Peer p : peers.values()) p.node.close();
    }
}
