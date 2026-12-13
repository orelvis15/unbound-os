// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore.neomambi;

import com.neomambi.unbound.meshcore.util.Bytes;
import com.neomambi.unbound.meshcore.util.WireFormatException;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;

/**
 * Payload de ANNOUNCE (TLV-8): 01 apodo, 02 clave Noise (32), 03 clave de firma (32),
 * 04 vecinos (N×8, nunca se emite), 05 capacidades (1 byte; 0x01 CAP_SIGNED_PUBLIC).
 */
public final class Announcement {
    public static final int TLV_NICKNAME = 0x01;
    public static final int TLV_NOISE_KEY = 0x02;
    public static final int TLV_SIGNING_KEY = 0x03;
    public static final int TLV_NEIGHBORS = 0x04;
    public static final int TLV_CAPABILITIES = 0x05;
    public static final int CAP_SIGNED_PUBLIC = 0x01;

    public final String nickname;
    private final byte[] noiseKey;
    private final byte[] signingKey;
    public final List<PeerId> neighbors;
    public final int capabilities;

    public Announcement(String nickname, byte[] noiseKey, byte[] signingKey, List<PeerId> neighbors, int capabilities) {
        int nb = Bytes.utf8(nickname).length;
        if (nb < 1 || nb > 255 * 4) throw new IllegalArgumentException("apodo vacío o demasiado largo");
        if (noiseKey.length != 32 || signingKey.length != 32) throw new IllegalArgumentException("claves de 32 bytes");
        if (neighbors != null && neighbors.size() > 10) throw new IllegalArgumentException("máximo 10 vecinos");
        this.nickname = nickname;
        this.noiseKey = noiseKey.clone();
        this.signingKey = signingKey.clone();
        this.neighbors = neighbors == null ? List.of() : List.copyOf(neighbors);
        this.capabilities = capabilities;
    }

    public byte[] noiseKey() {
        return noiseKey.clone();
    }

    public byte[] signingKey() {
        return signingKey.clone();
    }

    public byte[] encode() {
        List<Tlv.Entry> e = new ArrayList<>();
        e.add(new Tlv.Entry(TLV_NICKNAME, Bytes.utf8(nickname)));
        e.add(new Tlv.Entry(TLV_NOISE_KEY, noiseKey));
        e.add(new Tlv.Entry(TLV_SIGNING_KEY, signingKey));
        if (!neighbors.isEmpty()) {
            byte[] n = new byte[neighbors.size() * 8];
            for (int i = 0; i < neighbors.size(); i++) System.arraycopy(neighbors.get(i).bytes(), 0, n, i * 8, 8);
            e.add(new Tlv.Entry(TLV_NEIGHBORS, n));
        }
        if (capabilities != 0) e.add(new Tlv.Entry(TLV_CAPABILITIES, new byte[] {(byte) capabilities}));
        return Tlv.encode8(e);
    }

    public static Announcement decode(byte[] bytes) {
        Map<Integer, byte[]> m = Tlv.decode8(bytes);
        byte[] nick = m.get(TLV_NICKNAME);
        byte[] nk = m.get(TLV_NOISE_KEY);
        byte[] sk = m.get(TLV_SIGNING_KEY);
        WireFormatException.check(nick != null && nk != null && sk != null, "ANNOUNCE incompleto");
        List<PeerId> neighbors = new ArrayList<>();
        byte[] nb = m.get(TLV_NEIGHBORS);
        if (nb != null) {
            WireFormatException.check(nb.length % 8 == 0, "vecinos no múltiplo de 8");
            for (int i = 0; i < nb.length; i += 8) {
                byte[] id = new byte[8];
                System.arraycopy(nb, i, id, 0, 8);
                neighbors.add(new PeerId(id));
            }
        }
        int caps = 0;
        byte[] cb = m.get(TLV_CAPABILITIES);
        if (cb != null) {
            for (int i = Math.max(0, cb.length - 4); i < cb.length; i++) caps = (caps << 8) | (cb[i] & 0xFF);
        }
        try {
            return new Announcement(Bytes.fromUtf8(nick), nk, sk, neighbors, caps);
        } catch (IllegalArgumentException e) {
            throw new WireFormatException("ANNOUNCE inválido: " + e.getMessage());
        }
    }

    /** Apodo para mostrar: como mucho 64 caracteres, "Anónimo" si queda vacío. */
    public String displayNickname() {
        String n = nickname.strip();
        if (n.isEmpty()) return ProtocolConstants.FALLBACK_NICKNAME;
        return n.codePointCount(0, n.length()) > ProtocolConstants.MAX_NICKNAME_CHARS
                ? n.substring(0, n.offsetByCodePoints(0, ProtocolConstants.MAX_NICKNAME_CHARS)) : n;
    }
}
