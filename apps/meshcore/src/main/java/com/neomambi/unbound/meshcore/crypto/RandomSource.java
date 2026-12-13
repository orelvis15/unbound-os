// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore.crypto;

import java.security.SecureRandom;

/**
 * Fuente de aleatoriedad inyectable. En producción usar {@link #secure()}
 * (SecureRandom del sistema); en pruebas, una implementación determinista.
 */
@FunctionalInterface
public interface RandomSource {
    void nextBytes(byte[] out);

    default byte[] bytes(int n) {
        byte[] b = new byte[n];
        nextBytes(b);
        return b;
    }

    /** Aleatoriedad criptográfica del sistema. */
    static RandomSource secure() {
        SecureRandom sr = new SecureRandom();
        return sr::nextBytes;
    }
}
