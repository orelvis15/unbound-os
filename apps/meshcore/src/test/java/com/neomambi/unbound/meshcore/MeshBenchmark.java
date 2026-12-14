// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore;

import static org.junit.Assert.assertEquals;

import com.neomambi.unbound.meshcore.crypto.X25519KeyPair;
import com.neomambi.unbound.meshcore.envelope.Envelope;
import com.neomambi.unbound.meshcore.envelope.EnvelopeCrypto;
import com.neomambi.unbound.meshcore.neomambi.FragmentPayload;
import com.neomambi.unbound.meshcore.neomambi.FragmentReassembler;
import com.neomambi.unbound.meshcore.neomambi.Fragmenter;
import com.neomambi.unbound.meshcore.neomambi.MessageType;
import com.neomambi.unbound.meshcore.neomambi.NoiseSession;
import com.neomambi.unbound.meshcore.neomambi.Packet;
import com.neomambi.unbound.meshcore.neomambi.PacketCodec;
import com.neomambi.unbound.meshcore.neomambi.PacketSigning;
import com.neomambi.unbound.meshcore.neomambi.PeerId;
import com.neomambi.unbound.meshcore.store.FileStore;
import com.neomambi.unbound.meshcore.store.MemoryStore;
import com.neomambi.unbound.meshcore.testutil.SeededRandom;
import com.neomambi.unbound.meshcore.testutil.TestClock;
import com.neomambi.unbound.meshcore.transport.InMemoryNetwork;
import java.nio.charset.StandardCharsets;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import org.junit.Assume;
import org.junit.Before;
import org.junit.Rule;
import org.junit.Test;
import org.junit.rules.TemporaryFolder;

/**
 * Rendimiento Java frente a Rust en la JVM anfitriona (solo con {@code -PmeshBench}).
 * Las operaciones del núcleo se repiten en Java aquí y en Rust en una sola llamada
 * JNI ({@link NativeBench}), con el mismo azar: la suma de control tiene que coincidir.
 * La operación «nodo» mide la API completa (MeshNode frente a NativeMeshNode), con
 * los cruces JNI por trama incluidos. Se informa la mediana de {@link #ROUNDS} rondas.
 */
public class MeshBenchmark {
    private static final long NOW = 1_800_000_000_000L;
    private static final int WARMUP = 5;
    private static final int ROUNDS = 15;

    @Rule
    public TemporaryFolder tmp = new TemporaryFolder();

    @Before
    public void enabled() {
        Assume.assumeTrue("solo con -PmeshBench", Boolean.getBoolean("unbound.mesh.bench"));
        Impl.assumeNative();
    }

    /** Resultado de una ronda: tiempo y suma de control. */
    private record Round(long nanos, long checksum) {}

    private interface Op {
        Round run(int iterations, Path dir) throws Exception;
    }

    @Test
    public void javaVersusRust() throws Exception {
        List<String> table = new ArrayList<>();
        table.add(String.format("%-46s %12s %12s %8s", "operación (por iteración)", "Java", "Rust", "J/R"));
        table.add(compare("packet: codificar+decodificar firmado 200 B", "packet", 2_000, MeshBenchmark::packet));
        table.add(compare("noise: XX + 1.000 mensajes de 100 B", "noise", 20, MeshBenchmark::noise));
        table.add(compare("envelope: sellar+abrir 1 KiB (Noise_X)", "envelope", 500, MeshBenchmark::envelope));
        table.add(compare("fragment: 64 KiB en 512 B + reensamblar", "fragment", 50, MeshBenchmark::fragment));
        table.add(compare("store: FileStore escribir+leer 4 KiB", "store", 200, MeshBenchmark::store));
        table.add(compare("nodo: A→B mensaje privado + recibo (API)", null, 200, null));
        System.out.println(String.join("\n", table));
    }

    private String compare(String label, String nativeOp, int iterations, Op javaOp) throws Exception {
        Op rustOp;
        if (nativeOp == null) {
            javaOp = (n, dir) -> node(Impl.JAVA, n);
            rustOp = (n, dir) -> node(Impl.RUST, n);
        } else {
            rustOp = (n, dir) -> {
                long t0 = System.nanoTime();
                long sum = NativeBench.run(nativeOp, n, dir.toString());
                return new Round(System.nanoTime() - t0, sum);
            };
        }
        // Rondas alternas Java/Rust: la carga ajena de la máquina afecta a las dos por igual.
        long[] java = new long[ROUNDS];
        long[] rust = new long[ROUNDS];
        long javaSum = 0;
        long rustSum = 0;
        for (int i = 0; i < WARMUP + ROUNDS; i++) {
            Round j = javaOp.run(iterations, tmp.newFolder().toPath());
            Round r = rustOp.run(iterations, tmp.newFolder().toPath());
            if (i > 0) {
                assertEquals(label + ": suma de control Java estable", javaSum, j.checksum);
                assertEquals(label + ": suma de control Rust estable", rustSum, r.checksum);
            }
            javaSum = j.checksum;
            rustSum = r.checksum;
            if (i >= WARMUP) {
                java[i - WARMUP] = j.nanos;
                rust[i - WARMUP] = r.nanos;
            }
        }
        assertEquals(label + ": suma de control", javaSum, rustSum);
        double jm = median(java) / (double) iterations / 1_000;
        double rm = median(rust) / (double) iterations / 1_000;
        return String.format("%-46s %9.1f µs %9.1f µs %7.2fx", label, jm, rm, jm / rm);
    }

    private static long median(long[] times) {
        long[] t = times.clone();
        Arrays.sort(t);
        return t[t.length / 2];
    }

