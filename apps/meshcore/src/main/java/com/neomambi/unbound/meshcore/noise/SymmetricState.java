// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore.noise;

import com.neomambi.unbound.meshcore.crypto.Crypto;
import com.neomambi.unbound.meshcore.crypto.CryptoException;
import com.neomambi.unbound.meshcore.util.Bytes;
import java.nio.charset.StandardCharsets;

/** SymmetricState de Noise (§5.2) con SHA-256 y HKDF de RFC 5869 (sal = ck, info vacía). */
final class SymmetricState {
    private static final int HASHLEN = 32;
    private static final byte[] EMPTY = new byte[0];

    private byte[] ck;
    private byte[] h;
    private final CipherState cipher = new CipherState();

    SymmetricState(String protocolName) {
        byte[] name = protocolName.getBytes(StandardCharsets.US_ASCII);
        if (name.length <= HASHLEN) {
            h = new byte[HASHLEN];
            System.arraycopy(name, 0, h, 0, name.length);
        } else {
            h = Crypto.sha256(name);
        }
        ck = h.clone();
    }

    void mixKey(byte[] ikm) {
        byte[] out = Crypto.hkdf(ikm, ck, EMPTY, 2 * HASHLEN);
        ck = slice(out, 0);
        cipher.initializeKey(slice(out, HASHLEN));
    }

    void mixHash(byte[] data) {
        h = Crypto.sha256(h, data);
    }

    boolean hasKey() {
        return cipher.hasKey();
    }

    byte[] encryptAndHash(byte[] plaintext) {
        byte[] ct = cipher.encryptWithAd(h, plaintext);
        mixHash(ct);
        return ct;
    }

    byte[] decryptAndHash(byte[] ciphertext) throws CryptoException {
        byte[] pt = cipher.decryptWithAd(h, ciphertext);
        mixHash(ciphertext);
        return pt;
    }

    byte[] handshakeHash() {
        return h.clone();
    }

    CipherState[] split() {
        byte[] out = Crypto.hkdf(EMPTY, ck, EMPTY, 2 * HASHLEN);
        CipherState c1 = new CipherState();
        CipherState c2 = new CipherState();
        c1.initializeKey(slice(out, 0));
        c2.initializeKey(slice(out, HASHLEN));
        Bytes.wipe(out);
        Bytes.wipe(ck);
        return new CipherState[] {c1, c2};
    }

    private static byte[] slice(byte[] b, int off) {
        byte[] out = new byte[HASHLEN];
        System.arraycopy(b, off, out, 0, HASHLEN);
        return out;
    }
}
