// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore.neomambi;

import com.neomambi.unbound.meshcore.util.WireFormatException;
import java.util.Arrays;

/** Carga interior de NOISE_ENCRYPTED: {@code [tipo][cuerpo]}. */
public final class NoisePayload {
    public static final int PRIVATE_MESSAGE = 0x01;
    public static final int READ_RECEIPT = 0x02;
    public static final int DELIVERED = 0x03;
    public static final int FILE_TRANSFER = 0x04;

    public final int type;
    private final byte[] body;

    public NoisePayload(int type, byte[] body) {
        this.type = type;
        this.body = body.clone();
    }

    public byte[] body() {
        return body.clone();
    }

    public byte[] encode() {
        byte[] out = new byte[1 + body.length];
        out[0] = (byte) type;
        System.arraycopy(body, 0, out, 1, body.length);
        return out;
    }

    /** Tipos que freedom-mesh decodifica (06–0A, 10, 11 y 20 se ignoran después). */
    static boolean known(int t) {
        return (t >= 0x01 && t <= 0x04) || (t >= 0x06 && t <= 0x0A) || t == 0x10 || t == 0x11 || t == 0x20;
    }

    public static NoisePayload decode(byte[] bytes) {
        WireFormatException.check(bytes.length >= 1, "NoisePayload vacío");
        int t = bytes[0] & 0xFF;
        WireFormatException.check(known(t), "tipo de NoisePayload desconocido");
        return new NoisePayload(t, Arrays.copyOfRange(bytes, 1, bytes.length));
    }
}
