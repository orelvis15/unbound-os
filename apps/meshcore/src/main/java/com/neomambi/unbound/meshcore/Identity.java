// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore;

import com.neomambi.unbound.meshcore.crypto.Crypto;
import com.neomambi.unbound.meshcore.crypto.RandomSource;
import com.neomambi.unbound.meshcore.crypto.X25519KeyPair;
import com.neomambi.unbound.meshcore.neomambi.PeerId;
import com.neomambi.unbound.meshcore.util.ByteReader;
import com.neomambi.unbound.meshcore.util.ByteWriter;
import com.neomambi.unbound.meshcore.util.WireFormatException;

/** Identidad local: clave estática X25519 (Noise) y semilla Ed25519 (firma), separadas. */
public final class Identity {
    private static final int RECORD_VERSION = 1;
    final X25519KeyPair noise;
    private final byte[] signingSeed;
    private final byte[] signingPublic;
    public final PeerId peerId;

    public Identity(byte[] noisePrivate, byte[] signingSeed) {
        this.noise = X25519KeyPair.fromPrivate(noisePrivate);
        this.signingSeed = signingSeed.clone();
        this.signingPublic = Crypto.ed25519PublicKey(signingSeed);
        this.peerId = PeerId.fromNoiseKey(noise.publicKey());
    }

    public static Identity generate(RandomSource random) {
        return new Identity(random.bytes(32), random.bytes(32));
    }

    public byte[] noisePublic() {
        return noise.publicKey();
    }

    public X25519KeyPair noiseKeyPair() {
        return noise;
    }

    public byte[] signingPublic() {
        return signingPublic.clone();
    }

    byte[] signingSeed() {
        return signingSeed.clone();
    }

    byte[] encode() {
        return new ByteWriter(70).u8(RECORD_VERSION).bytes(noise.privateKey()).bytes(signingSeed).toByteArray();
    }

    static Identity decode(byte[] b) {
        ByteReader r = new ByteReader(b);
        WireFormatException.check(r.u8() == RECORD_VERSION, "registro de identidad desconocido");
        return new Identity(r.bytes(32), r.bytes(32));
    }
}
