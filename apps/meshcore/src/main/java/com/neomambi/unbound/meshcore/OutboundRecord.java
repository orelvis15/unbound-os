// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore;

import com.neomambi.unbound.meshcore.util.ByteReader;
import com.neomambi.unbound.meshcore.util.ByteWriter;
import com.neomambi.unbound.meshcore.util.Bytes;
import com.neomambi.unbound.meshcore.util.WireFormatException;

/** Estado persistido de un mensaje propio (sin contenido). */
final class OutboundRecord {
    final String id;
    final String contactId;
    int state;
    final long expiresAt;
    long updatedAt;

    OutboundRecord(String id, String contactId, int state, long expiresAt, long updatedAt) {
        this.id = id;
        this.contactId = contactId;
        this.state = state;
        this.expiresAt = expiresAt;
        this.updatedAt = updatedAt;
    }

    String key() {
        return "o." + id;
    }

    byte[] encode() {
        byte[] c = Bytes.utf8(contactId);
        return new ByteWriter(64).u8(1).u8(state).u64(expiresAt).u64(updatedAt).u16(c.length).bytes(c).toByteArray();
    }

    static OutboundRecord decode(String id, byte[] b) {
        ByteReader r = new ByteReader(b);
        WireFormatException.check(r.u8() == 1, "registro de estado desconocido");
        int state = r.u8();
        long exp = r.u64();
        long upd = r.u64();
        String c = Bytes.fromUtf8(r.bytes(r.u16()));
        return new OutboundRecord(id, c, state, exp, upd);
    }
}
