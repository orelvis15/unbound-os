// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore;

import static org.junit.Assert.fail;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.function.Supplier;
import org.junit.rules.TestRule;
import org.junit.rules.TestWatcher;
import org.junit.runner.Description;

/**
 * Prueba diferencial pasiva: cada {@link Sim} anota, en orden, las tramas que la red
 * entrega, los enlaces y los eventos de los oyentes. Una prueba de escenario que pasa
 * con JAVA y con RUST debe producir exactamente la misma transcripción (mismas
 * semillas, mismo reloj): misma lógica, mismos bytes en el cable.
 */
final class Transcripts {
    private static final ThreadLocal<List<Sim>> CURRENT = ThreadLocal.withInitial(ArrayList::new);
    private static final Map<String, Map<Impl, List<String>>> RECORDED = new LinkedHashMap<>();

    private Transcripts() {}

    static void register(Sim sim) {
        CURRENT.get().add(sim);
    }

    /** Regla que guarda la transcripción de cada prueba superada. */
    static TestRule recorder(Supplier<Impl> impl) {
        return new TestWatcher() {
            @Override
            protected void starting(Description d) {
                CURRENT.get().clear();
            }

            @Override
            protected void succeeded(Description d) {
                List<String> all = new ArrayList<>();
                for (Sim s : CURRENT.get()) {
                    all.add("--- sim");
                    all.addAll(s.transcript);
                }
                synchronized (RECORDED) {
                    RECORDED.computeIfAbsent(key(d), k -> new LinkedHashMap<>()).put(impl.get(), all);
                }
            }

            @Override
            protected void finished(Description d) {
                for (Sim s : CURRENT.get()) s.close();
                CURRENT.get().clear();
            }
        };
    }

    private static String key(Description d) {
        String m = d.getMethodName();
        int i = m.indexOf('[');
        return d.getClassName() + "#" + (i < 0 ? m : m.substring(0, i));
    }

    /** Compara JAVA con RUST para cada prueba de la clase que pasó con las dos. */
    static void assertSameAcrossImplementations(Class<?> c) {
        List<String> problems = new ArrayList<>();
        int compared = 0;
        long lines = 0;
        synchronized (RECORDED) {
            for (Map.Entry<String, Map<Impl, List<String>>> e : RECORDED.entrySet()) {
                if (!e.getKey().startsWith(c.getName() + "#")) continue;
                List<String> java = e.getValue().get(Impl.JAVA);
                List<String> rust = e.getValue().get(Impl.RUST);
                if (java == null || rust == null) continue;
                compared++;
                lines += java.size();
                String diff = firstDifference(java, rust);
                if (diff != null) problems.add(e.getKey() + ": " + diff);
            }
        }
        if (!problems.isEmpty()) fail("transcripciones distintas entre Java y Rust:\n" + String.join("\n", problems));
        System.out.printf("%s: %d transcripciones idénticas entre Java y Rust (%d líneas)%n", c.getSimpleName(),
                compared, lines);
    }

    static String firstDifference(List<String> a, List<String> b) {
        int n = Math.min(a.size(), b.size());
        for (int i = 0; i < n; i++) {
            if (!a.get(i).equals(b.get(i))) {
                return "línea " + i + "\n  java: " + clip(a.get(i)) + "\n  rust: " + clip(b.get(i));
            }
        }
        if (a.size() != b.size()) {
            return "longitud " + a.size() + " frente a " + b.size() + "; primera de más: "
                    + clip(a.size() > n ? a.get(n) : b.get(n));
        }
        return null;
    }

    private static String clip(String s) {
        return s.length() > 300 ? s.substring(0, 300) + "…" : s;
    }
}
