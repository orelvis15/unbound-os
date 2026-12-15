// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore;

import java.util.function.BooleanSupplier;

/**
 * Las reglas de {@code MeshService} en Java, tal como estaban en el servicio:
 * el oráculo de {@link NativeServiceRules}.
 */
public final class ServiceRules implements ServiceRuleSet {

    public static final ServiceRules JAVA = new ServiceRules();

    /** Uids por usuario de Android ({@code UserHandle.PER_USER_RANGE}). */
    public static final int PER_USER_RANGE = 100_000;
    /** {@code IUnboundMesh.MAX_BODY_BYTES} (meshcore no depende de Android). */
    public static final int MAX_BODY_BYTES = 16_275;
    /** {@code IUnboundMesh.MAX_TTL_MILLIS}: 24 h. */
    public static final long MAX_TTL_MILLIS = 86_400_000L;
    /** {@code BatteryManager.BATTERY_STATUS_CHARGING}. */
    public static final int BATTERY_STATUS_CHARGING = 2;
    /** {@code BatteryManager.BATTERY_STATUS_FULL}. */
    public static final int BATTERY_STATUS_FULL = 5;

    private ServiceRules() {
    }

    @Override
    public int callerVerdict(int callerUid, int myUid, BooleanSupplier sameSignature) {
        if (callerUid == myUid) {
            return CALLER_OK;
        }
        if (callerUid / PER_USER_RANGE != myUid / PER_USER_RANGE) {
            return CALLER_OTHER_USER;
        }
        return sameSignature.getAsBoolean() ? CALLER_OK : CALLER_BAD_SIGNATURE;
    }

    @Override
    public boolean sendArgsValid(boolean hasContact, int bodyLength, long ttlMillis) {
        return hasContact && bodyLength > 0 && bodyLength <= MAX_BODY_BYTES
                && ttlMillis > 0 && ttlMillis <= MAX_TTL_MILLIS;
    }

    @Override
    public int[] battery(int level, int scale, int status) {
        if (level < 0 || scale <= 0) {
            return null;
        }
        boolean charging = status == BATTERY_STATUS_CHARGING || status == BATTERY_STATUS_FULL;
        return new int[] {level * 100 / scale, charging ? 1 : 0};
    }
}
