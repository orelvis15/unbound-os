// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore.neomambi;

import com.neomambi.unbound.meshcore.crypto.RandomSource;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;

/**
 * Corta un paquete codificado de más de {@code threshold} bytes en trozos de 150
 * y los envuelve en paquetes FRAGMENT sin firmar con el mismo emisor, destinatario,
 * TTL y marca temporal que el original (como MeshService.sendOnWire).
 */
public final class Fragmenter {
    private Fragmenter() {}

    public static List<byte[]> wireFrames(Packet original, int threshold, RandomSource random) {
        return wireFrames(original, threshold, random.bytes(FragmentPayload.ID_SIZE));
    }

    /** Variante con fragmentID fijo (vectores de prueba). */
    public static List<byte[]> wireFrames(Packet original, int threshold, byte[] fragmentId) {
        byte[] encoded = PacketCodec.encode(original);
        List<byte[]> out = new ArrayList<>();
        if (encoded.length <= threshold) {
            out.add(encoded);
            return out;
        }
        int chunk = ProtocolConstants.FRAGMENT_CHUNK;
        int total = (encoded.length + chunk - 1) / chunk;
        if (total > 0xFFFF) throw new IllegalArgumentException("demasiados fragmentos");
        for (int i = 0; i < total; i++) {
            byte[] data = Arrays.copyOfRange(encoded, i * chunk, Math.min(encoded.length, (i + 1) * chunk));
            byte[] payload = new FragmentPayload(fragmentId, i, total, original.type, data).encode();
            Packet frag = original.recipient != null
                    ? Packet.directed(MessageType.FRAGMENT, original.sender, original.recipient, payload, original.ttl,
                    original.timestamp)
                    : Packet.broadcast(MessageType.FRAGMENT, original.sender, payload, original.ttl, original.timestamp);
            out.add(PacketCodec.encode(frag));
        }
        return out;
    }
}
