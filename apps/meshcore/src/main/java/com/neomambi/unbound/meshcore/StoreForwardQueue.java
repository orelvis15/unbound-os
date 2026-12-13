// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore;

import java.util.ArrayList;
import java.util.Collection;
import java.util.Comparator;
import java.util.HashMap;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * Cola acotada: 32 MiB por perfil, 2 MiB por vecino y la cuota de relé consentida.
 * Los mensajes propios tienen prioridad: pueden desplazar sobres ajenos (los que
 * caducan antes), nunca al revés. Lo que no cabe se rechaza.
 */
final class StoreForwardQueue {
    enum Admission { ACCEPTED, QUEUE_FULL, NEIGHBOUR_FULL, QUOTA_EXCEEDED }

    private final Map<String, QueueItem> items = new LinkedHashMap<>();
    private final Map<String, Long> perNeighbour = new HashMap<>();
    private long totalBytes;
    private long relayBytes;

    /** Comprueba (sin modificar) si un sobre ajeno cabría. */
    Admission canAcceptRelay(int size, String neighbour, MeshConfig cfg, long quota) {
        if (totalBytes + size > cfg.profileQueueBytes) return Admission.QUEUE_FULL;
        if (relayBytes + size > quota) return Admission.QUOTA_EXCEEDED;
        if (perNeighbour.getOrDefault(neighbour, 0L) + size > cfg.neighbourQueueBytes) return Admission.NEIGHBOUR_FULL;
        return Admission.ACCEPTED;
    }

    /**
     * Admite un elemento. Para propios devuelve en {@code evicted} los ajenos desplazados.
     */
    Admission admit(QueueItem item, MeshConfig cfg, long quota, List<QueueItem> evicted) {
        int size = item.size();
        if (!item.isOwn()) {
            Admission a = canAcceptRelay(size, item.neighbour, cfg, quota);
            if (a != Admission.ACCEPTED) return a;
        } else if (totalBytes + size > cfg.profileQueueBytes) {
            long ownBytes = totalBytes - relayBytes;
            if (ownBytes + size > cfg.profileQueueBytes) return Admission.QUEUE_FULL;
            List<QueueItem> relays = new ArrayList<>();
            for (QueueItem q : items.values()) if (!q.isOwn()) relays.add(q);
            relays.sort(Comparator.comparingLong(q -> q.envelope.expiresAt));
            for (QueueItem victim : relays) {
                if (totalBytes + size <= cfg.profileQueueBytes) break;
                remove(victim.envelope.idHex());
                evicted.add(victim);
            }
        }
        put(item);
        return Admission.ACCEPTED;
    }

    /** Inserta sin comprobar límites (carga tras reinicio). */
    void put(QueueItem item) {
        QueueItem old = items.put(item.envelope.idHex(), item);
        if (old != null) account(old, -1);
        account(item, +1);
    }

    QueueItem get(String idHex) {
        return items.get(idHex);
    }

    QueueItem remove(String idHex) {
        QueueItem q = items.remove(idHex);
        if (q != null) account(q, -1);
        return q;
    }

    Collection<QueueItem> all() {
        return new ArrayList<>(items.values());
    }

    long totalBytes() {
        return totalBytes;
    }

    long relayBytes() {
        return relayBytes;
    }

    long neighbourBytes(String n) {
        return perNeighbour.getOrDefault(n, 0L);
    }

    int count() {
        return items.size();
    }

    private void account(QueueItem q, int sign) {
        long s = (long) sign * q.size();
        totalBytes += s;
        if (!q.isOwn()) {
            relayBytes += s;
            long v = perNeighbour.getOrDefault(q.neighbour, 0L) + s;
            if (v <= 0) perNeighbour.remove(q.neighbour); else perNeighbour.put(q.neighbour, v);
        }
    }
}
