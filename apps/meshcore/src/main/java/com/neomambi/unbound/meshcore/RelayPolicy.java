// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore;

import com.neomambi.unbound.meshcore.util.ByteReader;
import com.neomambi.unbound.meshcore.util.ByteWriter;

/**
 * Consentimiento de relé: desactivado por defecto, con cuota y vencimiento,
 * revocable. Se suspende por debajo del umbral de batería salvo que el usuario lo permita.
 */
final class RelayPolicy {
    boolean enabled;
    long quotaBytes;
    long expiresAt;
    /** −1 = desconocido. */
    int batteryPercent = -1;
    boolean charging;

    boolean consentActive(long now) {
        return enabled && quotaBytes > 0 && now < expiresAt;
    }

    boolean batteryAllows(MeshConfig cfg) {
        if (cfg.relayOnLowBattery || charging || batteryPercent < 0) return true;
        return batteryPercent >= cfg.lowBatteryPercent;
    }

    boolean relayAllowed(long now, MeshConfig cfg) {
        return consentActive(now) && batteryAllows(cfg);
    }

    byte[] encode() {
        return new ByteWriter(20).u8(1).u8(enabled ? 1 : 0).u64(quotaBytes).u64(expiresAt).toByteArray();
    }

    static RelayPolicy decode(byte[] b) {
        RelayPolicy p = new RelayPolicy();
        if (b == null) return p;
        ByteReader r = new ByteReader(b);
        if (r.u8() != 1) return p;
        p.enabled = r.u8() == 1;
        p.quotaBytes = r.u64();
        p.expiresAt = r.u64();
        return p;
    }
}
