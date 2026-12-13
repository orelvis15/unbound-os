// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore.crypto;

/** Par de claves X25519 (privada de 32 bytes y su pública). */
public final class X25519KeyPair {
    private final byte[] privateKey;
    private final byte[] publicKey;

    private X25519KeyPair(byte[] privateKey, byte[] publicKey) {
        this.privateKey = privateKey;
        this.publicKey = publicKey;
    }

    public static X25519KeyPair fromPrivate(byte[] privateKey) {
        byte[] priv = privateKey.clone();
        return new X25519KeyPair(priv, Crypto.x25519PublicKey(priv));
    }

    public static X25519KeyPair generate(RandomSource random) {
        return fromPrivate(random.bytes(Crypto.KEY_SIZE));
    }

    public byte[] privateKey() {
        return privateKey.clone();
    }

    public byte[] publicKey() {
        return publicKey.clone();
    }

    /** Acceso sin copia para el código de Noise (no exponer fuera del paquete). */
    byte[] privateKeyRef() {
        return privateKey;
    }
}
