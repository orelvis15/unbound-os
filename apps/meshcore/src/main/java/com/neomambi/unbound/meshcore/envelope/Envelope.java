// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore.envelope;

import com.neomambi.unbound.meshcore.util.ByteReader;
import com.neomambi.unbound.meshcore.util.ByteWriter;
import com.neomambi.unbound.meshcore.util.Hex;
import com.neomambi.unbound.meshcore.util.WireFormatException;
import java.nio.charset.StandardCharsets;
import java.util.Arrays;

/**
 * Sobre opaco de entrega diferida (serialización canónica v1, ver EXTENSION.md):
 * <pre>
 * cabecera inmutable (autenticada como prólogo Noise):
 *   u8 version=1 | id(16) | destino(16) | u64 expires_ms | u8 max_hops
 * campo mutable (fuera de la autenticación):
 *   u8 hops_left
 * u16 ct_len (≤ 16384) | ct (mensaje Noise_X)
 * </pre>
 */
public final class Envelope {
    public static final int VERSION = 1;
    public static final int ID_SIZE = 16;
    public static final int TOKEN_SIZE = 16;
    public static final int HEADER_SIZE = 1 + ID_SIZE + TOKEN_SIZE + 8 + 1;
    public static final int MAX_CIPHERTEXT = 16 * 1024;
    public static final int MAX_HOPS = 4;
    public static final long MAX_LIFETIME_MS = 24L * 3600 * 1000;
    public static final int MAX_ENCODED = HEADER_SIZE + 1 + 2 + MAX_CIPHERTEXT;
    static final byte[] PROLOGUE_LABEL = "unbound/envelope/v1\0".getBytes(StandardCharsets.US_ASCII);

    private final byte[] id;
    private final byte[] token;
    public final long expiresAt;
    public final int maxHops;
    public final int hopsLeft;
    private final byte[] ciphertext;

    public Envelope(byte[] id, byte[] token, long expiresAt, int maxHops, int hopsLeft, byte[] ciphertext) {
        if (id.length != ID_SIZE || token.length != TOKEN_SIZE) throw new IllegalArgumentException("id/destino de 16 bytes");
        if (maxHops < 1 || maxHops > MAX_HOPS) throw new IllegalArgumentException("max_hops fuera de 1..4");
        if (hopsLeft < 0 || hopsLeft > 255) throw new IllegalArgumentException("hops_left fuera de rango");
        if (ciphertext.length > MAX_CIPHERTEXT) throw new IllegalArgumentException("texto cifrado > 16 KiB");
        this.id = id.clone();
        this.token = token.clone();
        this.expiresAt = expiresAt;
        this.maxHops = maxHops;
        this.hopsLeft = hopsLeft;
        this.ciphertext = ciphertext.clone();
    }

    public byte[] id() {
        return id.clone();
    }

    public String idHex() {
        return Hex.encode(id);
    }

    public byte[] token() {
        return token.clone();
    }

    public byte[] ciphertext() {
        return ciphertext.clone();
    }

    public int ciphertextLength() {
        return ciphertext.length;
    }

    public Envelope withHopsLeft(int h) {
        return new Envelope(id, token, expiresAt, maxHops, h, ciphertext);
    }

    /** Cabecera inmutable, en su forma canónica. */
    public static byte[] header(byte[] id, byte[] token, long expiresAt, int maxHops) {
        return new ByteWriter(HEADER_SIZE).u8(VERSION).bytes(id).bytes(token).u64(expiresAt).u8(maxHops).toByteArray();
    }

    public byte[] header() {
        return header(id, token, expiresAt, maxHops);
    }

    /** Prólogo Noise = etiqueta de dominio || cabecera inmutable. */
    public static byte[] prologue(byte[] header) {
        byte[] out = Arrays.copyOf(PROLOGUE_LABEL, PROLOGUE_LABEL.length + header.length);
        System.arraycopy(header, 0, out, PROLOGUE_LABEL.length, header.length);
        return out;
    }

    public byte[] encode() {
        return new ByteWriter(HEADER_SIZE + 3 + ciphertext.length).bytes(header()).u8(hopsLeft).u16(ciphertext.length)
                .bytes(ciphertext).toByteArray();
    }

    public int encodedLength() {
        return HEADER_SIZE + 3 + ciphertext.length;
    }

    /**
     * Decodificación estructural. Comprueba versión, max_hops, la longitud declarada
     * (≤ 16 KiB y exacta) antes de reservar memoria. La caducidad y los saltos
     * restantes los valida la política del nodo.
     */
    public static Envelope decode(byte[] bytes) {
        WireFormatException.check(bytes.length >= HEADER_SIZE + 3, "sobre truncado");
        WireFormatException.check(bytes.length <= MAX_ENCODED, "sobre demasiado grande");
        ByteReader r = new ByteReader(bytes);
        WireFormatException.check(r.u8() == VERSION, "versión de sobre desconocida");
        byte[] id = r.bytes(ID_SIZE);
        byte[] token = r.bytes(TOKEN_SIZE);
        long expires = r.u64();
        int maxHops = r.u8();
        WireFormatException.check(maxHops >= 1 && maxHops <= MAX_HOPS, "max_hops inválido");
        int hopsLeft = r.u8();
        int ctLen = r.u16();
        WireFormatException.check(ctLen <= MAX_CIPHERTEXT, "texto cifrado > 16 KiB");
        WireFormatException.check(ctLen == r.remaining(), "longitud del texto cifrado incoherente");
        return new Envelope(id, token, expires, maxHops, hopsLeft, r.bytes(ctLen));
    }
}
