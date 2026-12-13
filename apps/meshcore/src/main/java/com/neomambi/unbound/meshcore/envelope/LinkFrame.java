// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore.envelope;

import com.neomambi.unbound.meshcore.util.ByteReader;
import com.neomambi.unbound.meshcore.util.ByteWriter;
import com.neomambi.unbound.meshcore.util.WireFormatException;
import java.util.ArrayList;
import java.util.List;

/**
 * Tramas de enlace de la extensión (payload del paquete 0x30, salto único, TTL 1):
 * <pre>
 * u8 ext_version=1 | u8 subtipo
 *  0x01 OFFER    u8 n | n × (id 16 | destino 16 | u16 ct_len | u64 expires | u8 hops_left)
 *  0x02 REQUEST  u8 n | n × id 16
 *  0x03 ENVELOPE sobre canónico
 *  0x04 HOP_ACK  u8 n | n × (id 16 | u8 código)
 * </pre>
 */
public final class LinkFrame {
    public static final int EXT_VERSION = 1;
    public static final int OFFER = 0x01;
    public static final int REQUEST = 0x02;
    public static final int ENVELOPE = 0x03;
    public static final int HOP_ACK = 0x04;

    public static final int ACK_ACCEPTED = 0;
    public static final int ACK_DUPLICATE = 1;
    public static final int ACK_REJECTED_POLICY = 2;
    public static final int ACK_REJECTED_INVALID = 3;

    public static final int MAX_ITEMS = 8;

    public final int subtype;
    public final List<OfferEntry> offers;
    public final List<byte[]> ids;
    public final List<int[]> ackCodes;
    public final Envelope envelope;

    private LinkFrame(int subtype, List<OfferEntry> offers, List<byte[]> ids, List<int[]> ackCodes, Envelope envelope) {
        this.subtype = subtype;
        this.offers = offers;
        this.ids = ids;
        this.ackCodes = ackCodes;
        this.envelope = envelope;
    }

    /** Entrada de una oferta: lo que un vecino necesita para decidir si pide el sobre. */
    public static final class OfferEntry {
        public final byte[] id;
        public final byte[] token;
        public final int ciphertextLength;
        public final long expiresAt;
        public final int hopsLeft;

        public OfferEntry(byte[] id, byte[] token, int ciphertextLength, long expiresAt, int hopsLeft) {
            this.id = id.clone();
            this.token = token.clone();
            this.ciphertextLength = ciphertextLength;
            this.expiresAt = expiresAt;
            this.hopsLeft = hopsLeft;
        }
    }

    public static byte[] offer(List<OfferEntry> entries) {
        check(entries.size());
        ByteWriter w = new ByteWriter().u8(EXT_VERSION).u8(OFFER).u8(entries.size());
        for (OfferEntry e : entries) {
            w.bytes(e.id).bytes(e.token).u16(e.ciphertextLength).u64(e.expiresAt).u8(e.hopsLeft);
        }
        return w.toByteArray();
    }

    public static byte[] request(List<byte[]> ids) {
        check(ids.size());
        ByteWriter w = new ByteWriter().u8(EXT_VERSION).u8(REQUEST).u8(ids.size());
        for (byte[] id : ids) w.bytes(id);
        return w.toByteArray();
    }

    public static byte[] envelope(Envelope e) {
        return new ByteWriter(e.encodedLength() + 2).u8(EXT_VERSION).u8(ENVELOPE).bytes(e.encode()).toByteArray();
    }

    /** acks: pares {id, código}. */
    public static byte[] hopAck(List<byte[]> ids, List<Integer> codes) {
        check(ids.size());
        ByteWriter w = new ByteWriter().u8(EXT_VERSION).u8(HOP_ACK).u8(ids.size());
        for (int i = 0; i < ids.size(); i++) w.bytes(ids.get(i)).u8(codes.get(i));
        return w.toByteArray();
    }

    private static void check(int n) {
        if (n < 1 || n > MAX_ITEMS) throw new IllegalArgumentException("entre 1 y " + MAX_ITEMS + " elementos");
    }

    public static LinkFrame decode(byte[] payload) {
        ByteReader r = new ByteReader(payload);
        WireFormatException.check(r.u8() == EXT_VERSION, "versión de extensión desconocida");
        int sub = r.u8();
        switch (sub) {
            case OFFER: {
                int n = r.u8();
                WireFormatException.check(n >= 1 && n <= MAX_ITEMS && r.remaining() == n * 43, "OFFER mal formado");
                List<OfferEntry> list = new ArrayList<>(n);
                for (int i = 0; i < n; i++) {
                    list.add(new OfferEntry(r.bytes(16), r.bytes(16), r.u16(), r.u64(), r.u8()));
                }
                return new LinkFrame(sub, list, List.of(), List.of(), null);
            }
            case REQUEST: {
                int n = r.u8();
                WireFormatException.check(n >= 1 && n <= MAX_ITEMS && r.remaining() == n * 16, "REQUEST mal formado");
                List<byte[]> ids = new ArrayList<>(n);
                for (int i = 0; i < n; i++) ids.add(r.bytes(16));
                return new LinkFrame(sub, List.of(), ids, List.of(), null);
            }
            case ENVELOPE:
                return new LinkFrame(sub, List.of(), List.of(), List.of(), Envelope.decode(r.rest()));
            case HOP_ACK: {
                int n = r.u8();
                WireFormatException.check(n >= 1 && n <= MAX_ITEMS && r.remaining() == n * 17, "HOP_ACK mal formado");
                List<byte[]> ids = new ArrayList<>(n);
                List<int[]> codes = new ArrayList<>(n);
                for (int i = 0; i < n; i++) {
                    ids.add(r.bytes(16));
                    codes.add(new int[] {r.u8()});
                }
                return new LinkFrame(sub, List.of(), ids, codes, null);
            }
            default:
                throw new WireFormatException("subtipo de extensión desconocido");
        }
    }
}
