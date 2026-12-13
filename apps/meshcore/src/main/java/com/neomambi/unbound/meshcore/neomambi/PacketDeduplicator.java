// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore.neomambi;

import com.neomambi.unbound.meshcore.util.Hex;
import java.util.LinkedHashSet;

/** LRU de packetId vistos (2048 entradas por defecto). */
public final class PacketDeduplicator {
    private final LinkedHashSet<String> seen = new LinkedHashSet<>();
    private final int capacity;

    public PacketDeduplicator() {
        this(ProtocolConstants.DEDUP_CAPACITY);
    }

    public PacketDeduplicator(int capacity) {
        this.capacity = capacity;
    }

    /** true si ya se vio (descartar). Si es nuevo, lo registra. */
    public boolean shouldDrop(byte[] packetId) {
        String k = Hex.encode(packetId);
        if (seen.remove(k)) {
            seen.add(k);
            return true;
        }
        seen.add(k);
        while (seen.size() > capacity) {
            seen.remove(seen.iterator().next());
        }
        return false;
    }

    public int size() {
        return seen.size();
    }

    public void clear() {
        seen.clear();
    }
}
