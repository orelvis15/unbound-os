// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore;

import static com.neomambi.unbound.meshcore.Impl.JAVA;
import static com.neomambi.unbound.meshcore.Impl.RUST;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

import com.neomambi.unbound.meshcore.store.FileStore;
import com.neomambi.unbound.meshcore.store.MemoryStore;
import com.neomambi.unbound.meshcore.store.PersistentStore;
import com.neomambi.unbound.meshcore.util.Hex;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;
import java.util.Random;
import java.util.function.IntFunction;
import org.junit.Before;
import org.junit.Rule;
import org.junit.Test;
import org.junit.rules.TemporaryFolder;

/**
 * Prueba diferencial aleatoria (con semilla): la misma secuencia de operaciones de la
 * API (emparejar, enviar con argumentos válidos e inválidos, consentimiento, batería,
 * descubrimiento, revocar, cambios de identidad, reinicios, tramas manipuladas,
 * conexiones y paso del tiempo) se aplica a una red solo Java, a una solo Rust y a una
 * mixta en la que los nodos cambian de implementación al reiniciar. Los resultados,
 * excepciones, eventos y tramas tienen que coincidir uno a uno.
 */
public class RandomizedDifferentialTest {
    private static final int SEEDS = 10;
    private static final int STEPS = 300;
    private static final int MAX_NODES = 6;
    private static final String[] NICKS = {
        "Ana", "Luis", "José Ñúñez", " Ana ", "", ProtocolNick.FALLBACK, "😀 emoji", "x".repeat(80), "a&b=c%",
    };
    private static final String MUTATIONS = "0af9%&=+ ñ😀?#";

    @Rule
    public TemporaryFolder tmp = new TemporaryFolder();

    @Before
    public void needsNative() {
        Impl.assumeNative();
    }

    /** Alias para no depender del paquete neomambi en la tabla de apodos. */
    private static final class ProtocolNick {
        static final String FALLBACK = com.neomambi.unbound.meshcore.neomambi.ProtocolConstants.FALLBACK_NICKNAME;
    }

    @Test
    public void sameOperationsGiveSameResultsEventsAndFrames() throws Exception {
        long lines = 0;
        long ops = 0;
        long messages = 0;
        long frames = 0;
        for (long seed = 1; seed <= SEEDS; seed++) {
            final long s = seed;
            List<String> java = run(seed, i -> JAVA);
            List<String> rust = run(seed, i -> RUST);
            List<String> mixed = run(seed, i -> ((s + i) % 2 == 0) ? JAVA : RUST);
            String d = Transcripts.firstDifference(java, rust);
            assertNull("semilla " + seed + ", Java frente a Rust: " + d, d);
            d = Transcripts.firstDifference(java, mixed);
            assertNull("semilla " + seed + ", Java frente a red mixta: " + d, d);
            lines += java.size();
            ops += java.stream().filter(l -> l.startsWith("op ")).count();
            messages += java.stream().filter(l -> l.contains(" message ")).count();
            frames += java.stream().filter(l -> l.contains(" < ")).count();
        }
        // La mezcla de operaciones tiene que producir tráfico y entregas reales.
        assertTrue("entregas: " + messages, messages >= SEEDS);
        assertTrue("tramas: " + frames, frames >= 100L * SEEDS);
        System.out.printf("diferencial aleatoria: %d semillas, %d operaciones, %d entregas, %d tramas, %d líneas"
                + " idénticas en 3 redes (Java, Rust, mixta)%n", SEEDS, ops, messages, frames, lines);
    }

