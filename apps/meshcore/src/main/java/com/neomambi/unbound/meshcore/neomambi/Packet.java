// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore.neomambi;

import com.neomambi.unbound.meshcore.crypto.Crypto;
import com.neomambi.unbound.meshcore.util.ByteWriter;
import java.util.Arrays;
import java.util.Collections;
import java.util.List;

/**
 * Paquete de malla con payload lógico (descomprimido). La conversión a bytes la
 * hace {@link PacketCodec}. Inmutable.
 */
public final class Packet {
    public final int version;
    public final int type;
    public final int ttl;
    public final long timestamp;
    /** Banderas sin IS_COMPRESSED (la compresión es solo del cable). */
    public final int flags;
    public final PeerId sender;
    public final PeerId recipient;
    public final List<PeerId> route;
    private final byte[] payload;
    private final byte[] signature;

    public Packet(int version, int type, int ttl, long timestamp, int flags, PeerId sender,
                  PeerId recipient, List<PeerId> route, byte[] payload, byte[] signature) {
        this.version = version;
        this.type = type;
        this.ttl = ttl;
        this.timestamp = timestamp;
        int f = flags & 0xFF & ~PacketFlags.IS_COMPRESSED;
        if (recipient != null) f |= PacketFlags.HAS_RECIPIENT;
        if (signature != null) f |= PacketFlags.HAS_SIGNATURE;
        if (route != null && !route.isEmpty()) f |= PacketFlags.HAS_ROUTE;
        if ((f & PacketFlags.HAS_RECIPIENT) != 0 && recipient == null) {
            throw new IllegalArgumentException("HAS_RECIPIENT sin destinatario");
        }
        if ((f & PacketFlags.HAS_SIGNATURE) != 0 && signature == null) {
            throw new IllegalArgumentException("HAS_SIGNATURE sin firma");
        }
        if (signature != null && signature.length != ProtocolConstants.SIGNATURE_SIZE) {
            throw new IllegalArgumentException("firma de 64 bytes");
        }
        this.flags = f;
        this.sender = java.util.Objects.requireNonNull(sender, "sender");
        this.recipient = recipient;
        this.route = route == null ? Collections.emptyList() : List.copyOf(route);
        this.payload = payload.clone();
        this.signature = signature == null ? null : signature.clone();
    }

    public static Packet broadcast(int type, PeerId sender, byte[] payload, int ttl, long ts) {
        return new Packet(ProtocolConstants.VERSION_V2, type, ttl, ts, 0, sender, null, null, payload, null);
    }

    public static Packet directed(int type, PeerId sender, PeerId recipient, byte[] payload, int ttl, long ts) {
        return new Packet(ProtocolConstants.VERSION_V2, type, ttl, ts, PacketFlags.HAS_RECIPIENT, sender, recipient,
                null, payload, null);
    }

    public byte[] payload() {
        return payload.clone();
    }

    public int payloadLength() {
        return payload.length;
    }

    public byte[] signature() {
        return signature == null ? null : signature.clone();
    }

    public boolean hasRecipient() {
        return recipient != null;
    }

    public boolean isBroadcast() {
        return recipient == null;
    }

    public Packet withTtl(int newTtl) {
        return new Packet(version, type, newTtl, timestamp, flags, sender, recipient, route, payload, signature);
    }

    /** Con {@code null} devuelve la versión sin firmar (para recalcular el preimage). */
    public Packet withSignature(byte[] sig) {
        int f = sig == null ? flags & ~PacketFlags.HAS_SIGNATURE : flags | PacketFlags.HAS_SIGNATURE;
        return new Packet(version, type, ttl, timestamp, f, sender, recipient, route, payload, sig);
    }

    /** packetId = SHA-256(type || sender || ts u64 || payload lógico)[0..16]. */
    public byte[] packetId() {
        byte[] head = new ByteWriter(17).u8(type).bytes(sender.bytes()).u64(timestamp).toByteArray();
        return Arrays.copyOf(Crypto.sha256(head, payload), 16);
    }

    @Override
    public boolean equals(Object o) {
        if (!(o instanceof Packet)) return false;
        Packet p = (Packet) o;
        return version == p.version && type == p.type && ttl == p.ttl && timestamp == p.timestamp
                && flags == p.flags && sender.equals(p.sender) && java.util.Objects.equals(recipient, p.recipient)
                && route.equals(p.route) && Arrays.equals(payload, p.payload) && Arrays.equals(signature, p.signature);
    }

    @Override
    public int hashCode() {
        return Arrays.hashCode(payload) * 31 + type;
    }
}
