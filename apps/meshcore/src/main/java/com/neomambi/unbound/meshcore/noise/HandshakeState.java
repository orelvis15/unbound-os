// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore.noise;

import com.neomambi.unbound.meshcore.crypto.Crypto;
import com.neomambi.unbound.meshcore.crypto.CryptoException;
import com.neomambi.unbound.meshcore.crypto.RandomSource;
import com.neomambi.unbound.meshcore.crypto.X25519KeyPair;
import com.neomambi.unbound.meshcore.util.ByteWriter;
import java.util.Arrays;

/**
 * HandshakeState de Noise (§5.3) para Noise_XX / Noise_X _25519_ChaChaPoly_SHA256.
 * Compatible con freedom-mesh: el prólogo vacío también se mezcla (MixHash("")).
 */
public final class HandshakeState {
    public static final int MAX_MESSAGE = 65535;
    private static final int DHLEN = 32;

    private final HandshakePattern pattern;
    private final boolean initiator;
    private final SymmetricState ss;
    private final X25519KeyPair s;
    private final RandomSource random;
    private X25519KeyPair e;
    private X25519KeyPair fixedEphemeral;
    private byte[] rs;
    private byte[] re;
    private int index;
    private CipherState[] split;

    private HandshakeState(HandshakePattern pattern, boolean initiator, byte[] prologue,
                           X25519KeyPair s, byte[] rs, RandomSource random) {
        this.pattern = pattern;
        this.initiator = initiator;
        this.s = s;
        this.rs = rs == null ? null : rs.clone();
        this.random = random;
        this.ss = new SymmetricState(pattern.protocolName());
        ss.mixHash(prologue == null ? new byte[0] : prologue);
        if (pattern.responderStaticPremessage) {
            byte[] responderStatic = initiator ? this.rs : s.publicKey();
            if (responderStatic == null) throw new IllegalArgumentException("el patrón requiere la estática del respondedor");
            ss.mixHash(responderStatic);
        }
    }

    public static HandshakeState initiator(HandshakePattern p, byte[] prologue, X25519KeyPair s,
                                           byte[] remoteStatic, RandomSource random) {
        return new HandshakeState(p, true, prologue, s, remoteStatic, random);
    }

    public static HandshakeState responder(HandshakePattern p, byte[] prologue, X25519KeyPair s,
                                           RandomSource random) {
        return new HandshakeState(p, false, prologue, s, null, random);
    }

    /** Fija la efímera (solo vectores de prueba). Debe llamarse antes del token "e". */
    public HandshakeState withFixedEphemeral(X25519KeyPair ephemeral) {
        this.fixedEphemeral = ephemeral;
        return this;
    }

    public boolean isInitiator() {
        return initiator;
    }

    public boolean isFinished() {
        return index >= pattern.messages.size();
    }

    /** true si el siguiente mensaje lo escribe este lado. */
    public boolean isMyTurn() {
        return !isFinished() && ((index % 2 == 0) == initiator);
    }

    public byte[] remoteStatic() {
        return rs == null ? null : rs.clone();
    }

    public byte[] handshakeHash() {
        return ss.handshakeHash();
    }

    public byte[] writeMessage(byte[] payload) {
        if (!isMyTurn()) throw new IllegalStateException("no es el turno de escribir");
        ByteWriter w = new ByteWriter(128 + payload.length);
        try {
            for (HandshakePattern.Token t : pattern.messages.get(index)) {
                switch (t) {
                    case E:
                        if (e != null) throw new IllegalStateException("efímera ya fijada");
                        e = fixedEphemeral != null ? fixedEphemeral : X25519KeyPair.generate(random);
                        byte[] epub = e.publicKey();
                        w.bytes(epub);
                        ss.mixHash(epub);
                        break;
                    case S:
                        w.bytes(ss.encryptAndHash(s.publicKey()));
                        break;
                    default:
                        dh(t);
                }
            }
        } catch (CryptoException ex) {
            throw new IllegalStateException("DH inválido al escribir", ex);
        }
        w.bytes(ss.encryptAndHash(payload));
        index++;
        if (isFinished()) split = ss.split();
        byte[] out = w.toByteArray();
        if (out.length > MAX_MESSAGE) throw new IllegalArgumentException("mensaje Noise demasiado largo");
        return out;
    }

    /** Procesa un mensaje entrante y devuelve su carga. Lanza si el mensaje es inválido. */
    public byte[] readMessage(byte[] message) throws CryptoException {
        if (isFinished() || isMyTurn()) throw new IllegalStateException("no es el turno de leer");
        if (message.length > MAX_MESSAGE) throw new CryptoException("mensaje Noise demasiado largo");
        int pos = 0;
        for (HandshakePattern.Token t : pattern.messages.get(index)) {
            switch (t) {
                case E:
                    if (message.length - pos < DHLEN) throw new CryptoException("token e truncado");
                    re = Arrays.copyOfRange(message, pos, pos + DHLEN);
                    pos += DHLEN;
                    ss.mixHash(re);
                    break;
                case S: {
                    int len = ss.hasKey() ? DHLEN + Crypto.TAG_SIZE : DHLEN;
                    if (message.length - pos < len) throw new CryptoException("token s truncado");
                    byte[] ct = Arrays.copyOfRange(message, pos, pos + len);
                    pos += len;
                    rs = ss.decryptAndHash(ct);
                    break;
                }
                default:
                    dh(t);
            }
        }
        byte[] payload = ss.decryptAndHash(Arrays.copyOfRange(message, pos, message.length));
        index++;
        if (isFinished()) split = ss.split();
        return payload;
    }

    private void dh(HandshakePattern.Token t) throws CryptoException {
        byte[] priv;
        byte[] pub;
        switch (t) {
            case EE:
                priv = e.privateKey();
                pub = re;
                break;
            case ES:
                priv = initiator ? e.privateKey() : s.privateKey();
                pub = initiator ? rs : re;
                break;
            case SE:
                priv = initiator ? s.privateKey() : e.privateKey();
                pub = initiator ? re : rs;
                break;
            case SS:
                priv = s.privateKey();
                pub = rs;
                break;
            default:
                throw new IllegalStateException();
        }
        if (pub == null) throw new CryptoException("falta clave remota para " + t);
        ss.mixKey(Crypto.x25519(priv, pub));
    }

    /** Par de transporte según el rol: el iniciador envía con c1 y recibe con c2. */
    public TransportPair transport() {
        if (split == null) throw new IllegalStateException("handshake no terminado");
        return initiator ? new TransportPair(split[0], split[1]) : new TransportPair(split[1], split[0]);
    }

    /** Pareja de CipherState de transporte. */
    public static final class TransportPair {
        public final CipherState send;
        public final CipherState receive;

        public TransportPair(CipherState send, CipherState receive) {
            this.send = send;
            this.receive = receive;
        }
    }
}
