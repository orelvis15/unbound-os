// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore.neomambi;

import com.neomambi.unbound.meshcore.util.ByteReader;
import com.neomambi.unbound.meshcore.util.ByteWriter;
import com.neomambi.unbound.meshcore.util.WireFormatException;

/** Payload FRAGMENT: {@code fragmentID(8) || index u16 || total u16 || originalType u8 || data}. */
public final class FragmentPayload {
    public static final int ID_SIZE = 8;
    public static final int HEADER_SIZE = 13;

    private final byte[] fragmentId;
    public final int index;
    public final int total;
    public final int originalType;
    private final byte[] data;

    public FragmentPayload(byte[] fragmentId, int index, int total, int originalType, byte[] data) {
        if (fragmentId.length != ID_SIZE) throw new IllegalArgumentException("fragmentID de 8 bytes");
        if (total < 1 || total > 0xFFFF || index < 0 || index >= total) {
            throw new IllegalArgumentException("índice o total fuera de rango");
        }
        this.fragmentId = fragmentId.clone();
        this.index = index;
        this.total = total;
        this.originalType = originalType;
        this.data = data.clone();
    }

    public byte[] fragmentId() {
        return fragmentId.clone();
    }

    public byte[] data() {
        return data.clone();
    }

    public int dataLength() {
        return data.length;
    }

    public byte[] encode() {
        return new ByteWriter(HEADER_SIZE + data.length).bytes(fragmentId).u16(index).u16(total).u8(originalType)
                .bytes(data).toByteArray();
    }

    public static FragmentPayload decode(byte[] bytes, boolean unboundExtensions) {
        WireFormatException.check(bytes.length >= HEADER_SIZE, "fragmento demasiado corto");
        ByteReader r = new ByteReader(bytes);
        byte[] id = r.bytes(ID_SIZE);
        int index = r.u16();
        int total = r.u16();
        int type = r.u8();
        WireFormatException.check(MessageType.isKnown(type, unboundExtensions), "tipo original desconocido");
        WireFormatException.check(total >= 1 && index < total, "índice o total inválidos");
        return new FragmentPayload(id, index, total, type, r.rest());
    }
}
