// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore.neomambi;

import com.neomambi.unbound.meshcore.util.WireFormatException;
import java.io.ByteArrayOutputStream;
import java.util.zip.DataFormatException;
import java.util.zip.Deflater;
import java.util.zip.Inflater;

/**
 * Compresión del payload: {@code origSize u16 BE || DEFLATE crudo (nowrap)} si
 * 256 ≤ payload ≤ 65535 y ahorra bytes. Al recibir se limita la razón a 1032:1
 * y se exige exactamente {@code origSize} bytes de salida.
 */
public final class PayloadCompression {
    private PayloadCompression() {}

    /** Devuelve el payload comprimido o null si no conviene comprimir. */
    public static byte[] maybeCompress(byte[] payload) {
        if (payload.length < ProtocolConstants.COMPRESSION_MIN || payload.length > 0xFFFF) return null;
        byte[] deflated = deflate(payload);
        if (deflated.length + 2 >= payload.length) return null;
        byte[] out = new byte[deflated.length + 2];
        out[0] = (byte) (payload.length >>> 8);
        out[1] = (byte) payload.length;
        System.arraycopy(deflated, 0, out, 2, deflated.length);
        return out;
    }

    static byte[] deflate(byte[] data) {
        Deflater d = new Deflater(Deflater.DEFAULT_COMPRESSION, true);
        try {
            d.setInput(data);
            d.finish();
            ByteArrayOutputStream out = new ByteArrayOutputStream(data.length);
            byte[] buf = new byte[Math.max(data.length, 64)];
            while (!d.finished()) {
                int n = d.deflate(buf);
                if (n == 0) break;
                out.write(buf, 0, n);
            }
            return out.toByteArray();
        } finally {
            d.end();
        }
    }

    /** Descomprime con límites; lanza WireFormatException si los datos no cuadran. */
    public static byte[] decompress(byte[] wire, int maxOutput) {
        WireFormatException.check(wire.length >= 2, "falta el tamaño original");
        int orig = ((wire[0] & 0xFF) << 8) | (wire[1] & 0xFF);
        WireFormatException.check(orig > 0, "tamaño original inválido");
        int deflatedLen = wire.length - 2;
        WireFormatException.check((long) orig <= (long) deflatedLen * ProtocolConstants.COMPRESSION_MAX_RATIO,
                "razón de compresión imposible (bomba)");
        WireFormatException.check(orig <= maxOutput, "payload descomprimido demasiado grande");
        Inflater inf = new Inflater(true);
        try {
            inf.setInput(wire, 2, deflatedLen);
            byte[] out = new byte[orig];
            int produced = 0;
            while (produced < orig) {
                int n = inf.inflate(out, produced, orig - produced);
                if (n == 0) {
                    if (inf.finished() || inf.needsInput() || inf.needsDictionary()) break;
                }
                produced += n;
            }
            WireFormatException.check(produced == orig, "DEFLATE produce menos bytes de los declarados");
            if (!inf.finished()) {
                byte[] extra = new byte[1];
                WireFormatException.check(inf.inflate(extra) == 0, "DEFLATE produce más bytes de los declarados");
            }
            return out;
        } catch (DataFormatException e) {
            throw new WireFormatException("DEFLATE inválido", e);
        } finally {
            inf.end();
        }
    }
}