    private List<String> run(long seed, IntFunction<Impl> implFor) throws Exception {
        Random r = new Random(seed);
        Sim sim = new Sim(seed);
        List<String> log = sim.transcript;
        List<Sim.Peer> nodes = new ArrayList<>();
        List<String> sent = new ArrayList<>();
        try {
            int n = 3 + r.nextInt(2);
            for (int i = 0; i < n; i++) nodes.add(addNode(sim, r, "N" + i, implFor.apply(i)));
            // Arranque con tráfico: parejas, consentimientos y enlaces al azar.
            for (Sim.Peer a : nodes) {
                for (Sim.Peer b : nodes) {
                    if (a == b || a.name.compareTo(b.name) > 0) continue;
                    if (r.nextInt(10) < 6) log.add("setup pair " + a.name + " " + b.name + " " + a.node.addContact(
                            b.node.getIdentityUrl()) + " " + b.node.addContact(a.node.getIdentityUrl()));
                    if (r.nextInt(10) < 4) sim.connect(a, b);
                }
                if (r.nextBoolean()) a.consent(r.nextInt(4) * 1_000_000L);
            }
            for (int step = 0; step < STEPS; step++) {
                int pi = r.nextInt(nodes.size());
                Sim.Peer p = nodes.get(pi);
                Sim.Peer q = nodes.get(r.nextInt(nodes.size()));
                String desc;
                try {
                    desc = apply(sim, r, nodes, sent, p, q, implFor.apply(pi + step + 1));
                } catch (MeshException e) {
                    desc = "MeshException " + e.reason + " " + e.getMessage();
                } catch (RuntimeException e) {
                    desc = e.getClass().getName() + " " + e.getMessage();
                }
                log.add("op " + step + " " + p.name + " " + desc);
            }
            for (Sim.Peer p : nodes) {
                log.add("final " + p.name + " " + p.node.queueStatsJson() + " " + p.node.listContactsJson());
                MeshNode.QueueStats qs = p.node.queueStats();
                log.add("final " + p.name + " seen=" + qs.seenIds + " frameErrors=" + qs.frameErrors
                        + " storageErrors=" + qs.storageErrors + " discovery=" + p.node.isDiscoveryActive());
                StringBuilder states = new StringBuilder();
                for (String id : sent) states.append(p.node.getMessageState(id));
                log.add("final " + p.name + " states " + states);
            }
            return new ArrayList<>(log);
        } finally {
            sim.close();
        }
    }

    private Sim.Peer addNode(Sim sim, Random r, String name, Impl impl) throws Exception {
        MeshConfig cfg = new MeshConfig().nickname(NICKS[r.nextInt(NICKS.length)]);
        if (r.nextInt(6) == 0) cfg.unboundExtensions(false);
        if (r.nextInt(4) == 0) cfg.liveNoiseDelivery(false);
        if (r.nextInt(3) == 0) cfg.maxHops(1 + r.nextInt(4));
        if (r.nextInt(4) == 0) cfg.profileQueueBytes(40_000 + r.nextInt(100_000));
        if (r.nextInt(4) == 0) cfg.neighbourQueueBytes(20_000 + r.nextInt(50_000));
        if (r.nextInt(5) == 0) cfg.relayOnLowBattery(true);
        PersistentStore store = r.nextBoolean() ? new MemoryStore() : new FileStore(tmp.newFolder().toPath());
        return sim.add(name, cfg, store, impl);
    }

    private static String pickContact(Random r, Sim.Peer p) {
        List<Contact> cs = p.node.listContacts();
        if (cs.isEmpty() || r.nextInt(12) == 0) return r.nextBoolean() ? Hex.encode(new byte[16]) : "no-existe";
        return cs.get(r.nextInt(cs.size())).id;
    }

    private static String mutate(Random r, String url) {
        int[] cps = url.codePoints().toArray();
        StringBuilder sb = new StringBuilder();
        int at = r.nextInt(cps.length);
        int kind = r.nextInt(4);
        int[] muts = MUTATIONS.codePoints().toArray();
        for (int i = 0; i < cps.length; i++) {
            if (i == at) {
                if (kind == 0) continue; // borrar
                if (kind == 1) break; // truncar
                if (kind == 2) {
                    sb.appendCodePoint(muts[r.nextInt(muts.length)]);
                    continue;
                }
                sb.appendCodePoint(muts[r.nextInt(muts.length)]); // insertar
            }
            sb.appendCodePoint(cps[i]);
        }
        return sb.toString();
    }

    private static byte[] body(Random r) {
        int kind = r.nextInt(10);
        int len = kind == 0 ? r.nextInt(20_000) : kind < 3 ? r.nextInt(2_000) : r.nextInt(300);
        if (r.nextBoolean()) {
            StringBuilder sb = new StringBuilder();
            while (sb.length() < len) sb.append(r.nextInt(5) == 0 ? "ñ€😀 " : "texto ");
            return sb.substring(0, Math.min(len, sb.length())).getBytes(StandardCharsets.UTF_8);
        }
        byte[] b = new byte[len];
        r.nextBytes(b);
        return b;
    }

    private static long ttl(Random r) {
        switch (r.nextInt(14)) {
            case 0: return 0;
            case 1: return -1;
            case 2: return 24 * Sim.HOUR + 1;
            case 3: return 24 * Sim.HOUR;
            default: return 60_000L + r.nextInt(12) * Sim.HOUR / 2;
        }
    }

