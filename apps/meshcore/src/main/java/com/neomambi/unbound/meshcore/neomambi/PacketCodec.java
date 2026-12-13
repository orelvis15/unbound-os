// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
// Formato de cable portado de freedom-mesh (BinaryProtocol.kt, GPL-3.0-or-later).
package com.neomambi.unbound.meshcore.neomambi;

import com.neomambi.unbound.meshcore.util.ByteReader;
import com.neomambi.unbound.meshcore.util.ByteWriter;
import com.neomambi.unbound.meshcore.util.WireFormatException;
import java.util.ArrayList;
import java.util.List;

/**
 * Codificador del paquete Neo Mambí (big-endian):
 * <pre>
 * v2: version(1) type(1) ttl(1) ts(8) flags(1) len(4) | v1: ... len(2)
 * sender(8) [recipient(8)] [routeCount(1) hops(N*8), solo v2] payload(len) [firma(64)]
 * </pre>
 * Se emite siempre v2; se acepta v1. len son los bytes del cable (tras comprimir).
 */
public final class PacketCodec {
    private PacketCodec() {}

    public static byte[] encode(Packet p) {
        return encode(p, true);
    }

    public static byte[] encode(Packet p, boolean compressIfBeneficial) {
        byte[] logical = p.payload();
        byte[] wirePayload = logical;
        int flags = p.flags;
        byte[] compressed = compressIfBeneficial ? PayloadCompression.maybeCompress(logical) : null;
        if (compressed != null) {
            wirePayload = compressed;
            flags |= PacketFlags.IS_COMPRESSED;
        }
        boolean v2 = p.version == ProtocolConstants.VERSION_V2;
        if (!v2 && p.version != ProtocolConstants.VERSION_V1) throw new IllegalArgumentException("versión no soportada");
        ByteWriter w = new ByteWriter(64 + wirePayload.length);
        w.u8(p.version).u8(p.type).u8(p.ttl).u64(p.timestamp).u8(flags);
        if (v2) {
            w.u32(wirePayload.length);
        } else {
            if (wirePayload.length > 0xFFFF) throw new IllegalArgumentException("payload demasiado grande para v1");
            w.u16(wirePayload.length);
        }
        w.bytes(p.sender.bytes());
        if ((flags & PacketFlags.HAS_RECIPIENT) != 0) w.bytes(p.recipient.bytes());
        if ((flags & PacketFlags.HAS_ROUTE) != 0) {
            if (!v2) throw new IllegalArgumentException("HAS_ROUTE solo en v2");
            if (p.route.size() > 255) throw new IllegalArgumentException("ruta demasiado larga");
            w.u8(p.route.size());
            for (PeerId hop : p.route) w.bytes(hop.bytes());
        }
        w.bytes(wirePayload);
        if ((flags & PacketFlags.HAS_SIGNATURE) != 0) w.bytes(p.signature());
        return w.toByteArray();
    }

    /** Como {@link #decode} pero devuelve null en vez de lanzar. */
    public static Packet tryDecode(byte[] wire, boolean unboundExtensions) {
        try {
            return decode(wire, unboundExtensions);
        } catch (WireFormatException | IllegalArgumentException e) {
            return null;
        }
    }

    /**
     * Decodifica con todas las comprobaciones de freedom-mesh: tipo conocido, TTL ≤ 15,
     * longitudes, límites por tipo antes y después de descomprimir y firma completa.
     * Con {@code unboundExtensions=false} se comporta como un nodo Neo Mambí (0x30 inválido).
     */
    public static Packet decode(byte[] wire, boolean unboundExtensions) {
        WireFormatException.check(wire.length >= ProtocolConstants.HEADER_LEN_V1, "paquete demasiado corto");
        ByteReader r = new ByteReader(wire);
        int version = r.u8();
        int type = r.u8();
        WireFormatException.check(MessageType.isKnown(type, unboundExtensions), "tipo desconocido");
        int ttl = r.u8();
        WireFormatException.check(ttl <= ProtocolConstants.MAX_TTL, "TTL fuera de rango");
        long ts = r.u64();
        int flags = r.u8();
        long len;
        if (version == ProtocolConstants.VERSION_V1) {
            len = r.u16();
        } else if (version == ProtocolConstants.VERSION_V2) {
            len = r.u32();
        } else {
            throw new WireFormatException("versión no soportada");
        }
        WireFormatException.check(len <= Integer.MAX_VALUE, "longitud negativa");
        PeerId sender = new PeerId(r.bytes(ProtocolConstants.PEER_ID_SIZE));
        PeerId recipient = null;
        if ((flags & PacketFlags.HAS_RECIPIENT) != 0) recipient = new PeerId(r.bytes(ProtocolConstants.PEER_ID_SIZE));
        List<PeerId> route = new ArrayList<>();
        if ((flags & PacketFlags.HAS_ROUTE) != 0) {
            WireFormatException.check(version == ProtocolConstants.VERSION_V2, "HAS_ROUTE en cabecera v1");
            int n = r.u8();
            WireFormatException.check(r.remaining() >= n * ProtocolConstants.PEER_ID_SIZE, "ruta truncada");
            for (int i = 0; i < n; i++) route.add(new PeerId(r.bytes(ProtocolConstants.PEER_ID_SIZE)));
        }
        WireFormatException.check(r.remaining() >= len, "payload truncado");
        int max = MessageType.maxPayload(type);
        WireFormatException.check(len <= max, "payload demasiado grande para el tipo");
        byte[] payload = r.bytes((int) len);
        if ((flags & PacketFlags.IS_COMPRESSED) != 0) {
            payload = PayloadCompression.decompress(payload, max);
        }
        byte[] sig = null;
        if ((flags & PacketFlags.HAS_SIGNATURE) != 0) sig = r.bytes(ProtocolConstants.SIGNATURE_SIZE);
        // Igual que freedom-mesh: los bytes sobrantes tras la firma se ignoran.
        return new Packet(version, type, ttl, ts, flags, sender, recipient, route, payload, sig);
    }
}
