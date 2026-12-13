// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore.transport;

import java.util.ArrayDeque;
import java.util.HashMap;
import java.util.HashSet;
import java.util.Map;
import java.util.Random;
import java.util.Set;

/**
 * Red en memoria determinista para pruebas y simulación: cada nodo es un
 * {@link Transport}; {@link #connect} crea un enlace bidireccional y {@link #pump}
 * entrega las tramas en orden FIFO. Puede perder o duplicar tramas con una semilla fija.
 * Solo laboratorio: nunca usar en producción.
 */
public final class InMemoryNetwork {
    private final Map<String, Node> nodes = new HashMap<>();
    private final ArrayDeque<Runnable> queue = new ArrayDeque<>();
    private final Random rnd;
    private double dropRate;
    private double duplicateRate;
    private long delivered;
    private long dropped;

    public InMemoryNetwork(long seed) {
        this.rnd = new Random(seed);
    }

    public InMemoryNetwork withLoss(double dropRate, double duplicateRate) {
        this.dropRate = dropRate;
        this.duplicateRate = duplicateRate;
        return this;
    }

    /** Transporte del nodo {@code name}. */
    public Transport transport(String name) {
        return nodes.computeIfAbsent(name, Node::new);
    }

    public void connect(String a, String b) {
        Node na = node(a);
        Node nb = node(b);
        if (na.peers.contains(b)) return;
        na.peers.add(b);
        nb.peers.add(a);
        queue.add(() -> na.up(b));
        queue.add(() -> nb.up(a));
    }

    public void disconnect(String a, String b) {
        Node na = node(a);
        Node nb = node(b);
        if (!na.peers.remove(b)) return;
        nb.peers.remove(a);
        queue.add(() -> na.down(b));
        queue.add(() -> nb.down(a));
    }

    /** Desconecta un nodo de todos sus vecinos (apagado). */
    public void isolate(String a) {
        for (String p : new HashSet<>(node(a).peers)) disconnect(a, p);
    }

    public boolean isConnected(String a, String b) {
        return node(a).peers.contains(b);
    }

    /** Entrega eventos hasta vaciar la cola (con tope de seguridad). */
    public int pump() {
        int n = 0;
        while (!queue.isEmpty() && n < 1_000_000) {
            queue.poll().run();
            n++;
        }
        return n;
    }

    public long deliveredFrames() {
        return delivered;
    }

    public long droppedFrames() {
        return dropped;
    }

    private Node node(String name) {
        Node n = nodes.get(name);
        if (n == null) throw new IllegalArgumentException("nodo desconocido " + name);
        return n;
    }

    private final class Node implements Transport {
        final String name;
        final Set<String> peers = new HashSet<>();
        TransportListener listener;

        Node(String name) {
            this.name = name;
        }

        @Override
        public void start(TransportListener l) {
            this.listener = l;
            for (String p : peers) queue.add(() -> up(p));
        }

        @Override
        public void stop() {
            this.listener = null;
        }

        void up(String peer) {
            if (listener == null || !peers.contains(peer)) return;
            listener.onLinkUp(new MemLink(name, peer));
        }

        void down(String peer) {
            if (listener != null) listener.onLinkDown(peer);
        }

        void receive(String from, byte[] frame) {
            if (listener == null || !peers.contains(from)) return;
            delivered++;
            listener.onFrame(from, frame);
        }
    }

    private final class MemLink implements Link {
        final String from;
        final String to;

        MemLink(String from, String to) {
            this.from = from;
            this.to = to;
        }

        @Override
        public String id() {
            return to;
        }

        @Override
        public int maxFrameSize() {
            return 509;
        }

        @Override
        public boolean send(byte[] frame) {
            Node src = nodes.get(from);
            if (src == null || !src.peers.contains(to)) return false;
            byte[] copy = frame.clone();
            if (dropRate > 0 && rnd.nextDouble() < dropRate) {
                dropped++;
                return true;
            }
            Node dst = nodes.get(to);
            queue.add(() -> dst.receive(from, copy));
            if (duplicateRate > 0 && rnd.nextDouble() < duplicateRate) queue.add(() -> dst.receive(from, copy));
            return true;
        }
    }
}
