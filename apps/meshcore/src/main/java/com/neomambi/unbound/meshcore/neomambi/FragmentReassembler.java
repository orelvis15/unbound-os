// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
// Límites portados de freedom-mesh (FragmentManager.kt, GPL-3.0-or-later).
package com.neomambi.unbound.meshcore.neomambi;

import com.neomambi.unbound.meshcore.util.Hex;
import java.util.Arrays;
import java.util.HashMap;
import java.util.Iterator;
import java.util.LinkedHashMap;
import java.util.Map;

/**
 * Reensamblado con límites: clave (emisor, fragmentID), 30 s de caducidad, 128
 * conjuntos abiertos, 2×(4 MiB+64 KiB) en total; un índice repetido con otros
 * bytes se rechaza sin destruir el conjunto legítimo.
 */
public final class FragmentReassembler {
    public static final long DEFAULT_MAX_BUFFERED = 2L * MessageType.maxPayload(MessageType.FILE_TRANSFER);

    private static final class Assembly {
        final int total;
        final int type;
        final Map<Integer, byte[]> parts = new HashMap<>();
        long bytes;
        long lastUpdate;

        Assembly(int total, int type) {
            this.total = total;
            this.type = type;
        }
    }

    /** Resultado de un reensamblado completo: tipo declarado y bytes del original. */
    public static final class Reassembled {
        public final int originalType;
        public final byte[] encoded;

        Reassembled(int originalType, byte[] encoded) {
            this.originalType = originalType;
            this.encoded = encoded;
        }
    }

    private final Map<String, Assembly> assemblies = new LinkedHashMap<>();
    private final int maxAssemblies;
    private final long maxBuffered;
    private long buffered;

    public FragmentReassembler() {
        this(ProtocolConstants.FRAGMENT_MAX_ASSEMBLIES, DEFAULT_MAX_BUFFERED);
    }

    public FragmentReassembler(int maxAssemblies, long maxBuffered) {
        this.maxAssemblies = maxAssemblies;
        this.maxBuffered = maxBuffered;
    }

    public Reassembled accept(PeerId sender, FragmentPayload f, long now) {
        if (f.dataLength() > 4 * 1024) return null;
        long maxEncoded = MessageType.maxEncoded(f.originalType);
        if (f.total > maxEncoded) return null;
        String key = sender.hex() + Hex.encode(f.fragmentId());
        Assembly a = assemblies.get(key);
        boolean isNew = a == null;
        if (isNew) {
            if (assemblies.size() >= maxAssemblies) evictOldest(null);
            a = new Assembly(f.total, f.originalType);
            assemblies.put(key, a);
        }
        if (a.total != f.total || a.type != f.originalType) return null;
        byte[] held = a.parts.get(f.index);
        byte[] data = f.data();
        if (held != null && !Arrays.equals(held, data)) return null;
        int previous = held == null ? 0 : held.length;
        long projected = a.bytes - previous + data.length;
        if (projected > maxEncoded) {
            if (isNew) drop(key);
            return null;
        }
        a.parts.put(f.index, data);
        a.bytes = projected;
        buffered += data.length - previous;
        a.lastUpdate = now;
        while (buffered > maxBuffered && assemblies.size() > 1) evictOldest(key);
        if (buffered > maxBuffered) {
            drop(key);
            return null;
        }
        if (a.parts.size() < a.total) return null;
        byte[] out = new byte[(int) a.bytes];
        int off = 0;
        for (int i = 0; i < a.total; i++) {
            byte[] p = a.parts.get(i);
            if (p == null) return null;
            System.arraycopy(p, 0, out, off, p.length);
            off += p.length;
        }
        drop(key);
        return new Reassembled(a.type, out);
    }

    public void cleanup(long now) {
        Iterator<Map.Entry<String, Assembly>> it = assemblies.entrySet().iterator();
        while (it.hasNext()) {
            Map.Entry<String, Assembly> e = it.next();
            if (e.getValue().lastUpdate < now - ProtocolConstants.FRAGMENT_TIMEOUT_MS) {
                buffered -= e.getValue().bytes;
                it.remove();
            }
        }
    }

    public int pendingCount() {
        return assemblies.size();
    }

    public long bufferedBytes() {
        return buffered;
    }

    private void drop(String key) {
        Assembly a = assemblies.remove(key);
        if (a != null) buffered -= a.bytes;
    }

    private void evictOldest(String except) {
        String victim = null;
        long oldest = Long.MAX_VALUE;
        for (Map.Entry<String, Assembly> e : assemblies.entrySet()) {
            if (e.getKey().equals(except)) continue;
            if (e.getValue().lastUpdate < oldest) {
                oldest = e.getValue().lastUpdate;
                victim = e.getKey();
            }
        }
        if (victim != null) drop(victim);
    }
}
