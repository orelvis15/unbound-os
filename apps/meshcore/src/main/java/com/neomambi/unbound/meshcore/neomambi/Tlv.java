// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore.neomambi;

import com.neomambi.unbound.meshcore.util.ByteReader;
import com.neomambi.unbound.meshcore.util.ByteWriter;
import com.neomambi.unbound.meshcore.util.Bytes;
import com.neomambi.unbound.meshcore.util.WireFormatException;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * TLV-8 de Neo Mambí: {@code type(1) len(1) value}. Un valor de más de 255 bytes se
 * parte en TLV consecutivos del mismo tipo que el lector concatena en orden.
 */
public final class Tlv {
    private Tlv() {}

    /** Entrada TLV (tipo y valor). */
    public static final class Entry {
        public final int type;
        public final byte[] value;

        public Entry(int type, byte[] value) {
            this.type = type & 0xFF;
            this.value = value.clone();
        }
    }

    public static byte[] encode8(List<Entry> entries) {
        ByteWriter w = new ByteWriter();
        for (Entry e : entries) {
            if (e.value.length == 0) {
                w.u8(e.type).u8(0);
                continue;
            }
            int off = 0;
            while (off < e.value.length) {
                int chunk = Math.min(255, e.value.length - off);
                w.u8(e.type).u8(chunk).bytes(e.value, off, chunk);
                off += chunk;
            }
        }
        return w.toByteArray();
    }

    /** Decodifica y concatena valores repetidos; conserva el orden de primera aparición. */
    public static Map<Integer, byte[]> decode8(byte[] bytes) {
        ByteReader r = new ByteReader(bytes);
        Map<Integer, List<byte[]>> parts = new LinkedHashMap<>();
        while (!r.isExhausted()) {
            WireFormatException.check(r.remaining() >= 2, "cabecera TLV-8 truncada");
            int type = r.u8();
            int len = r.u8();
            parts.computeIfAbsent(type, k -> new ArrayList<>()).add(r.bytes(len));
        }
        Map<Integer, byte[]> out = new LinkedHashMap<>();
        for (Map.Entry<Integer, List<byte[]>> e : parts.entrySet()) {
            out.put(e.getKey(), Bytes.concat(e.getValue().toArray(new byte[0][])));
        }
        return out;
    }
}
