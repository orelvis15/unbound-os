// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore;

import com.neomambi.unbound.meshcore.neomambi.PeerId;
import com.neomambi.unbound.meshcore.util.ByteReader;
import com.neomambi.unbound.meshcore.util.ByteWriter;
import com.neomambi.unbound.meshcore.util.Bytes;
import com.neomambi.unbound.meshcore.util.Hex;
import com.neomambi.unbound.meshcore.util.WireFormatException;

/**
 * Contacto verificado por QR. El identificador es local (32 hex aleatorios) y no
 * cambia si cambian las claves; las claves fijadas sí.
 */
public final class Contact {
    public static final int VERIFIED = 0;
    /** Se presentó otra identidad para este contacto: envíos bloqueados hasta verificar. */
    public static final int IDENTITY_CHANGED = 1;
    private static final int RECORD_VERSION = 1;

    public final String id;
    public final String nickname;
    private final byte[] noiseKey;
    private final byte[] signingKey;
    public final int status;
    private final byte[] pendingNoiseKey;
    private final byte[] pendingSigningKey;
    public final long addedAt;

    Contact(String id, String nickname, byte[] noiseKey, byte[] signingKey, int status, byte[] pendingNoiseKey,
            byte[] pendingSigningKey, long addedAt) {
        this.id = id;
        this.nickname = nickname;
        this.noiseKey = noiseKey.clone();
        this.signingKey = signingKey.clone();
        this.status = status;
        this.pendingNoiseKey = pendingNoiseKey == null ? null : pendingNoiseKey.clone();
        this.pendingSigningKey = pendingSigningKey == null ? null : pendingSigningKey.clone();
        this.addedAt = addedAt;
    }

    public byte[] noiseKey() {
        return noiseKey.clone();
    }

    public byte[] signingKey() {
        return signingKey.clone();
    }

    public PeerId peerId() {
        return PeerId.fromNoiseKey(noiseKey);
    }

    /** Huella SHA-256 de la clave Noise en hexadecimal. */
    public String fingerprint() {
        return Hex.encode(PeerId.fingerprint(noiseKey));
    }

    public String pendingFingerprint() {
        return pendingNoiseKey == null ? null : Hex.encode(PeerId.fingerprint(pendingNoiseKey));
    }

    byte[] pendingNoiseKey() {
        return pendingNoiseKey == null ? null : pendingNoiseKey.clone();
    }

    byte[] pendingSigningKey() {
        return pendingSigningKey == null ? null : pendingSigningKey.clone();
    }

    Contact withIdentityChange(byte[] newNoise, byte[] newSigning) {
        return new Contact(id, nickname, noiseKey, signingKey, IDENTITY_CHANGED, newNoise, newSigning, addedAt);
    }

    /** Las claves antiguas se vuelven a verificar: se descartan las pendientes. */
    Contact withReverified() {
        return new Contact(id, nickname, noiseKey, signingKey, VERIFIED, null, null, addedAt);
    }

    Contact withConfirmedChange() {
        byte[] n = pendingNoiseKey != null ? pendingNoiseKey : noiseKey;
        byte[] s = pendingSigningKey != null ? pendingSigningKey : signingKey;
        return new Contact(id, nickname, n, s, VERIFIED, null, null, addedAt);
    }

    byte[] encode() {
        ByteWriter w = new ByteWriter(200).u8(RECORD_VERSION);
        byte[] nick = Bytes.utf8(nickname);
        w.bytes(Hex.decode(id)).u16(nick.length).bytes(nick).bytes(noiseKey).bytes(signingKey).u8(status).u64(addedAt);
        w.u8(pendingNoiseKey != null ? 1 : 0);
        if (pendingNoiseKey != null) w.bytes(pendingNoiseKey).bytes(pendingSigningKey);
        return w.toByteArray();
    }

    static Contact decode(byte[] b) {
        ByteReader r = new ByteReader(b);
        WireFormatException.check(r.u8() == RECORD_VERSION, "registro de contacto desconocido");
        String id = Hex.encode(r.bytes(16));
        String nick = Bytes.fromUtf8(r.bytes(r.u16()));
        byte[] nk = r.bytes(32);
        byte[] sk = r.bytes(32);
        int status = r.u8();
        long added = r.u64();
        byte[] pn = null;
        byte[] ps = null;
        if (r.u8() == 1) {
            pn = r.bytes(32);
            ps = r.bytes(32);
        }
        return new Contact(id, nick, nk, sk, status, pn, ps, added);
    }

    /** Objeto JSON para la interfaz (sin claves privadas, obviamente). */
    String toJson(boolean present) {
        StringBuilder sb = new StringBuilder("{");
        Json.field(sb, "id", id).append(',');
        Json.field(sb, "nickname", nickname).append(',');
        Json.field(sb, "peerId", peerId().hex()).append(',');
        Json.field(sb, "fingerprint", fingerprint()).append(',');
        Json.field(sb, "status", status == VERIFIED ? "VERIFIED" : "IDENTITY_CHANGED").append(',');
        if (pendingNoiseKey != null) Json.field(sb, "pendingFingerprint", pendingFingerprint()).append(',');
        sb.append("\"present\":").append(present).append(',');
        sb.append("\"addedAt\":").append(addedAt);
        return sb.append('}').toString();
    }
}
