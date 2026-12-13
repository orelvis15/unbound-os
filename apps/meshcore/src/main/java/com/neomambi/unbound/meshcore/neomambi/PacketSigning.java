// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
// Preimagen de firma portada de freedom-mesh (PacketSigning.kt, GPL-3.0-or-later).
package com.neomambi.unbound.meshcore.neomambi;

import com.neomambi.unbound.meshcore.crypto.Crypto;
import com.neomambi.unbound.meshcore.util.ByteWriter;
import java.nio.charset.StandardCharsets;

/**
 * Firma Ed25519 sobre los campos inmutables:
 * {@code "neomambi/pkt-sig/v1\0" || ver || type || ts(8) || sender(8) ||
 * (0x01||recipient | 0x00) || u32 len || payload lógico}. TTL, banderas y ruta quedan fuera.
 */
public final class PacketSigning {
    private static final byte[] DOMAIN = "neomambi/pkt-sig/v1\0".getBytes(StandardCharsets.US_ASCII);

    private PacketSigning() {}

    public static byte[] preimage(Packet p) {
        ByteWriter w = new ByteWriter(DOMAIN.length + 32 + p.payloadLength());
        w.bytes(DOMAIN).u8(p.version).u8(p.type).u64(p.timestamp).bytes(p.sender.bytes());
        if (p.recipient != null) {
            w.u8(1).bytes(p.recipient.bytes());
        } else {
            w.u8(0);
        }
        w.u32(p.payloadLength()).bytes(p.payload());
        return w.toByteArray();
    }

    public static Packet sign(Packet p, byte[] ed25519Seed) {
        return p.withSignature(Crypto.ed25519Sign(ed25519Seed, preimage(p)));
    }

    /** Nunca lanza: firma ausente o inválida devuelve false. */
    public static boolean verify(Packet p, byte[] signingPublicKey) {
        byte[] sig = p.signature();
        if (sig == null || signingPublicKey == null) return false;
        return Crypto.ed25519Verify(signingPublicKey, preimage(p), sig);
    }
}
