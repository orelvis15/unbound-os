// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore;

import java.util.function.BooleanSupplier;

/**
 * Las reglas de {@code MeshService} en Rust ({@code rust/mesh/src/service.rs})
 * por JNI, en la misma biblioteca que {@link NativeMeshNode}. Antes de usarla
 * hay que comprobar {@link NativeMeshNode#isAvailable()}.
 */
public final class NativeServiceRules implements ServiceRuleSet {

    public static final NativeServiceRules RUST = new NativeServiceRules();

    private NativeServiceRules() {
    }

    @Override
    public int callerVerdict(int callerUid, int myUid, BooleanSupplier sameSignature) {
        return nCallerVerdict(callerUid, myUid, sameSignature);
    }

    @Override
    public boolean sendArgsValid(boolean hasContact, int bodyLength, long ttlMillis) {
        return nSendArgsValid(hasContact, bodyLength, ttlMillis);
    }

    @Override
    public int[] battery(int level, int scale, int status) {
        return nBattery(level, scale, status);
    }

    private static native int nCallerVerdict(int callerUid, int myUid, BooleanSupplier sameSignature);

    private static native boolean nSendArgsValid(boolean hasContact, int bodyLength, long ttlMillis);

    private static native int[] nBattery(int level, int scale, int status);
}
