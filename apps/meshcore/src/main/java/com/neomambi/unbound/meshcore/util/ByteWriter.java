// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore.util;

import java.io.ByteArrayOutputStream;

/** Escritor big-endian (orden de red). */
public final class ByteWriter {
    private final ByteArrayOutputStream out;

    public ByteWriter() {
        this(64);
    }

    public ByteWriter(int capacity) {
        out = new ByteArrayOutputStream(Math.max(16, capacity));
    }

    public ByteWriter u8(int v) {
        out.write(v & 0xFF);
        return this;
    }

    public ByteWriter u16(int v) {
        if (v < 0 || v > 0xFFFF) throw new IllegalArgumentException("u16 fuera de rango: " + v);
        out.write((v >>> 8) & 0xFF);
        out.write(v & 0xFF);
        return this;
    }

    public ByteWriter u32(long v) {
        if (v < 0 || v > 0xFFFFFFFFL) throw new IllegalArgumentException("u32 fuera de rango: " + v);
        for (int i = 3; i >= 0; i--) out.write((int) (v >>> (8 * i)) & 0xFF);
        return this;
    }

    public ByteWriter u64(long v) {
        for (int i = 7; i >= 0; i--) out.write((int) (v >>> (8 * i)) & 0xFF);
        return this;
    }

    public ByteWriter bytes(byte[] b) {
        out.write(b, 0, b.length);
        return this;
    }

    public ByteWriter bytes(byte[] b, int off, int len) {
        out.write(b, off, len);
        return this;
    }

    public int size() {
        return out.size();
    }

    public byte[] toByteArray() {
        return out.toByteArray();
    }
}
