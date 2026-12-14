// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore.store;

import java.io.IOException;
import java.nio.ByteBuffer;
import java.nio.channels.FileChannel;
import java.nio.file.AtomicMoveNotSupportedException;
import java.nio.file.DirectoryStream;
import java.nio.file.Files;
import java.nio.file.NoSuchFileException;
import java.nio.file.Path;
import java.nio.file.StandardCopyOption;
import java.nio.file.StandardOpenOption;
import java.util.ArrayList;
import java.util.Collections;
import java.util.List;

/**
 * Almacén transaccional en ficheros: un fichero por registro. Escritura =
 * fichero temporal en el mismo directorio + fsync + renombrado atómico + fsync del
 * directorio. Los temporales huérfanos de un corte se borran al abrir.
 */
public final class FileStore implements PersistentStore {
    private static final String TMP_SUFFIX = ".tmp";
    private final Path dir;

    public FileStore(Path dir) throws IOException {
        this.dir = Files.createDirectories(dir);
        try (DirectoryStream<Path> ds = Files.newDirectoryStream(this.dir, "*" + TMP_SUFFIX)) {
            for (Path p : ds) Files.deleteIfExists(p);
        }
    }

    /** Directorio de los registros (NativeMeshNode abre el mismo con el FileStore de Rust). */
    public Path directory() {
        return dir;
    }

    @Override
    public synchronized byte[] read(String key) throws IOException {
        PersistentStore.checkKey(key);
        try {
            return Files.readAllBytes(dir.resolve(key));
        } catch (NoSuchFileException e) {
            return null;
        }
    }

    @Override
    public synchronized void write(String key, byte[] value) throws IOException {
        PersistentStore.checkKey(key);
        Path target = dir.resolve(key);
        Path tmp = dir.resolve(key + "." + System.nanoTime() + TMP_SUFFIX);
        try (FileChannel ch = FileChannel.open(tmp, StandardOpenOption.CREATE_NEW, StandardOpenOption.WRITE)) {
            ByteBuffer buf = ByteBuffer.wrap(value);
            while (buf.hasRemaining()) ch.write(buf);
            ch.force(true);
        }
        try {
            Files.move(tmp, target, StandardCopyOption.ATOMIC_MOVE, StandardCopyOption.REPLACE_EXISTING);
        } catch (AtomicMoveNotSupportedException e) {
            Files.deleteIfExists(tmp);
            throw new IOException("el sistema de ficheros no admite renombrado atómico", e);
        }
        syncDirectory();
    }

    @Override
    public synchronized void delete(String key) throws IOException {
        PersistentStore.checkKey(key);
        if (Files.deleteIfExists(dir.resolve(key))) syncDirectory();
    }

    @Override
    public synchronized List<String> list(String prefix) throws IOException {
        List<String> out = new ArrayList<>();
        try (DirectoryStream<Path> ds = Files.newDirectoryStream(dir)) {
            for (Path p : ds) {
                String name = p.getFileName().toString();
                if (name.endsWith(TMP_SUFFIX) || !name.startsWith(prefix)) continue;
                out.add(name);
            }
        }
        Collections.sort(out);
        return out;
    }

    /** fsync del directorio para que el renombrado sobreviva a un corte (Linux/Android). */
    private void syncDirectory() {
        try (FileChannel ch = FileChannel.open(dir, StandardOpenOption.READ)) {
            ch.force(true);
        } catch (IOException e) {
            // Algunas plataformas (macOS, Windows) no permiten abrir directorios: mejor esfuerzo.
        }
    }
}
