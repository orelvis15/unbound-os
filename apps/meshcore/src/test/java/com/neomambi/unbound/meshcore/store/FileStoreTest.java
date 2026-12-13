// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore.store;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.fail;

import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;
import org.junit.Rule;
import org.junit.Test;
import org.junit.rules.TemporaryFolder;

public class FileStoreTest {
    @Rule
    public TemporaryFolder tmp = new TemporaryFolder();

    @Test
    public void writeReadReplaceDeleteAndList() throws Exception {
        Path dir = tmp.newFolder("s").toPath();
        FileStore s = new FileStore(dir);
        s.write("q.aa", new byte[] {1});
        s.write("q.bb", new byte[] {2});
        s.write("o.cc", new byte[] {3});
        s.write("q.aa", new byte[] {4, 5});
        assertArrayEquals(new byte[] {4, 5}, s.read("q.aa"));
        assertEquals(List.of("q.aa", "q.bb"), s.list("q."));
        s.delete("q.bb");
        s.delete("q.nope");
        assertNull(s.read("q.bb"));
        // Otra instancia sobre el mismo directorio (reinicio) ve lo mismo.
        FileStore again = new FileStore(dir);
        assertArrayEquals(new byte[] {4, 5}, again.read("q.aa"));
        assertArrayEquals(new byte[] {3}, again.read("o.cc"));
    }

    @Test
    public void orphanTempFilesFromACrashAreIgnoredAndRemoved() throws Exception {
        Path dir = tmp.newFolder("c").toPath();
        FileStore s = new FileStore(dir);
        s.write("q.aa", new byte[] {1, 2, 3});
        // Simula una escritura interrumpida antes del rename atómico.
        try (var list = Files.list(dir)) {
            Path real = list.filter(p -> !p.getFileName().toString().endsWith(".tmp")).findFirst().orElseThrow();
            Files.write(dir.resolve(real.getFileName() + ".tmp"), new byte[] {9});
        }
        FileStore again = new FileStore(dir);
        assertArrayEquals(new byte[] {1, 2, 3}, again.read("q.aa"));
        assertEquals(List.of("q.aa"), again.list("q."));
        try (var list = Files.list(dir)) {
            assertFalse(list.anyMatch(p -> p.getFileName().toString().endsWith(".tmp")));
        }
    }

    @Test
    public void keysAreValidated() throws Exception {
        FileStore s = new FileStore(tmp.newFolder("k").toPath());
        for (String bad : new String[] {"../x", "A", "", "a/b", "x".repeat(121)}) {
            try {
                s.write(bad, new byte[0]);
                fail("clave aceptada: " + bad);
            } catch (IllegalArgumentException expected) {
                // correcto
            }
        }
    }
}
