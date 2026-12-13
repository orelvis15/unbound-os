// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
// Máquina de estados portada de freedom-mesh (NoiseSession.kt, GPL-3.0-or-later).
package com.neomambi.unbound.meshcore.neomambi;

import com.neomambi.unbound.meshcore.crypto.CryptoException;
import com.neomambi.unbound.meshcore.crypto.RandomSource;
import com.neomambi.unbound.meshcore.crypto.X25519KeyPair;
import com.neomambi.unbound.meshcore.noise.CipherState;
import com.neomambi.unbound.meshcore.noise.HandshakePattern;
import com.neomambi.unbound.meshcore.noise.HandshakeState;
import java.util.ArrayList;
import java.util.List;

/**
 * Sesión Noise_XX con un par Neo Mambí: prólogo vacío, cargas de handshake vacías
 * (32/96/64 bytes), sin rekey. NOISE_ENCRYPTED = ChaChaPoly(ct||tag) con AD vacía y
 * sin nonce explícito: exige entrega en orden.
 */
public final class NoiseSession {
    public enum State { NONE, INITIATING, RESPONDING, ESTABLISHED, FAILED }

    private static final byte[] EMPTY = new byte[0];

    private final X25519KeyPair localStatic;
    private final RandomSource random;
    private State state = State.NONE;
    private HandshakeState handshake;
    private HandshakeState.TransportPair transport;
    private byte[] remoteStatic;
    private final List<byte[]> pending = new ArrayList<>();
    private X25519KeyPair fixedEphemeral;

    public NoiseSession(X25519KeyPair localStatic, RandomSource random) {
        this.localStatic = localStatic;
        this.random = random;
    }

    /** Solo para vectores: fija la efímera del próximo handshake. */
    public NoiseSession withFixedEphemeral(X25519KeyPair e) {
        this.fixedEphemeral = e;
        return this;
    }

    public State state() {
        return state;
    }

    public boolean isEstablished() {
        return state == State.ESTABLISHED;
    }

    public boolean isHandshaking() {
        return state == State.INITIATING || state == State.RESPONDING;
    }

    public byte[] remoteStatic() {
        return remoteStatic == null ? null : remoteStatic.clone();
    }

    private HandshakeState newHandshake(boolean initiator) {
        HandshakeState h = initiator
                ? HandshakeState.initiator(HandshakePattern.XX, EMPTY, localStatic, null, random)
                : HandshakeState.responder(HandshakePattern.XX, EMPTY, localStatic, random);
        if (fixedEphemeral != null) h.withFixedEphemeral(fixedEphemeral);
        return h;
    }

    /** Inicia como iniciador y devuelve msg1 (-> e). */
    public byte[] initiate() {
        if (state != State.NONE) throw new IllegalStateException("la sesión no está en NONE");
        handshake = newHandshake(true);
        byte[] m1 = handshake.writeMessage(EMPTY);
        state = State.INITIATING;
        return m1;
    }

    /** Resultado de procesar un NOISE_HANDSHAKE. */
    public static final class Step {
        /** Mensaje de handshake a enviar (o null). */
        public final byte[] outgoing;
        public final boolean established;
        public final boolean failed;
        /** Cargas en espera que deben cifrarse y enviarse ya. */
        public final List<byte[]> flush;

        Step(byte[] outgoing, boolean established, boolean failed, List<byte[]> flush) {
            this.outgoing = outgoing;
            this.established = established;
            this.failed = failed;
            this.flush = flush;
        }
    }

    public Step process(byte[] message) {
        try {
            switch (state) {
                case NONE: {
                    handshake = newHandshake(false);
                    handshake.readMessage(message);
                    byte[] m2 = handshake.writeMessage(EMPTY);
                    state = State.RESPONDING;
                    return new Step(m2, false, false, List.of());
                }
                case INITIATING: {
                    handshake.readMessage(message);
                    byte[] m3 = handshake.writeMessage(EMPTY);
                    return establish(m3);
                }
                case RESPONDING:
                    handshake.readMessage(message);
                    return establish(null);
                default:
                    return fail();
            }
        } catch (CryptoException | RuntimeException e) {
            return fail();
        }
    }

    private Step establish(byte[] outgoing) {
        transport = handshake.transport();
        remoteStatic = handshake.remoteStatic();
        handshake = null;
        state = State.ESTABLISHED;
        List<byte[]> flush = new ArrayList<>(pending);
        pending.clear();
        return new Step(outgoing, true, false, flush);
    }

    private Step fail() {
        state = State.FAILED;
        handshake = null;
        pending.clear();
        return new Step(null, false, true, List.of());
    }

    public boolean queuePending(byte[] plaintext) {
        if (!isHandshaking()) return false;
        pending.add(plaintext.clone());
        return true;
    }

    public byte[] encrypt(byte[] plaintext) {
        if (!isEstablished()) throw new IllegalStateException("sesión no establecida");
        return transport.send.encryptWithAd(EMPTY, plaintext);
    }

    public byte[] decrypt(byte[] ciphertext) throws CryptoException {
        if (!isEstablished()) throw new IllegalStateException("sesión no establecida");
        return transport.receive.decryptWithAd(EMPTY, ciphertext);
    }

    /** Acceso para pruebas: CipherState de envío. */
    CipherState sendCipher() {
        return transport.send;
    }
}
