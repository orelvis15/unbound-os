// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore;

import com.neomambi.unbound.meshcore.envelope.DestinationTokens;
import com.neomambi.unbound.meshcore.store.PersistentStore;
import com.neomambi.unbound.meshcore.util.ByteReader;
import com.neomambi.unbound.meshcore.util.ByteWriter;
import com.neomambi.unbound.meshcore.util.Hex;
import java.io.IOException;
import java.util.HashMap;
import java.util.LinkedHashSet;
import java.util.Map;
import java.util.Set;
import java.util.TreeMap;

/**
 * IDs de sobre vistos, con retención acotada: se agrupan por la hora en que caduca el
 * sobre y el cubo entero se borra cuando esa hora pasa (un sobre caducado se rechaza
 * por su caducidad, así que ya no hace falta recordar su ID). Tope global de entradas.
 * Cada cubo se persiste de forma atómica.
 */
final class SeenSet {
    private final PersistentStore store;
    private final int maxEntries;
    private final TreeMap<Long, Set<String>> buckets = new TreeMap<>();
    private final Map<String, Long> index = new HashMap<>();

    SeenSet(PersistentStore store, int maxEntries) {
        this.store = store;
        this.maxEntries = maxEntries;
    }

    void load() throws IOException {
        for (String key : store.list("s.")) {
            long hour = Long.parseLong(key.substring(2));
            byte[] b = store.read(key);
            if (b == null) continue;
            ByteReader r = new ByteReader(b);
            Set<String> set = new LinkedHashSet<>();
            while (r.remaining() >= 16) {
                String id = Hex.encode(r.bytes(16));
                set.add(id);
                index.put(id, hour);
            }
            buckets.put(hour, set);
        }
    }

    boolean contains(String idHex) {
        return index.containsKey(idHex);
    }

    void add(String idHex, long expiresAt) throws IOException {
        if (index.containsKey(idHex)) return;
        long hour = DestinationTokens.epochHour(expiresAt);
        buckets.computeIfAbsent(hour, h -> new LinkedHashSet<>()).add(idHex);
        index.put(idHex, hour);
        persist(hour);
        while (index.size() > maxEntries && buckets.size() > 1) dropBucket(buckets.firstKey());
    }

    /** Borra los cubos cuya hora de caducidad ya pasó (con un margen de una hora). */
    void purge(long now) throws IOException {
        long limit = DestinationTokens.epochHour(now) - 1;
        while (!buckets.isEmpty() && buckets.firstKey() < limit) dropBucket(buckets.firstKey());
    }

    int size() {
        return index.size();
    }

    private void dropBucket(long hour) throws IOException {
        Set<String> set = buckets.remove(hour);
        if (set != null) for (String id : set) index.remove(id);
        store.delete("s." + hour);
    }

    private void persist(long hour) throws IOException {
        Set<String> set = buckets.get(hour);
        ByteWriter w = new ByteWriter(set.size() * 16);
        for (String id : set) w.bytes(Hex.decode(id));
        store.write("s." + hour, w.toByteArray());
    }
}
