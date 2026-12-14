package com.neomambi.unbound.tunnel.core;

/**
 * Texto de las causas de {@code TunnelStatus} (apps/common) en Rust
 * (net/policy, {@code cause}).
 */
public final class NativeCauseText {

    private NativeCauseText() {}

    public static String describeCause(String cause) {
        return NativeCore.describeCause(cause);
    }

    public static String describeWithLastFailure(int state, String cause, String lastFailure) {
        return NativeCore.describeWithLastFailure(state, cause, lastFailure);
    }
}
