// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
// Valores canónicos del protocolo de Neo Mambí Mesh Chat (freedom-mesh 0.1.0).
package com.neomambi.unbound.meshcore.neomambi;

/** Constantes del formato v2 de Neo Mambí. Cambiarlas rompe la interoperabilidad. */
public final class ProtocolConstants {
    private ProtocolConstants() {}

    public static final int VERSION_V1 = 0x01;
    public static final int VERSION_V2 = 0x02;
    public static final int HEADER_LEN_V1 = 13;
    public static final int HEADER_LEN_V2 = 15;

    public static final int PEER_ID_SIZE = 8;
    public static final int SIGNATURE_SIZE = 64;
    public static final int KEY_SIZE = 32;

    public static final int DEFAULT_TTL = 7;
    public static final int MAX_TTL = 15;

    public static final int COMPRESSION_MIN = 256;
    public static final int COMPRESSION_MAX_RATIO = 1032;

    public static final int FRAGMENT_THRESHOLD = 512;
    public static final int FRAGMENT_CHUNK = 150;
    public static final long FRAGMENT_TIMEOUT_MS = 30_000L;
    public static final int FRAGMENT_MAX_ASSEMBLIES = 128;

    public static final long TIMESTAMP_PAST_TOLERANCE_MS = 120_000L;
    public static final long TIMESTAMP_FUTURE_TOLERANCE_MS = 30_000L;

    public static final int DEDUP_CAPACITY = 2048;

    public static final long ANNOUNCE_INTERVAL_MS = 10_000L;
    public static final long PEER_TIMEOUT_MS = 20_000L;
    public static final int MAX_PEERS = 512;
    public static final int MAX_NICKNAME_CHARS = 64;
    public static final String FALLBACK_NICKNAME = "Anónimo";

    public static final int MAX_FILE_TRANSFER_BYTES = 4 * 1024 * 1024;

    /** Ventana de marca temporal −120 s / +30 s aplicada a todo paquete recibido. */
    public static boolean timestampAcceptable(long packetTs, long now) {
        long drift = packetTs - now;
        return drift <= TIMESTAMP_FUTURE_TOLERANCE_MS && -drift <= TIMESTAMP_PAST_TOLERANCE_MS;
    }
}