    private static Round packet(int n, Path dir) {
        long t0 = System.nanoTime();
        SeededRandom r = new SeededRandom(1);
        byte[] seed = r.bytes(32);
        PeerId sender = PeerId.fromNoiseKey(X25519KeyPair.generate(r).publicKey());
        Packet p = PacketSigning.sign(Packet.broadcast(MessageType.MESSAGE, sender, r.bytes(200), 7, NOW), seed);
        long acc = 0;
        for (int i = 0; i < n; i++) {
            byte[] wire = PacketCodec.encode(p);
            Packet q = PacketCodec.decode(wire, false);
            acc += wire.length + q.payload().length;
        }
        return new Round(System.nanoTime() - t0, acc);
    }

    private static Round noise(int n, Path dir) throws Exception {
        long t0 = System.nanoTime();
        SeededRandom r = new SeededRandom(1);
        X25519KeyPair a = X25519KeyPair.generate(r);
        X25519KeyPair b = X25519KeyPair.generate(r);
        byte[] msg = r.bytes(100);
        long acc = 0;
        for (int i = 0; i < n; i++) {
            NoiseSession alice = new NoiseSession(a, r);
            NoiseSession bob = new NoiseSession(b, r);
            byte[] m2 = bob.process(alice.initiate()).outgoing;
            byte[] m3 = alice.process(m2).outgoing;
            if (!bob.process(m3).established) throw new AssertionError("handshake");
            for (int k = 0; k < 1000; k++) acc += bob.decrypt(alice.encrypt(msg)).length;
        }
        return new Round(System.nanoTime() - t0, acc);
    }

    private static Round envelope(int n, Path dir) throws Exception {
        long t0 = System.nanoTime();
        SeededRandom r = new SeededRandom(1);
        X25519KeyPair alice = X25519KeyPair.generate(r);
        X25519KeyPair carol = X25519KeyPair.generate(r);
        byte[] id = r.bytes(16);
        byte[] token = r.bytes(16);
        byte[] header = Envelope.header(id, token, NOW + 3_600_000, 4);
        byte[] payload = EnvelopeCrypto.messagePayload(NOW, r.bytes(1024));
        long acc = 0;
        for (int i = 0; i < n; i++) {
            byte[] ct = EnvelopeCrypto.seal(alice, carol.publicKey(), header, payload, r);
            EnvelopeCrypto.Opened o = EnvelopeCrypto.open(carol, new Envelope(id, token, NOW + 3_600_000, 4, 4, ct));
            acc += o.body == null ? 0 : o.body.length;
        }
        return new Round(System.nanoTime() - t0, acc);
    }

    private static Round fragment(int n, Path dir) {
        long t0 = System.nanoTime();
        SeededRandom r = new SeededRandom(1);
        PeerId sender = PeerId.fromNoiseKey(X25519KeyPair.generate(r).publicKey());
        Packet p = Packet.broadcast(MessageType.FILE_TRANSFER, sender, r.bytes(64 * 1024), 7, NOW);
        long acc = 0;
        for (int i = 0; i < n; i++) {
            FragmentReassembler re = new FragmentReassembler();
            FragmentReassembler.Reassembled done = null;
            for (byte[] f : Fragmenter.wireFrames(p, 512, r)) {
                Packet fp = PacketCodec.decode(f, false);
                done = re.accept(fp.sender, FragmentPayload.decode(fp.payload(), false), NOW);
            }
            acc += done.encoded.length;
        }
        return new Round(System.nanoTime() - t0, acc);
    }

    private static Round store(int n, Path dir) throws Exception {
        long t0 = System.nanoTime();
        SeededRandom r = new SeededRandom(1);
        FileStore s = new FileStore(dir);
        byte[] value = r.bytes(4096);
        long acc = 0;
        for (int i = 0; i < n; i++) {
            String key = "b." + (i % 64);
            s.write(key, value);
            byte[] back = s.read(key);
            acc += back == null ? 0 : back.length;
        }
        return new Round(System.nanoTime() - t0, acc);
    }

    /** Dos nodos emparejados y enlazados: cada iteración envía, entrega y confirma un mensaje. */
    private static Round node(Impl impl, int n) throws Exception {
        TestClock clock = new TestClock(NOW);
        InMemoryNetwork net = new InMemoryNetwork(7);
        MeshNodeApi a = impl.open(new MeshConfig().nickname("A"), new MemoryStore(), clock, new SeededRandom(1));
        MeshNodeApi b = impl.open(new MeshConfig().nickname("B"), new MemoryStore(), clock, new SeededRandom(2));
        try {
            long[] received = new long[1];
            b.addListener(new MeshListener() {
                @Override
                public void onMessage(String contactId, String messageId, byte[] body, long sentAt) {
                    received[0] += body.length;
                }
            });
            net.transport("A").start(a);
            net.transport("B").start(b);
            a.addContact(b.getIdentityUrl());
            b.addContact(a.getIdentityUrl());
            net.connect("A", "B");
            net.pump();
            String contact = a.listContacts().get(0).id;
            long acc = 0;
            long t0 = System.nanoTime();
            for (int i = 0; i < n; i++) {
                String id = a.sendLocal(contact, ("mensaje " + i).getBytes(StandardCharsets.UTF_8), 3_600_000);
                net.pump();
                acc += a.getMessageState(id);
            }
            long elapsed = System.nanoTime() - t0;
            return new Round(elapsed, acc * 1_000_000 + received[0]);
        } finally {
            a.close();
            b.close();
        }
    }
}
