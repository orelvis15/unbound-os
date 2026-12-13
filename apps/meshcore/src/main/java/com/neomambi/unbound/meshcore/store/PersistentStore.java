// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore.store;

import java.io.IOException;
import java.util.List;

/**
 * Almacén de registros clave → bytes. Cada {@link #write} es atómico: tras un corte
 * de corriente el registro tiene el valor anterior o el nuevo, nunca uno parcial.
 * En Android la implementación debe cifrar los registros con una clave de
 * envoltura del Keystore (el núcleo no conoce el Keystore).
 *
 * <p>Claves: {@code [a-z0-9._-]{1,120}}.
 */
public interface PersistentStore {
    /** Devuelve el valor o null si no existe. */
    byte[] read(String key) throws IOException;

    void write(String key, byte[] value) throws IOException;

    void delete(String key) throws IOException;

    /** Claves que empiezan por el prefijo, en orden lexicográfico. */
    List<String> list(String prefix) throws IOException;

    static void checkKey(String key) {
        if (key == null || key.isEmpty() || key.length() > 120 || !key.matches("[a-z0-9._-]+") || key.startsWith(".")) {
            throw new IllegalArgumentException("clave de registro inválida: " + key);
        }
    }
}
