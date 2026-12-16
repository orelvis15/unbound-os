package com.neomambi.unbound.tunnel.core;

import android.content.Intent;
import android.os.UserManager;

import com.neomambi.unbound.common.IUnboundTunnel;
import java.util.ArrayList;
import java.util.List;
import java.util.function.BooleanSupplier;
import java.util.function.LongSupplier;

/**
 * Reglas de los servicios del túnel en Java: el oráculo de
 * {@link NativeServiceRules} (docs/RUST-NATIVO.md). Salieron sin cambios de
 * ControlService, GuardService, Lockdown, DeviceProfile, BootReceiver,
 * PrivateDnsDefault y TransportStore.
 */
public final class ServiceRules implements ServiceRuleSet {

    public static final ServiceRules JAVA = new ServiceRules();

    /** UID por usuario de Android ({@code UserHandle.PER_USER_RANGE}). */
    public static final int PER_USER_RANGE = 100000;
    /** Vigencia del permiso de cambio de modo. */
    public static final long NONCE_TTL_MS = 120_000;
    /** Rearranques inmediatos permitidos en {@link #RESTART_WINDOW_MS}. */
    public static final int RESTART_BURST = 3;
    public static final long RESTART_WINDOW_MS = 60_000;
    public static final long RESTART_BACKOFF_MS = 30_000;
    /** A partir de aquí el teléfono no es de gama baja: 3 GiB. */
    public static final long LOW_MEMORY_BYTES = 3L * 1024 * 1024 * 1024;
    /** {@code ConnectivitySettingsManager.PRIVATE_DNS_MODE_OFF_STRING}. */
    public static final String PRIVATE_DNS_OFF = "off";
    /** El DNS privado llegó en Android 9 (API 28). */
    public static final int PRIVATE_DNS_FIRST_SDK = 28;

    private ServiceRules() {}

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
    public long gateIssue(long[] gate, long now, LongSupplier random) {
        checkGate(gate);
        long n;
        do {
            n = random.getAsLong();
        } while (n == 0);
        gate[0] = n;
        gate[1] = now + NONCE_TTL_MS;
        return n;
    }

    @Override
    public boolean gateConsume(long[] gate, long candidate, long now) {
        checkGate(gate);
        boolean valid = candidate != 0 && candidate == gate[0] && now < gate[1];
        gate[0] = 0;
        return valid;
    }

    /** El estado del permiso son dos números: {nonce, caduca}. */
    static void checkGate(long[] gate) {
        if (gate.length != 2) {
            throw new IllegalArgumentException("se esperan 2 valores");
        }
    }

    @Override
    public int modeChange(boolean nonceValid, int mode, ModeEnv env) {
        if (!nonceValid) {
            return IUnboundTunnel.RESULT_DENIED;
        }
        if (mode != IUnboundTunnel.MODE_BLOCK && mode != IUnboundTunnel.MODE_TOR
                && mode != IUnboundTunnel.MODE_VPN && mode != IUnboundTunnel.MODE_LOCAL) {
            return IUnboundTunnel.RESULT_INVALID;
        }
        if (env.needsConsent()) {
            return IUnboundTunnel.RESULT_NEEDS_CONSENT;
        }
        boolean configured = mode != IUnboundTunnel.MODE_VPN || env.vpnConfigured();
        env.apply(mode);
        // Sin configuración VPN el modo se guarda pero se mantiene el
        // bloqueo (§5: si el transporte no está configurado, mantener bloqueo).
        return configured ? IUnboundTunnel.RESULT_OK : IUnboundTunnel.RESULT_NOT_CONFIGURED;
    }

    @Override
    public int importResult(ConfigBundle.Error error) {
        if (error == null) {
            return IUnboundTunnel.RESULT_OK;
        }
        switch (error) {
            case BAD_SIGNATURE:
            case UNKNOWN_KEY:
                return IUnboundTunnel.RESULT_BAD_SIGNATURE;
            case EXPIRED:
            case NOT_YET_VALID:
                return IUnboundTunnel.RESULT_EXPIRED;
            default:
                return IUnboundTunnel.RESULT_INVALID;
        }
    }

    @Override
    public int configuredModes(boolean vpnConfigured) {
        int modes = 1 << IUnboundTunnel.MODE_TOR;
        if (vpnConfigured) {
            modes |= 1 << IUnboundTunnel.MODE_VPN;
        }
        return modes;
    }

    @Override
    public String stoppedCause(boolean hasConsent) {
        return hasConsent ? "servicio detenido" : "sin consentimiento VPN";
    }

    @Override
    public long[] restartDelay(long[] recent, long now) {
        int first = 0;
        while (first < recent.length && now - recent[first] >= RESTART_WINDOW_MS) {
            first++;
        }
        int kept = recent.length - first;
        long delay = kept < RESTART_BURST ? 0 : RESTART_BACKOFF_MS;
        long[] out = new long[kept + 2];
        out[0] = delay;
        System.arraycopy(recent, first, out, 1, kept);
        out[kept + 1] = now + delay;
        return out;
    }

    @Override
    public TunAddresses tunAddresses(byte[] seed) {
        return TunAddresses.fromSeed(seed);
    }

    /**
     * La de perfiles clonados es oculta en el SDK (valor de
     * {@code UserManager.DISALLOW_ADD_CLONE_PROFILE} en AOSP 14+).
     */
    @Override
    public List<String> ownerRestrictions(int sdk) {
        List<String> r = new ArrayList<>();
        r.add(UserManager.DISALLOW_CONFIG_VPN);
        r.add(UserManager.DISALLOW_CONFIG_TETHERING);
        r.add(UserManager.DISALLOW_ADD_USER);
        r.add(UserManager.DISALLOW_ADD_MANAGED_PROFILE);
        if (sdk >= 34) {
            r.add("no_add_clone_profile");
        }
        if (sdk >= 35) {
            r.add(UserManager.DISALLOW_ADD_PRIVATE_PROFILE);
        }
        return r;
    }

    @Override
    public boolean lowMemory(String profile, boolean hasActivityManager, boolean lowRamDevice, long totalMem) {
        if ("lite".equals(profile)) {
            return true;
        }
        if (!hasActivityManager) {
            return false;
        }
        if (lowRamDevice) {
            return true;
        }
        return totalMem > 0 && totalMem <= LOW_MEMORY_BYTES;
    }

    @Override
    public boolean isSystemBoot(String action) {
        return Intent.ACTION_LOCKED_BOOT_COMPLETED.equals(action)
                || Intent.ACTION_BOOT_COMPLETED.equals(action)
                || Intent.ACTION_MY_PACKAGE_REPLACED.equals(action);
    }

    @Override
    public String privateDnsWanted(int sdk, String current) {
        if (sdk < PRIVATE_DNS_FIRST_SDK) {
            return null;
        }
        return PRIVATE_DNS_OFF.equals(current) ? null : PRIVATE_DNS_OFF;
    }

    @Override
    public boolean useLabKey(boolean debugBuild, boolean hasLabKey) {
        return debugBuild && hasLabKey;
    }

    @Override
    public BridgeList parseBridges(String text) {
        return BridgeRules.parse(text);
    }

    @Override
    public int[] bridgePlan(boolean readable, int remembered, boolean own, int bundle) {
        return BridgeRules.plan(readable, remembered, own, bundle);
    }

    @Override
    public String bridgePlanCause(int plan) {
        return BridgeRules.planCause(plan);
    }
}
