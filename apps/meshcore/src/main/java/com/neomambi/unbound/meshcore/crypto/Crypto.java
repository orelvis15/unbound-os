// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore.crypto;

import org.bouncycastle.crypto.InvalidCipherTextException;
import org.bouncycastle.crypto.digests.SHA256Digest;
import org.bouncycastle.crypto.generators.HKDFBytesGenerator;
import org.bouncycastle.crypto.macs.HMac;
import org.bouncycastle.crypto.modes.ChaCha20Poly1305;
import org.bouncycastle.crypto.params.AEADParameters;
import org.bouncycastle.crypto.params.Ed25519PrivateKeyParameters;
import org.bouncycastle.crypto.params.Ed25519PublicKeyParameters;
import org.bouncycastle.crypto.params.HKDFParameters;
import org.bouncycastle.crypto.params.KeyParameter;
import org.bouncycastle.crypto.signers.Ed25519Signer;
import org.bouncycastle.math.ec.rfc7748.X25519;

/**
 * Fachada única sobre la API ligera de BouncyCastle. Aquí no se implementa
 * ninguna primitiva: solo se adaptan las de BouncyCastle a arrays de bytes.
 */
public final class Crypto {
    public static final int KEY_SIZE = 32;
    public static final int TAG_SIZE = 16;
    public static final int NONCE_SIZE = 12;
    public static final int SIGNATURE_SIZE = 64;

    private Crypto() {}

    // ---- Hash y MAC ----

    public static byte[] sha256(byte[]... parts) {
        SHA256Digest d = new SHA256Digest();
        for (byte[] p : parts) d.update(p, 0, p.length);
        byte[] out = new byte[32];
        d.doFinal(out, 0);
        return out;
    }

    public static byte[] hmacSha256(byte[] key, byte[]... parts) {
        HMac mac = new HMac(new SHA256Digest());
        mac.init(new KeyParameter(key));
        for (byte[] p : parts) mac.update(p, 0, p.length);
        byte[] out = new byte[32];
        mac.doFinal(out, 0);
        return out;
    }

    /** HKDF-SHA-256 (RFC 5869). */
    public static byte[] hkdf(byte[] ikm, byte[] salt, byte[] info, int length) {
        HKDFBytesGenerator g = new HKDFBytesGenerator(new SHA256Digest());
        g.init(new HKDFParameters(ikm, salt, info));
        byte[] out = new byte[length];
        g.generateBytes(out, 0, length);
        return out;
    }

    // ---- X25519 ----

    public static byte[] x25519PublicKey(byte[] privateKey) {
        requireLength(privateKey, KEY_SIZE, "clave privada X25519");
        byte[] pub = new byte[KEY_SIZE];
        X25519.scalarMultBase(privateKey, 0, pub, 0);
        return pub;
    }

    /**
     * Acuerdo X25519. Rechaza el resultado todo ceros (punto de orden bajo), como
     * permite la especificación de Noise; un par legítimo nunca lo produce.
     */
    public static byte[] x25519(byte[] privateKey, byte[] publicKey) throws CryptoException {
        requireLength(privateKey, KEY_SIZE, "clave privada X25519");
        requireLength(publicKey, KEY_SIZE, "clave pública X25519");
        byte[] out = new byte[KEY_SIZE];
        if (!X25519.calculateAgreement(privateKey, 0, publicKey, 0, out, 0)) {
            throw new CryptoException("X25519: clave pública de orden bajo");
        }
        return out;
    }

    // ---- Ed25519 ----

    public static byte[] ed25519PublicKey(byte[] seed) {
        requireLength(seed, KEY_SIZE, "semilla Ed25519");
        return new Ed25519PrivateKeyParameters(seed, 0).generatePublicKey().getEncoded();
    }

    public static byte[] ed25519Sign(byte[] seed, byte[] message) {
        requireLength(seed, KEY_SIZE, "semilla Ed25519");
        Ed25519Signer s = new Ed25519Signer();
        s.init(true, new Ed25519PrivateKeyParameters(seed, 0));
        s.update(message, 0, message.length);
        return s.generateSignature();
    }

    /** Nunca lanza: cualquier anomalía (clave o firma mal formadas) devuelve false. */
    public static boolean ed25519Verify(byte[] publicKey, byte[] message, byte[] signature) {
        if (publicKey == null || publicKey.length != KEY_SIZE) return false;
        if (signature == null || signature.length != SIGNATURE_SIZE) return false;
        try {
            Ed25519Signer v = new Ed25519Signer();
            v.init(false, new Ed25519PublicKeyParameters(publicKey, 0));
            v.update(message, 0, message.length);
            return v.verifySignature(signature);
        } catch (RuntimeException e) {
            return false;
        }
    }

    // ---- ChaCha20-Poly1305 (RFC 8439) ----

    public static byte[] chachaPolySeal(byte[] key, byte[] nonce, byte[] ad, byte[] plaintext) {
        try {
            return aead(true, key, nonce, ad, plaintext);
        } catch (InvalidCipherTextException e) {
            throw new IllegalStateException("cifrado AEAD imposible", e);
        }
    }

    public static byte[] chachaPolyOpen(byte[] key, byte[] nonce, byte[] ad, byte[] ciphertext)
            throws CryptoException {
        if (ciphertext.length < TAG_SIZE) throw new CryptoException("texto cifrado más corto que la etiqueta");
        try {
            return aead(false, key, nonce, ad, ciphertext);
        } catch (InvalidCipherTextException e) {
            throw new CryptoException("etiqueta AEAD inválida", e);
        }
    }

    private static byte[] aead(boolean encrypt, byte[] key, byte[] nonce, byte[] ad, byte[] input)
            throws InvalidCipherTextException {
        requireLength(key, KEY_SIZE, "clave AEAD");
        requireLength(nonce, NONCE_SIZE, "nonce AEAD");
        ChaCha20Poly1305 c = new ChaCha20Poly1305();
        c.init(encrypt, new AEADParameters(new KeyParameter(key), TAG_SIZE * 8, nonce, ad));
        byte[] out = new byte[c.getOutputSize(input.length)];
        int n = c.processBytes(input, 0, input.length, out, 0);
        n += c.doFinal(out, n);
        if (n != out.length) {
            byte[] trimmed = new byte[n];
            System.arraycopy(out, 0, trimmed, 0, n);
            return trimmed;
        }
        return out;
    }

    private static void requireLength(byte[] b, int len, String what) {
        if (b == null || b.length != len) {
            throw new IllegalArgumentException(what + " debe tener " + len + " bytes");
        }
    }
}
