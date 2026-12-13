// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore.noise;

import com.neomambi.unbound.meshcore.crypto.Crypto;
import com.neomambi.unbound.meshcore.crypto.CryptoException;

/**
 * CipherState de Noise (§5.1) con ChaChaPoly: clave de 32 bytes y contador.
 * Nonce = 4 bytes a cero || contador u64 little-endian (§12.3 de Noise).
 * El contador no avanza si el descifrado falla. El valor 2^64-1 está reservado.
 */
public final class CipherState {
    private byte[] key;
    private long nonce;

    public void initializeKey(byte[] k) {
        if (k != null && k.length != Crypto.KEY_SIZE) throw new IllegalArgumentException("clave de 32 bytes");
        key = k == null ? null : k.clone();
        nonce = 0;
    }

    public boolean hasKey() {
        return key != null;
    }

    public long nonce() {
        return nonce;
    }

    public void setNonce(long n) {
        nonce = n;
    }

    public static byte[] formatNonce(long n) {
        byte[] out = new byte[Crypto.NONCE_SIZE];
        for (int i = 0; i < 8; i++) out[4 + i] = (byte) (n >>> (8 * i));
        return out;
    }

    public byte[] encryptWithAd(byte[] ad, byte[] plaintext) {
        if (key == null) return plaintext.clone();
        if (nonce == -1L) throw new IllegalStateException("nonce agotado");
        byte[] ct = Crypto.chachaPolySeal(key, formatNonce(nonce), ad, plaintext);
        nonce++;
        return ct;
    }

    public byte[] decryptWithAd(byte[] ad, byte[] ciphertext) throws CryptoException {
        if (key == null) return ciphertext.clone();
        if (nonce == -1L) throw new CryptoException("nonce agotado");
        byte[] pt = Crypto.chachaPolyOpen(key, formatNonce(nonce), ad, ciphertext);
        nonce++;
        return pt;
    }

    /** Copia profunda, para persistir o clonar estado. */
    public CipherState copy() {
        CipherState c = new CipherState();
        c.key = key == null ? null : key.clone();
        c.nonce = nonce;
        return c;
    }
}
