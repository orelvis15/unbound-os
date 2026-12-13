// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore.store;

import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.TreeMap;

/** Almacén en memoria (pruebas). Sobrevive a "reinicios" si se reutiliza la instancia. */
public final class MemoryStore implements PersistentStore {
    private final Map<String, byte[]> data = new TreeMap<>();

    @Override
    public synchronized byte[] read(String key) {
        PersistentStore.checkKey(key);
        byte[] v = data.get(key);
        return v == null ? null : v.clone();
    }

    @Override
    public synchronized void write(String key, byte[] value) {
        PersistentStore.checkKey(key);
        data.put(key, value.clone());
    }

    @Override
    public synchronized void delete(String key) {
        data.remove(key);
    }

    @Override
    public synchronized List<String> list(String prefix) {
        List<String> out = new ArrayList<>();
        for (String k : data.keySet()) if (k.startsWith(prefix)) out.add(k);
        return out;
    }

    public synchronized int size() {
        return data.size();
    }
}