    private String apply(Sim sim, Random r, List<Sim.Peer> nodes, List<String> sent, Sim.Peer p, Sim.Peer q,
                         Impl restartImpl) throws Exception {
        long now = sim.clock.nowMillis();
        switch (r.nextInt(26)) {
            case 0:
            case 1:
                return "pair " + q.name + " " + p.node.addContact(q.node.getIdentityUrl()) + " "
                        + q.node.addContact(p.node.getIdentityUrl());
            case 2:
                return "addAsNew " + q.name + " " + p.node.addContactAsNew(q.node.getIdentityUrl());
            case 3: {
                String url = mutate(r, q.node.getIdentityUrl());
                return "addMutated " + url + " " + p.node.addContact(url);
            }
            case 4:
                if (p == q) return "noop";
                sim.connect(p, q);
                return "connect " + q.name;
            case 5:
                sim.disconnect(p, q);
                return "disconnect " + q.name;
            case 6:
                sim.net.isolate(p.name);
                sim.net.pump();
                return "isolate";
            case 7:
            case 8:
            case 9:
            case 10: {
                byte[] b = r.nextInt(40) == 0 ? null : body(r);
                String id = p.node.sendLocal(pickContact(r, p), b, ttl(r));
                sent.add(id);
                sim.net.pump();
                return "send " + id;
            }
            case 11:
                p.node.allowRelay(r.nextInt(5) != 0, r.nextInt(5) * 300_000L - (r.nextInt(8) == 0 ? 1 : 0),
                        now + (r.nextInt(48) - 2) * Sim.HOUR / 2);
                return "allowRelay " + p.node.queueStatsJson();
            case 12:
                p.node.setBatteryLevel(r.nextInt(102) - 1, r.nextBoolean());
                return "battery " + p.node.queueStatsJson();
            case 13:
                p.node.setDiscoveryEnabled(r.nextInt(3) != 0, now + r.nextInt(3) * Sim.HOUR - Sim.HOUR / 2);
                sim.net.pump();
                return "discovery " + p.node.isDiscoveryActive();
            case 14:
                return "revoke " + p.node.revokePeer(pickContact(r, p));
            case 15:
                return "confirm " + p.node.confirmIdentityChange(pickContact(r, p));
            case 16:
                if (r.nextInt(4) == 0) {
                    p.node.purgeQueue();
                    return "purge " + p.node.queueStatsJson();
                }
                p.node.tick();
                sim.net.pump();
                return "tick";
            case 17: {
                String id = sent.isEmpty() || r.nextInt(6) == 0 ? "ff".repeat(16) : sent.get(r.nextInt(sent.size()));
                return "state " + id + " " + p.node.getMessageState(id);
            }
            case 18:
                p.restartAs(restartImpl);
                return "restart " + p.node.queueStatsJson();
            case 19:
            case 20:
                sim.run(500 + r.nextInt(30) * 1_000L, 500);
                return "run";
            case 21:
                return "stats " + p.node.queueStatsJson() + " " + p.node.listContactsJson() + " "
                        + p.node.isDiscoveryActive() + " " + p.node.fingerprint() + " " + p.node.peerIdHex();
            case 22:
                p.node.shutdown();
                sim.net.pump();
                return "shutdown";
            case 23: {
                if (nodes.size() >= MAX_NODES) return "full";
                // Reinstalación: identidad nueva con la configuración (y el apodo) de p.
                String name = "N" + nodes.size();
                nodes.add(sim.add(name, p.cfg, new MemoryStore(), restartImpl));
                return "reinstall " + name;
            }
            case 24:
                return "contacts " + p.node.listContacts().size();
            default:
                return "inject " + inject(sim, r, p);
        }
    }

    /** Trama ya vista por p, manipulada o repetida, o bytes al azar, por un enlace real o desconocido. */
    private static String inject(Sim sim, Random r, Sim.Peer p) {
        List<String> seen = new ArrayList<>();
        String prefix = p.name + " < ";
        for (String l : sim.transcript) if (l.startsWith(prefix)) seen.add(l.substring(prefix.length()));
        String link = "fantasma";
        byte[] frame;
        if (seen.isEmpty() || r.nextInt(5) == 0) {
            frame = new byte[r.nextInt(600)];
            r.nextBytes(frame);
        } else {
            String l = seen.get(r.nextInt(seen.size()));
            int sp = l.indexOf(' ');
            link = l.substring(0, sp);
            frame = Hex.decode(l.substring(sp + 1));
            int flips = r.nextInt(3);
            for (int k = 0; k < flips && frame.length > 0; k++) frame[r.nextInt(frame.length)] ^= (byte) (1 << r.nextInt(8));
        }
        if (r.nextInt(30) == 0) frame = null;
        p.node.onFrame(link, frame);
        sim.net.pump();
        return link + " " + (frame == null ? "null" : frame.length) + " " + p.node.queueStatsJson();
    }
}
