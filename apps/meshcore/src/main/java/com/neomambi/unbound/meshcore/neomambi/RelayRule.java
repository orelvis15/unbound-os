// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore.neomambi;

/**
 * Regla de retransmisión de Neo Mambí: 1 &lt; TTL ≤ 15, no propio, no dirigido a
 * nosotros; se decrementa el TTL y se inunda a todos los enlaces menos el de llegada.
 * En Unbound además requiere consentimiento de relé (lo decide el nodo).
 */
public final class RelayRule {
    private RelayRule() {}

    public static boolean shouldRelay(Packet p, PeerId me) {
        if (p.ttl <= 1 || p.ttl > ProtocolConstants.MAX_TTL) return false;
        if (p.sender.equals(me)) return false;
        return p.recipient == null || !p.recipient.equals(me);
    }

    public static Packet decrement(Packet p) {
        return p.withTtl(Math.max(0, p.ttl - 1));
    }
}
