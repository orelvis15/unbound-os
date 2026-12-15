// SPDX-License-Identifier: GPL-3.0-or-later
package com.neomambi.unbound.mesh;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

import com.neomambi.unbound.meshcore.MessageHistory;
import com.neomambi.unbound.meshcore.NativeMessageLog;
import java.io.File;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.List;
import java.util.Random;
import java.util.TreeMap;
import java.util.stream.Stream;
import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;
import org.junit.After;
import org.junit.Assume;
import org.junit.Before;
import org.junit.Test;

/**
 * El historial en Rust ({@link NativeMessageLog}) frente a {@link MessageLog}
 * (el oráculo): las mismas operaciones al azar en dos directorios, comparando
 * después de cada una el historial de cada contacto, los ficheros del disco y
 * lo que lee cada implementación de lo que escribió la otra (una
 * actualización o una vuelta atrás no pierden nada).
 *
 * <p>Se compara el JSON ya leído: el {@code org.json} de la JVM escapa algunos
 * caracteres de otra forma que el de Android, al que imita Rust.
 */
public class MessageHistoryDifferentialTest {

    private static final String[] CONTACTS = {"0a1b2c", "FFEE01", "00", "zz", "../x", "", "a".repeat(129)};
    private static final String[] TEXTS = {
        "hola", "", "¿qué tal?", "\"comillas\" y \\barra\\ y /", "línea\nnueva\tcon\rtodo", "\u0001\u001f\u007f",
        "  ", "😀 👍🏽", "</script>", "{\"json\":[1,2]}",
    };
    private static final long[] TIMES = {0, 1, -1, 1_734_000_000_000L, Long.MAX_VALUE, Long.MIN_VALUE};

    private Path root;

    @Before
    public void setUp() throws IOException {
        String lib = System.getProperty("unbound.mesh.native");
        Assume.assumeTrue("sin biblioteca nativa (-PskipMeshNative)", lib != null && !lib.isEmpty());
        root = Files.createTempDirectory("unbound-history");
    }

    @After
    public void tearDown() throws IOException {
        if (root != null) {
            try (Stream<Path> s = Files.walk(root)) {
                s.sorted(Comparator.reverseOrder()).forEach(p -> p.toFile().delete());
            }
        }
    }

    /** Historial leído: id, out, text, at, state de cada mensaje, en orden. */
    private static List<String> parsed(String json) {
        try {
            JSONArray a = new JSONArray(json);
            List<String> out = new ArrayList<>();
            for (int i = 0; i < a.length(); i++) {
                JSONObject o = a.getJSONObject(i);
                out.add(o.getString("id") + "|" + o.getBoolean("out") + "|" + o.getString("text") + "|"
                        + o.getLong("at") + "|" + o.optInt("state"));
            }
            return out;
        } catch (JSONException e) {
            throw new AssertionError("JSON ilegible: " + json, e);
        }
    }

    /** Ficheros del directorio con su contenido leído. */
    private static TreeMap<String, List<String>> disk(File dir) throws IOException {
        TreeMap<String, List<String>> out = new TreeMap<>();
        File[] files = dir.listFiles();
        if (files != null) {
            for (File f : files) {
                out.put(f.getName(), f.getName().endsWith(".json")
                        ? parsed(new String(Files.readAllBytes(f.toPath()), StandardCharsets.UTF_8))
                        : List.of());
            }
        }
        return out;
    }

    private static void sameHistory(String at, MessageHistory java, MessageHistory rust) {
        for (String c : CONTACTS) {
            assertEquals(at + " contacto " + c, parsed(java.json(c)), parsed(rust.json(c)));
        }
        assertEquals(at + " null", parsed(java.json(null)), parsed(rust.json(null)));
    }

