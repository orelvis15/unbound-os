package com.neomambi.unbound.tunnel.core;

import java.util.Arrays;
import java.util.List;
import java.util.function.BooleanSupplier;
import java.util.function.LongSupplier;

/**
 * {@link ServiceRuleSet} con las reglas en Rust (net/policy/src/service.rs,
 * por net/engine/src/jni_service.rs). Aquí solo se comprueban los argumentos
 * que Java rechaza con una excepción, para lanzar la misma.
 */
public final class NativeServiceRules implements ServiceRuleSet {

    public static final NativeServiceRules RUST = new NativeServiceRules();

    private NativeServiceRules() {}

    @Override
    public int callerVerdict(int callerUid, int myUid, BooleanSupplier sameSignature) {
        return NativeCore.svcCallerVerdict(callerUid, myUid, sameSignature);
    }

    @Override
    public long gateIssue(long[] gate, long now, LongSupplier random) {
        ServiceRules.checkGate(gate);
        return NativeCore.svcGateIssue(gate, now, random);
    }

    @Override
    public boolean gateConsume(long[] gate, long candidate, long now) {
        ServiceRules.checkGate(gate);
        return NativeCore.svcGateConsume(gate, candidate, now);
    }

    @Override
    public int modeChange(boolean nonceValid, int mode, ModeEnv env) {
        return NativeCore.svcModeChange(nonceValid, mode, env);
    }

    @Override
    public int importResult(ConfigBundle.Error error) {
        return NativeCore.svcImportResult(error == null ? -1 : error.ordinal());
    }

    @Override
    public int configuredModes(boolean vpnConfigured) {
        return NativeCore.svcConfiguredModes(vpnConfigured);
    }

    @Override
    public String stoppedCause(boolean hasConsent) {
        return NativeCore.svcStoppedCause(hasConsent);
    }

    @Override
    public long[] restartDelay(long[] recent, long now) {
        return NativeCore.svcRestartDelay(recent, now);
    }

    @Override
    public TunAddresses tunAddresses(byte[] seed) {
        String[] a = NativeCore.svcTunAddresses(seed);
        if (a == null) {
            throw new IllegalArgumentException("se esperan " + TunAddresses.SEED_BYTES + " octetos");
        }
        return new TunAddresses(a[0], a[1], a[2], a[3]);
    }

    @Override
    public List<String> ownerRestrictions(int sdk) {
        return Arrays.asList(NativeCore.svcOwnerRestrictions(sdk));
    }

    @Override
    public boolean lowMemory(String profile, boolean hasActivityManager, boolean lowRamDevice, long totalMem) {
        return NativeCore.svcLowMemory(profile, hasActivityManager, lowRamDevice, totalMem);
    }

    @Override
    public boolean isSystemBoot(String action) {
        return NativeCore.svcIsSystemBoot(action);
    }

    @Override
    public String privateDnsWanted(int sdk, String current) {
        return NativeCore.svcPrivateDnsWanted(sdk, current);
    }

    @Override
    public boolean useLabKey(boolean debugBuild, boolean hasLabKey) {
        return NativeCore.svcUseLabKey(debugBuild, hasLabKey);
    }

    @Override
    public BridgeList parseBridges(String text) {
        int[] error = new int[2];
        String[] lines = NativeCore.svcParseBridges(text, error);
        return lines == null ? BridgeList.rejected(error[0], error[1]) : BridgeList.accepted(Arrays.asList(lines));
    }

    @Override
    public int[] bridgePlan(boolean readable, int remembered, boolean own, int bundle) {
        return NativeCore.svcBridgePlan(readable, remembered, own, bundle);
    }

    @Override
    public String bridgePlanCause(int plan) {
        return NativeCore.svcBridgePlanCause(plan);
    }
}
