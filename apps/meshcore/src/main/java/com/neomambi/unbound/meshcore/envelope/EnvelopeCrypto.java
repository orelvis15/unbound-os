// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore.envelope;

import com.neomambi.unbound.meshcore.crypto.CryptoException;
import com.neomambi.unbound.meshcore.crypto.RandomSource;
import com.neomambi.unbound.meshcore.crypto.X25519KeyPair;
import com.neomambi.unbound.meshcore.noise.HandshakePattern;
import com.neomambi.unbound.meshcore.noise.HandshakeState;
import com.neomambi.unbound.meshcore.util.ByteReader;
import com.neomambi.unbound.meshcore.util.ByteWriter;
import com.neomambi.unbound.meshcore.util.WireFormatException;

/**
 * Cifrado del sobre con el patrón unidireccional estándar
 * {@code Noise_X_25519_ChaChaPoly_SHA256}: el remitente conoce la estática fijada del
 * destinatario ({@code <- s}) y envía {@code -> e, es, s, ss}. Su clave estática viaja
 * cifrada (los relés no la ven) y queda autenticada; la cabecera inmutable entra
 * como prólogo, así que cualquier cambio en ella invalida el descifrado. Cada
 * sobre usa una efímera nueva: no hay reutilización de nonces.
 *
 * <p>Carga interior (con relleno a cubos de tamaño para no distinguir recibos de
 * mensajes cortos):
 * <pre>
 * u8 kind | MESSAGE: u64 sent_at | u32 len | cuerpo
 *         | RECEIPT: ref_id(16) | u64 delivered_at
 * relleno a cero hasta 128, 256, ..., 8192 o 16288 bytes
 * </pre>
 */
public final class EnvelopeCrypto {
    public static final int KIND_MESSAGE = 0x01;
    public static final int KIND_RECEIPT = 0x02;
    /** Carga máxima: 16384 − e(32) − s cifrada(48) − etiqueta(16). */
    public static final int MAX_PLAINTEXT = Envelope.MAX_CIPHERTEXT - 32 - 48 - 16;
    public static final int MAX_BODY = MAX_PLAINTEXT - 1 - 8 - 4;
    private static final int[] BUCKETS = {128, 256, 512, 1024, 2048, 4096, 8192, MAX_PLAINTEXT};

    private EnvelopeCrypto() {}

    /** Contenido descifrado de un sobre. */
    public static final class Opened {
        public final byte[] senderStatic;
        public final int kind;
        public final long time;
        public final byte[] body;
        public final byte[] refId;

        Opened(byte[] senderStatic, int kind, long time, byte[] body, byte[] refId) {
            this.senderStatic = senderStatic;
            this.kind = kind;
            this.time = time;
            this.body = body;
            this.refId = refId;
        }
    }

    public static byte[] messagePayload(long sentAt, byte[] body) {
        if (body.length > MAX_BODY) throw new IllegalArgumentException("cuerpo > " + MAX_BODY + " bytes");
        return pad(new ByteWriter(13 + body.length).u8(KIND_MESSAGE).u64(sentAt).u32(body.length).bytes(body)
                .toByteArray());
    }

    public static byte[] receiptPayload(byte[] refId, long deliveredAt) {
        return pad(new ByteWriter(25).u8(KIND_RECEIPT).bytes(refId).u64(deliveredAt).toByteArray());
    }

    private static byte[] pad(byte[] p) {
        for (int b : BUCKETS) {
            if (p.length <= b) return java.util.Arrays.copyOf(p, b);
        }
        throw new IllegalArgumentException("carga demasiado grande");
    }

    /** Sella la carga para el destinatario y devuelve el texto cifrado del sobre. */
    public static byte[] seal(X25519KeyPair sender, byte[] recipientStatic, byte[] header, byte[] payload,
                              RandomSource random) {
        HandshakeState hs = HandshakeState.initiator(HandshakePattern.X, Envelope.prologue(header), sender,
                recipientStatic, random);
        return hs.writeMessage(payload);
    }

    /** Variante con efímera fija (vectores). */
    static byte[] seal(X25519KeyPair sender, byte[] recipientStatic, byte[] header, byte[] payload,
                       X25519KeyPair ephemeral) {
        HandshakeState hs = HandshakeState.initiator(HandshakePattern.X, Envelope.prologue(header), sender,
                recipientStatic, null).withFixedEphemeral(ephemeral);
        return hs.writeMessage(payload);
    }

    /** Abre un sobre dirigido a {@code me}. Lanza si la autenticación falla o la carga es inválida. */
    public static Opened open(X25519KeyPair me, Envelope env) throws CryptoException {
        HandshakeState hs = HandshakeState.responder(HandshakePattern.X, Envelope.prologue(env.header()), me, null);
        byte[] pt = hs.readMessage(env.ciphertext());
        byte[] rs = hs.remoteStatic();
        try {
            ByteReader r = new ByteReader(pt);
            int kind = r.u8();
            if (kind == KIND_MESSAGE) {
                long sentAt = r.u64();
                long len = r.u32();
                WireFormatException.check(len <= r.remaining() && len <= MAX_BODY, "longitud de cuerpo inválida");
                byte[] body = r.bytes((int) len);
                return new Opened(rs, kind, sentAt, body, null);
            } else if (kind == KIND_RECEIPT) {
                byte[] ref = r.bytes(Envelope.ID_SIZE);
                long at = r.u64();
                return new Opened(rs, kind, at, null, ref);
            }
            throw new CryptoException("tipo de carga desconocido");
        } catch (WireFormatException e) {
            throw new CryptoException("carga interior mal formada", e);
        }
    }
}
