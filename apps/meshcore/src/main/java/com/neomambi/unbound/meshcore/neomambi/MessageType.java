// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore.neomambi;

/** Tipos de paquete. Los valores son parte del protocolo de cable. */
public final class MessageType {
    private MessageType() {}

    public static final int ANNOUNCE = 0x01;
    public static final int MESSAGE = 0x02;
    public static final int LEAVE = 0x03;
    public static final int NOISE_HANDSHAKE = 0x10;
    public static final int NOISE_ENCRYPTED = 0x11;
    public static final int FRAGMENT = 0x20;
    public static final int REQUEST_SYNC = 0x21;
    public static final int FILE_TRANSFER = 0x22;
    /**
     * Extensión de Unbound (versionada, ver EXTENSION.md). Los nodos Neo Mambí
     * actuales no la conocen: la descartan al decodificar y no la retransmiten.
     */
    public static final int UNBOUND_ENVELOPE = 0x30;

    /** Tipos que entiende freedom-mesh 0.1.0. */
    public static boolean isNeoMambi(int t) {
        switch (t) {
            case ANNOUNCE: case MESSAGE: case LEAVE: case NOISE_HANDSHAKE: case NOISE_ENCRYPTED:
            case FRAGMENT: case REQUEST_SYNC: case FILE_TRANSFER:
                return true;
            default:
                return false;
        }
    }

    public static boolean isKnown(int t, boolean unboundExtensions) {
        return isNeoMambi(t) || (unboundExtensions && t == UNBOUND_ENVELOPE);
    }

    /** Contenido de usuario que puede ir en claro (y por tanto firmado). */
    public static boolean isPlainContent(int t) {
        return t == MESSAGE || t == FILE_TRANSFER;
    }

    /** Límite del payload lógico (descomprimido) aceptado al recibir. */
    public static int maxPayload(int t) {
        switch (t) {
            case FILE_TRANSFER:
            case NOISE_ENCRYPTED:
                return ProtocolConstants.MAX_FILE_TRANSFER_BYTES + 64 * 1024;
            case MESSAGE:
                return 64 * 1024;
            case FRAGMENT:
                return 4 * 1024 + 13;
            case UNBOUND_ENVELOPE:
                return 20 * 1024;
            default:
                return 8 * 1024;
        }
    }

    /** Límite de bytes codificados de un original reconstruido a partir de fragmentos. */
    public static int maxEncoded(int t) {
        return maxPayload(t) + ProtocolConstants.HEADER_LEN_V2 + 2 * ProtocolConstants.PEER_ID_SIZE
                + 1 + 255 * ProtocolConstants.PEER_ID_SIZE + ProtocolConstants.SIGNATURE_SIZE;
    }
}
