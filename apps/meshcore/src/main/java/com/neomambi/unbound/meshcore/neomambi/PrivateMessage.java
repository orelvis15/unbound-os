// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore.neomambi;

import com.neomambi.unbound.meshcore.util.ByteReader;
import com.neomambi.unbound.meshcore.util.ByteWriter;
import com.neomambi.unbound.meshcore.util.Bytes;
import com.neomambi.unbound.meshcore.util.WireFormatException;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;

/** PRIVATE_MESSAGE (TLV-8): 00 messageID UTF-8, 01 contenido UTF-8, 02 marca original u64 (opcional). */
public final class PrivateMessage {
    public final String messageId;
    public final String content;
    /** null si no viene. */
    public final Long originalTimestamp;

    public PrivateMessage(String messageId, String content, Long originalTimestamp) {
        this.messageId = messageId;
        this.content = content;
        this.originalTimestamp = originalTimestamp;
    }

    public byte[] encode() {
        List<Tlv.Entry> e = new ArrayList<>();
        e.add(new Tlv.Entry(0x00, Bytes.utf8(messageId)));
        e.add(new Tlv.Entry(0x01, Bytes.utf8(content)));
        if (originalTimestamp != null) e.add(new Tlv.Entry(0x02, new ByteWriter(8).u64(originalTimestamp).toByteArray()));
        return Tlv.encode8(e);
    }

    public static PrivateMessage decode(byte[] bytes) {
        Map<Integer, byte[]> m = Tlv.decode8(bytes);
        byte[] id = m.get(0x00);
        byte[] content = m.get(0x01);
        WireFormatException.check(id != null && content != null, "PRIVATE_MESSAGE incompleto");
        byte[] ts = m.get(0x02);
        Long t = ts != null && ts.length == 8 ? new ByteReader(ts).u64() : null;
        return new PrivateMessage(Bytes.fromUtf8(id), Bytes.fromUtf8(content), t);
    }
}
