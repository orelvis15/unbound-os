// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore.neomambi;

/** Bits de la cabecera. Los reservados no se comprueban y se conservan al retransmitir. */
public final class PacketFlags {
    private PacketFlags() {}

    public static final int HAS_RECIPIENT = 0x01;
    public static final int HAS_SIGNATURE = 0x02;
    public static final int IS_COMPRESSED = 0x04;
    public static final int HAS_ROUTE = 0x08;
}
