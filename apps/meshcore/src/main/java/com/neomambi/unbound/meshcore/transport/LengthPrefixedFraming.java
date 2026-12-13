// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore.transport;

import java.io.DataInputStream;
import java.io.EOFException;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;

/**
 * Delimitación de tramas sobre flujos (adaptador TCP de laboratorio): u32 BE de
 * longitud y la trama. La longitud se valida antes de reservar memoria.
 */
public final class LengthPrefixedFraming {
    public static final int MAX_FRAME = 64 * 1024;

    private LengthPrefixedFraming() {}

    public static void write(OutputStream out, byte[] frame) throws IOException {
        if (frame.length > MAX_FRAME) throw new IOException("trama demasiado grande");
        int n = frame.length;
        out.write(new byte[] {(byte) (n >>> 24), (byte) (n >>> 16), (byte) (n >>> 8), (byte) n});
        out.write(frame);
        out.flush();
    }

    /** Lee una trama; null al final limpio del flujo. */
    public static byte[] read(InputStream in) throws IOException {
        DataInputStream d = new DataInputStream(in);
        int first = d.read();
        if (first < 0) return null;
        byte[] rest = new byte[3];
        d.readFully(rest);
        long n = ((long) first << 24) | ((rest[0] & 0xFFL) << 16) | ((rest[1] & 0xFFL) << 8) | (rest[2] & 0xFFL);
        if (n > MAX_FRAME) throw new IOException("longitud de trama inválida: " + n);
        byte[] frame = new byte[(int) n];
        try {
            d.readFully(frame);
        } catch (EOFException e) {
            throw new IOException("trama truncada", e);
        }
        return frame;
    }
}
