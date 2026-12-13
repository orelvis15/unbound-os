// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore.neomambi;

import com.neomambi.unbound.meshcore.crypto.RandomSource;
import com.neomambi.unbound.meshcore.crypto.X25519KeyPair;
import java.util.HashMap;
import java.util.Map;

/**
 * Una sesión por par, con tope de 256. Al expulsar se prefieren las sesiones no
 * establecidas y, entre ellas, la usada hace más tiempo.
 */
public final class NoiseSessionManager {
    public static final int MAX_SESSIONS = 256;

    private static final class Tracked {
        final NoiseSession session;
        long seq;

        Tracked(NoiseSession s, long seq) {
            this.session = s;
            this.seq = seq;
        }
    }

    private final Map<PeerId, Tracked> sessions = new HashMap<>();
    private final X25519KeyPair localStatic;
    private final RandomSource random;
    private long counter;

    public NoiseSessionManager(X25519KeyPair localStatic, RandomSource random) {
        this.localStatic = localStatic;
        this.random = random;
    }

    public NoiseSession get(PeerId peer) {
        Tracked t = sessions.get(peer);
        if (t == null) return null;
        t.seq = ++counter;
        return t.session;
    }

    public NoiseSession getOrCreate(PeerId peer) {
        NoiseSession s = get(peer);
        if (s != null) return s;
        if (sessions.size() >= MAX_SESSIONS) evict();
        NoiseSession n = new NoiseSession(localStatic, random);
        sessions.put(peer, new Tracked(n, ++counter));
        return n;
    }

    public void remove(PeerId peer) {
        sessions.remove(peer);
    }

    public void clear() {
        sessions.clear();
    }

    public int size() {
        return sessions.size();
    }

    private void evict() {
        PeerId victim = null;
        long best = Long.MAX_VALUE;
        for (boolean onlyHalfOpen : new boolean[] {true, false}) {
            for (Map.Entry<PeerId, Tracked> e : sessions.entrySet()) {
                if (onlyHalfOpen && e.getValue().session.isEstablished()) continue;
                if (e.getValue().seq < best) {
                    best = e.getValue().seq;
                    victim = e.getKey();
                }
            }
            if (victim != null) break;
        }
        if (victim != null) sessions.remove(victim);
    }
}
