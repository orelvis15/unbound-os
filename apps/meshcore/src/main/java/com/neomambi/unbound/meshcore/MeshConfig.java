// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore;

import com.neomambi.unbound.meshcore.neomambi.ProtocolConstants;

/** Parámetros del nodo. Los valores por defecto son los de la especificación (§6). */
public final class MeshConfig {
    /** Apodo anunciado en ANNOUNCE. Por privacidad, "Anónimo" salvo que el usuario elija otro. */
    public String nickname = ProtocolConstants.FALLBACK_NICKNAME;
    /** Activa la extensión 0x30 (sobres diferidos). */
    public boolean unboundExtensions = true;
    /** Envía PRIVATE_MESSAGE por Noise XX si el contacto está presente (interoperable con Neo Mambí). */
    public boolean liveNoiseDelivery = true;
    public int maxHops = 4;
    public long profileQueueBytes = 32L * 1024 * 1024;
    public long neighbourQueueBytes = 2L * 1024 * 1024;
    public int lowBatteryPercent = 20;
    public boolean relayOnLowBattery = false;
    public long offerRetryMs = 5_000L;
    /** Espera antes de reofrecer a un vecino que rechazó por política (consentimiento, cuota, batería). */
    public long policyRetryMs = 60_000L;
    public long announceIntervalMs = ProtocolConstants.ANNOUNCE_INTERVAL_MS;
    public int fragmentThreshold = ProtocolConstants.FRAGMENT_THRESHOLD;
    /** Tolerancia de reloj aceptada en la caducidad de sobres ajenos. */
    public long maxClockSkewMs = 10 * 60_000L;
    public int maxSeenIds = 65_536;
    /** Retención del estado de un mensaje propio tras su caducidad (solo id y estado). */
    public long stateRetentionMs = 24L * 3600 * 1000;
    public long receiptLifetimeMs = 24L * 3600 * 1000;

    public MeshConfig nickname(String n) {
        this.nickname = n;
        return this;
    }

    public MeshConfig unboundExtensions(boolean v) {
        this.unboundExtensions = v;
        return this;
    }

    public MeshConfig liveNoiseDelivery(boolean v) {
        this.liveNoiseDelivery = v;
        return this;
    }

    public MeshConfig profileQueueBytes(long v) {
        this.profileQueueBytes = v;
        return this;
    }

    public MeshConfig neighbourQueueBytes(long v) {
        this.neighbourQueueBytes = v;
        return this;
    }

    /** Saltos máximos de los sobres propios (1..4). */
    public MeshConfig maxHops(int v) {
        if (v < 1 || v > 4) throw new IllegalArgumentException("maxHops fuera de 1..4");
        this.maxHops = v;
        return this;
    }

    public MeshConfig offerRetryMs(long v) {
        this.offerRetryMs = v;
        return this;
    }

    public MeshConfig policyRetryMs(long v) {
        this.policyRetryMs = v;
        return this;
    }

    public MeshConfig relayOnLowBattery(boolean v) {
        this.relayOnLowBattery = v;
        return this;
    }

    public MeshConfig maxSeenIds(int v) {
        this.maxSeenIds = v;
        return this;
    }
}