    @Test
    public void randomOperationSequences() throws IOException {
        Random r = new Random(0x415702);
        for (int run = 0; run < 60; run++) {
            File jd = root.resolve("java-" + run).toFile();
            File nd = root.resolve("rust-" + run).toFile();
            MessageHistory java = new MessageLog(jd);
            MessageHistory rust = new NativeMessageLog(nd);
            List<String> sent = new ArrayList<>();
            for (int step = 0; step < 120; step++) {
                String c = CONTACTS[r.nextInt(CONTACTS.length)];
                String id = "m" + r.nextInt(40);
                byte[] body = TEXTS[r.nextInt(TEXTS.length)].getBytes(StandardCharsets.UTF_8);
                long t = r.nextInt(4) == 0 ? TIMES[r.nextInt(TIMES.length)] : r.nextLong();
                String op;
                switch (r.nextInt(10)) {
                    case 0:
                    case 1:
                    case 2:
                        op = "incoming";
                        java.incoming(c, id, body, t);
                        rust.incoming(c, id, body, t);
                        break;
                    case 3:
                    case 4:
                    case 5:
                        op = "outgoing";
                        java.outgoing(c, id, body, t);
                        rust.outgoing(c, id, body, t);
                        sent.add(id);
                        break;
                    case 6:
                    case 7: {
                        op = "state";
                        String target = !sent.isEmpty() && r.nextBoolean() ? sent.get(r.nextInt(sent.size())) : id;
                        int st = r.nextInt(5) == 0 ? r.nextInt() : r.nextInt(6);
                        java.state(target, st);
                        rust.state(target, st);
                        break;
                    }
                    case 8:
                        op = "forget";
                        java.forget(c);
                        rust.forget(c);
                        break;
                    default:
                        op = "reopen";
                        java.close();
                        rust.close();
                        java = new MessageLog(jd);
                        rust = new NativeMessageLog(nd);
                        break;
                }
                String at = "run " + run + " paso " + step + " " + op;
                sameHistory(at, java, rust);
                assertEquals(at + " disco", disk(jd), disk(nd));
            }
            java.close();
            rust.close();
            // Cada una lee lo que escribió la otra, y sigue aplicando estados.
            MessageHistory rustOnJava = new NativeMessageLog(jd);
            MessageHistory javaOnRust = new MessageLog(nd);
            MessageHistory javaAgain = new MessageLog(jd);
            sameHistory("run " + run + " cruzado", javaAgain, rustOnJava);
            sameHistory("run " + run + " cruzado 2", javaAgain, javaOnRust);
            for (String id : sent) {
                javaAgain.state(id, 7);
                rustOnJava.state(id, 7);
            }
            sameHistory("run " + run + " estados tras abrir", javaAgain, rustOnJava);
            rustOnJava.close();
        }
    }

    @Test
    public void onlyTheLast500PerContact() throws IOException {
        File jd = root.resolve("java").toFile();
        File nd = root.resolve("rust").toFile();
        MessageHistory java = new MessageLog(jd);
        MessageHistory rust = new NativeMessageLog(nd);
        java.outgoing("0a", "first", "x".getBytes(StandardCharsets.UTF_8), 0);
        rust.outgoing("0a", "first", "x".getBytes(StandardCharsets.UTF_8), 0);
        for (int i = 0; i < 520; i++) {
            byte[] b = ("t" + i).getBytes(StandardCharsets.UTF_8);
            java.incoming("0a", "i" + i, b, i);
            rust.incoming("0a", "i" + i, b, i);
        }
        assertEquals(500, parsed(rust.json("0a")).size());
        sameHistory("tope", java, rust);
        // El enviado más antiguo salió del historial: un estado tardío no lo devuelve.
        java.state("first", 4);
        rust.state("first", 4);
        sameHistory("tope y estado", java, rust);
        assertEquals(disk(jd), disk(nd));
        rust.close();
    }

    @Test
    public void revokedContactsLeaveNoFileEvenWithLateStates() throws IOException {
        for (boolean native_ : new boolean[] {false, true}) {
            File d = root.resolve(native_ ? "rust" : "java").toFile();
            MessageHistory h = native_ ? new NativeMessageLog(d) : new MessageLog(d);
            h.outgoing("0a1b", "m", "t".getBytes(StandardCharsets.UTF_8), 1);
            assertTrue(new File(d, "0a1b.json").exists());
            h.forget("0a1b");
            h.state("m", 4);
            assertFalse((native_ ? "rust" : "java") + ": quedó el fichero del contacto revocado",
                    new File(d, "0a1b.json").exists());
            assertEquals("[]", h.json("0a1b"));
            h.close();
        }
    }

    @Test
    public void nativeReportsWhatChanged() throws IOException {
        NativeMessageLog n = new NativeMessageLog(root.resolve("n").toFile());
        byte[] b = "t".getBytes(StandardCharsets.UTF_8);
        assertTrue(n.addOutgoing("0a", "m", b, 1));
        assertFalse(n.addOutgoing("0a", "m", b, 1));
        assertFalse(n.addIncoming("0a", "m", b, 1));
        assertTrue(n.setState("m", 3));
        assertFalse(n.setState("otro", 3));
        n.close();
        n.close();
        try {
            n.json("0a");
            throw new AssertionError("debía fallar cerrado");
        } catch (IllegalStateException expected) {
            assertEquals("NativeMessageLog cerrado", expected.getMessage());
        }
    }
}
