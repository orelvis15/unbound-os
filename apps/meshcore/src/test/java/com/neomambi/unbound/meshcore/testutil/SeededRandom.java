// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore.testutil;

import com.neomambi.unbound.meshcore.crypto.RandomSource;
import java.util.Random;

/** Aleatoriedad reproducible SOLO para pruebas (nunca para claves reales). */
public final class SeededRandom implements RandomSource {
    private final Random r;

    public SeededRandom(long seed) {
        this.r = new Random(seed);
    }

    @Override
    public synchronized void nextBytes(byte[] out) {
        r.nextBytes(out);
    }

    /** Fuente que falla si se usa: comprueba que un camino no consume aleatoriedad. */
    public static RandomSource none() {
        return out -> {
            throw new AssertionError("no se esperaba consumir aleatoriedad");
        };
    }
}
