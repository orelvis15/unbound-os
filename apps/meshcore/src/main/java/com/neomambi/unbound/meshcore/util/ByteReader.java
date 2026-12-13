// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore.util;

import java.util.Arrays;

/** Lector big-endian con comprobación de límites antes de cada reserva de memoria. */
public final class ByteReader {
    private final byte[] buf;
    private int pos;
    private final int end;

    public ByteReader(byte[] buf) {
        this(buf, 0, buf.length);
    }

    public ByteReader(byte[] buf, int offset, int length) {
        if (offset < 0 || length < 0 || offset + length > buf.length) {
            throw new IllegalArgumentException("rango fuera del búfer");
        }
        this.buf = buf;
        this.pos = offset;
        this.end = offset + length;
    }

    public int remaining() {
        return end - pos;
    }

    public int position() {
        return pos;
    }

    public boolean isExhausted() {
        return pos >= end;
    }

    private void need(int n, String what) {
        if (n < 0 || remaining() < n) {
            throw new WireFormatException("truncado leyendo " + what + " (" + n + " > " + remaining() + ")");
        }
    }

    public int u8() {
        need(1, "u8");
        return buf[pos++] & 0xFF;
    }

    public byte s8() {
        need(1, "u8");
        return buf[pos++];
    }

    public int u16() {
        need(2, "u16");
        int v = ((buf[pos] & 0xFF) << 8) | (buf[pos + 1] & 0xFF);
        pos += 2;
        return v;
    }

    public long u32() {
        need(4, "u32");
        long v = 0;
        for (int i = 0; i < 4; i++) v = (v << 8) | (buf[pos + i] & 0xFFL);
        pos += 4;
        return v;
    }

    public long u64() {
        need(8, "u64");
        long v = 0;
        for (int i = 0; i < 8; i++) v = (v << 8) | (buf[pos + i] & 0xFFL);
        pos += 8;
        return v;
    }

    /** Lee n bytes; comprueba que existan antes de reservar el array. */
    public byte[] bytes(int n) {
        need(n, n + " bytes");
        byte[] out = Arrays.copyOfRange(buf, pos, pos + n);
        pos += n;
        return out;
    }

    public byte[] rest() {
        return bytes(remaining());
    }

    public void skip(int n) {
        need(n, "skip");
        pos += n;
    }
}
