// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore.neomambi;

import com.neomambi.unbound.meshcore.util.ByteReader;
import com.neomambi.unbound.meshcore.util.ByteWriter;
import com.neomambi.unbound.meshcore.util.Bytes;
import com.neomambi.unbound.meshcore.util.WireFormatException;

/**
 * FILE_TRANSFER: 01 nombre (len16), 02 tamaño (len16=4, u32), 03 MIME (len16),
 * 04 contenido (len32), 05 messageID (len16, opcional). TLV desconocidos: len16.
 */
public final class FilePacket {
    public final String fileName;
    public final String mimeType;
    public final long size;
    private final byte[] content;
    public final String messageId;

    public FilePacket(String fileName, String mimeType, long size, byte[] content, String messageId) {
        if (size < 0 || size > 0xFFFFFFFFL) throw new IllegalArgumentException("tamaño fuera de u32");
        this.fileName = fileName;
        this.mimeType = mimeType;
        this.size = size;
        this.content = content.clone();
        this.messageId = messageId;
    }

    public byte[] content() {
        return content.clone();
    }

    public byte[] encode() {
        byte[] name = Bytes.utf8(fileName);
        byte[] mime = Bytes.utf8(mimeType);
        ByteWriter w = new ByteWriter(32 + name.length + mime.length + content.length);
        w.u8(0x01).u16(name.length).bytes(name);
        w.u8(0x02).u16(4).u32(size);
        w.u8(0x03).u16(mime.length).bytes(mime);
        w.u8(0x04).u32(content.length).bytes(content);
        if (messageId != null) {
            byte[] id = Bytes.utf8(messageId);
            w.u8(0x05).u16(id.length).bytes(id);
        }
        return w.toByteArray();
    }

    public static FilePacket decode(byte[] bytes) {
        ByteReader r = new ByteReader(bytes);
        String name = null;
        String mime = null;
        Long size = null;
        byte[] content = null;
        String id = null;
        while (!r.isExhausted()) {
            int t = r.u8();
            switch (t) {
                case 0x01: name = Bytes.fromUtf8(r.bytes(r.u16())); break;
                case 0x02: {
                    int len = r.u16();
                    WireFormatException.check(len == 4, "FILE_SIZE debe ser de 4 bytes");
                    size = r.u32();
                    break;
                }
                case 0x03: mime = Bytes.fromUtf8(r.bytes(r.u16())); break;
                case 0x04: {
                    long len = r.u32();
                    WireFormatException.check(len <= Integer.MAX_VALUE, "longitud negativa");
                    content = r.bytes((int) len);
                    break;
                }
                case 0x05: id = Bytes.fromUtf8(r.bytes(r.u16())); break;
                default: r.skip(r.u16());
            }
        }
        WireFormatException.check(name != null && mime != null && size != null && content != null,
                "FILE_TRANSFER incompleto");
        return new FilePacket(name, mime, size, content, id);
    }
}
