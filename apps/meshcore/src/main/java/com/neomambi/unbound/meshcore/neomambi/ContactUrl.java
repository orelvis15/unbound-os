// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
// Formato portado de freedom-mesh (ContactShareUrl.kt, GPL-3.0-or-later).
package com.neomambi.unbound.meshcore.neomambi;

import com.neomambi.unbound.meshcore.util.Bytes;
import com.neomambi.unbound.meshcore.util.Hex;
import java.io.ByteArrayOutputStream;
import java.util.Arrays;
import java.util.LinkedHashMap;
import java.util.Locale;
import java.util.Map;

/**
 * Tarjeta de contacto para QR:
 * {@code neomambi://contact?p=<peerId16>&f=<huella64>[&n=<apodo>][&np=<noise64>][&sp=<firma64>]}.
 *
 * <p>La codificación reproduce la de freedom-mesh byte a byte, incluida su
 * peculiaridad: los bytes UTF-8 ≥ 0x80 que en Latin-1 son letras se emiten sin
 * escapar. A diferencia de freedom-mesh, {@link #parseVerified} exige np y
 * comprueba que p = SHA-256(np)[0..8] y f = SHA-256(np).
 */
public final class ContactUrl {
    public static final String SCHEME = "neomambi://contact";

    public final String peerIdHex;
    public final String fingerprintHex;
    public final String nickname;
    public final String noiseKeyHex;
    public final String signingKeyHex;

    private ContactUrl(String p, String f, String n, String np, String sp) {
        this.peerIdHex = p;
        this.fingerprintHex = f;
        this.nickname = n;
        this.noiseKeyHex = np;
        this.signingKeyHex = sp;
    }

    /** Construye la tarjeta propia a partir de las claves públicas. */
    public static ContactUrl of(byte[] noisePublicKey, byte[] signingPublicKey, String nickname) {
        byte[] fp = PeerId.fingerprint(noisePublicKey);
        return new ContactUrl(Hex.encode(Arrays.copyOf(fp, 8)), Hex.encode(fp), nickname == null ? "" : nickname,
                Hex.encode(noisePublicKey), signingPublicKey == null ? null : Hex.encode(signingPublicKey));
    }

    public String encode() {
        StringBuilder sb = new StringBuilder(SCHEME);
        sb.append("?p=").append(peerIdHex).append("&f=").append(fingerprintHex);
        if (!isBlankKotlin(nickname)) sb.append("&n=").append(percentEncode(nickname));
        if (noiseKeyHex != null) sb.append("&np=").append(noiseKeyHex);
        if (signingKeyHex != null) sb.append("&sp=").append(signingKeyHex);
        return sb.toString();
    }

    /** Análisis tolerante, como freedom-mesh (sin comprobaciones cruzadas). null si no es válida. */
    public static ContactUrl parse(String input) {
        if (input == null) return null;
        String t = input.strip();
        if (!t.startsWith(SCHEME + "?")) return null;
        Map<String, String> params = new LinkedHashMap<>();
        for (String pair : t.substring(SCHEME.length() + 1).split("&", -1)) {
            int eq = pair.indexOf('=');
            if (eq <= 0) continue;
            params.put(pair.substring(0, eq), percentDecode(pair.substring(eq + 1)));
        }
        String p = lower(params.get("p"));
        String f = lower(params.get("f"));
        String np = lower(params.get("np"));
        String sp = lower(params.get("sp"));
        if (!Hex.isHex(p, 16) || !Hex.isHex(f, 64)) return null;
        if (np != null && !Hex.isHex(np, 64)) return null;
        if (sp != null && !Hex.isHex(sp, 64)) return null;
        String n = params.getOrDefault("n", "");
        return new ContactUrl(p, f, n, np, sp);
    }

    /**
     * Análisis estricto de Unbound: exige la clave Noise y comprueba las tres
     * derivaciones. Devuelve null si algo no cuadra (QR alterado o incompleto).
     */
    public static ContactUrl parseVerified(String input) {
        ContactUrl c = parse(input);
        if (c == null || c.noiseKeyHex == null) return null;
        byte[] fp = PeerId.fingerprint(Hex.decode(c.noiseKeyHex));
        if (!Hex.encode(fp).equals(c.fingerprintHex)) return null;
        if (!Hex.encode(Arrays.copyOf(fp, 8)).equals(c.peerIdHex)) return null;
        return c;
    }

    public byte[] noiseKey() {
        return noiseKeyHex == null ? null : Hex.decode(noiseKeyHex);
    }

    public byte[] signingKey() {
        return signingKeyHex == null ? null : Hex.decode(signingKeyHex);
    }

    private static String lower(String s) {
        return s == null ? null : s.toLowerCase(Locale.ROOT);
    }

    /** isBlank() de Kotlin: espacios según isWhitespace o isSpaceChar. */
    private static boolean isBlankKotlin(String s) {
        for (int i = 0; i < s.length(); i++) {
            char c = s.charAt(i);
            if (!Character.isWhitespace(c) && !Character.isSpaceChar(c)) return false;
        }
        return true;
    }

    static String percentEncode(String value) {
        StringBuilder sb = new StringBuilder();
        for (byte by : Bytes.utf8(value)) {
            int b = by & 0xFF;
            char c = (char) b;
            if (Character.isLetterOrDigit(c) || c == '-' || c == '_' || c == '.' || c == '~') {
                sb.append(c);
            } else {
                sb.append('%').append(String.format(Locale.ROOT, "%02X", b));
            }
        }
        return sb.toString();
    }

    static String percentDecode(String value) {
        ByteArrayOutputStream out = new ByteArrayOutputStream(value.length());
        int i = 0;
        while (i < value.length()) {
            char c = value.charAt(i);
            if (c == '%' && i + 2 < value.length()) {
                int hi = Character.digit(value.charAt(i + 1), 16);
                int lo = Character.digit(value.charAt(i + 2), 16);
                if (hi < 0 || lo < 0) return value;
                out.write((hi << 4) | lo);
                i += 3;
            } else if (c == '+') {
                out.write(' ');
                i++;
            } else {
                out.write((byte) c);
                i++;
            }
        }
        return Bytes.fromUtf8(out.toByteArray());
    }
}
