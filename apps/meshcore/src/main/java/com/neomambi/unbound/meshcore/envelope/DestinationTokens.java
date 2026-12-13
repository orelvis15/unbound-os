// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore.envelope;

import com.neomambi.unbound.meshcore.crypto.Crypto;
import com.neomambi.unbound.meshcore.crypto.CryptoException;
import com.neomambi.unbound.meshcore.util.ByteWriter;
import com.neomambi.unbound.meshcore.util.Bytes;
import java.nio.charset.StandardCharsets;
import java.util.Arrays;

/**
 * Destino opaco rotatorio. Con el emparejamiento mutuo por QR ambos extremos
 * conocen la clave estática del otro y derivan un secreto de par:
 * <pre>
 * K = HKDF-SHA256(ikm = X25519(s_propia, S_par), salt = "unbound/pair/v1",
 *                 info = min(S_a,S_b) || max(S_a,S_b), 32)
 * destino = HMAC-SHA256(K, "unbound/dest/v1\0" || S_destinatario || u64 hora_época)[0..16]
 * </pre>
 * El relé solo ve 16 bytes pseudoaleatorios que cambian cada hora y por sentido;
 * no contienen identificador de cuenta ni de clave. El destinatario los reconoce
 * calculando los de sus contactos para las horas recientes.
 */
public final class DestinationTokens {
    public static final long HOUR_MS = 3_600_000L;
    private static final byte[] PAIR_SALT = "unbound/pair/v1".getBytes(StandardCharsets.US_ASCII);
    private static final byte[] DEST_LABEL = "unbound/dest/v1\0".getBytes(StandardCharsets.US_ASCII);

    private DestinationTokens() {}

    public static byte[] pairKey(byte[] myStaticPrivate, byte[] myStaticPublic, byte[] peerStaticPublic)
            throws CryptoException {
        byte[] dh = Crypto.x25519(myStaticPrivate, peerStaticPublic);
        boolean mineFirst = Bytes.compareUnsigned(myStaticPublic, peerStaticPublic) <= 0;
        byte[] info = mineFirst ? Bytes.concat(myStaticPublic, peerStaticPublic) : Bytes.concat(peerStaticPublic, myStaticPublic);
        byte[] k = Crypto.hkdf(dh, PAIR_SALT, info, 32);
        Bytes.wipe(dh);
        return k;
    }

    public static long epochHour(long millis) {
        return Math.floorDiv(millis, HOUR_MS);
    }

    public static byte[] token(byte[] pairKey, byte[] recipientStaticPublic, long epochHour) {
        byte[] msg = new ByteWriter(DEST_LABEL.length + 40).bytes(DEST_LABEL).bytes(recipientStaticPublic).u64(epochHour)
                .toByteArray();
        return Arrays.copyOf(Crypto.hmacSha256(pairKey, msg), Envelope.TOKEN_SIZE);
    }
}
