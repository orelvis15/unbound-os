// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore.neomambi;

import com.neomambi.unbound.meshcore.crypto.Crypto;
import com.neomambi.unbound.meshcore.util.Hex;
import java.util.Arrays;

/** Identificador de par: SHA-256(clave Noise estática pública)[0..8]. */
public final class PeerId implements Comparable<PeerId> {
    private final byte[] bytes;

    public PeerId(byte[] bytes) {
        if (bytes == null || bytes.length != ProtocolConstants.PEER_ID_SIZE) {
            throw new IllegalArgumentException("PeerID de 8 bytes");
        }
        this.bytes = bytes.clone();
    }

    public static PeerId fromHex(String hex) {
        return new PeerId(Hex.decode(hex));
    }

    public static PeerId fromNoiseKey(byte[] noisePublicKey) {
        return new PeerId(Arrays.copyOf(fingerprint(noisePublicKey), ProtocolConstants.PEER_ID_SIZE));
    }

    /** Huella completa = SHA-256(clave Noise pública), 32 bytes. */
    public static byte[] fingerprint(byte[] noisePublicKey) {
        if (noisePublicKey == null || noisePublicKey.length != ProtocolConstants.KEY_SIZE) {
            throw new IllegalArgumentException("clave Noise de 32 bytes");
        }
        return Crypto.sha256(noisePublicKey);
    }

    public byte[] bytes() {
        return bytes.clone();
    }

    public String hex() {
        return Hex.encode(bytes);
    }

    @Override
    public boolean equals(Object o) {
        return o instanceof PeerId && Arrays.equals(bytes, ((PeerId) o).bytes);
    }

    @Override
    public int hashCode() {
        return Arrays.hashCode(bytes);
    }

    @Override
    public int compareTo(PeerId o) {
        return Arrays.compareUnsigned(bytes, o.bytes);
    }

    @Override
    public String toString() {
        return "PeerId(" + hex() + ")";
    }
}
