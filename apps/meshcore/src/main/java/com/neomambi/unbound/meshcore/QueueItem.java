// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore;

import com.neomambi.unbound.meshcore.envelope.Envelope;
import com.neomambi.unbound.meshcore.util.ByteReader;
import com.neomambi.unbound.meshcore.util.ByteWriter;
import com.neomambi.unbound.meshcore.util.Bytes;
import com.neomambi.unbound.meshcore.util.WireFormatException;
import java.util.HashSet;
import java.util.Set;

/** Sobre retenido en la cola de almacenamiento y reenvío. */
final class QueueItem {
    static final int OWN_MESSAGE = 1;
    static final int OWN_RECEIPT = 2;
    static final int RELAY = 3;
    private static final int RECORD_VERSION = 1;

    final int kind;
    final Envelope envelope;
    /** Vecino del que llegó (RELAY); "" para los propios. */
    final String neighbour;
    /** Contacto destinatario (propios); "" para RELAY. */
    final String contactId;
    final long acceptedAt;
    /** Vecinos que ya respondieron a la oferta (no persistido: se reofrece tras reiniciar). */
    final Set<String> answeredBy = new HashSet<>();

    QueueItem(int kind, Envelope envelope, String neighbour, String contactId, long acceptedAt) {
        this.kind = kind;
        this.envelope = envelope;
        this.neighbour = neighbour == null ? "" : neighbour;
        this.contactId = contactId == null ? "" : contactId;
        this.acceptedAt = acceptedAt;
    }

    boolean isOwn() {
        return kind != RELAY;
    }

    int size() {
        return envelope.encodedLength();
    }

    String key() {
        return "q." + envelope.idHex();
    }

    byte[] encode() {
        byte[] n = Bytes.utf8(neighbour);
        byte[] c = Bytes.utf8(contactId);
        byte[] e = envelope.encode();
        return new ByteWriter(e.length + 40).u8(RECORD_VERSION).u8(kind).u64(acceptedAt).u16(n.length).bytes(n)
                .u16(c.length).bytes(c).u32(e.length).bytes(e).toByteArray();
    }

    static QueueItem decode(byte[] b) {
        ByteReader r = new ByteReader(b);
        WireFormatException.check(r.u8() == RECORD_VERSION, "registro de cola desconocido");
        int kind = r.u8();
        long at = r.u64();
        String n = Bytes.fromUtf8(r.bytes(r.u16()));
        String c = Bytes.fromUtf8(r.bytes(r.u16()));
        long len = r.u32();
        WireFormatException.check(len <= Envelope.MAX_ENCODED, "sobre persistido demasiado grande");
        return new QueueItem(kind, Envelope.decode(r.bytes((int) len)), n, c, at);
    }
}
