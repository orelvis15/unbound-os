// SPDX-License-Identifier: GPL-3.0-or-later
package com.neomambi.unbound.tunnel.core;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertThrows;
import static org.junit.Assert.assertTrue;

import android.os.UserManager;

import com.neomambi.unbound.common.IUnboundTunnel;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.HashSet;
import java.util.List;
import org.junit.Test;
import org.junit.runner.RunWith;
import org.junit.runners.Parameterized;

/**
 * Reglas de los servicios del túnel, contra Java y contra Rust. Incluye los
 * casos que antes probaban ControlService, GuardService (vigía), Lockdown
 * (NET-06), BootReceiver (R-05) y PrivateDnsDefault (§2) por separado.
 */
@RunWith(Parameterized.class)
public class ServiceRulesTest {

    @Parameterized.Parameters(name = "{0}")
    public static List<Object[]> impls() {
        return Impl.both();
    }

    private final ServiceRuleSet rules;

    public ServiceRulesTest(Impl impl) {
        impl.check();
        rules = impl.rules();
    }

    // ------------------------------------------------------------ llamantes

    @Test
    public void ownProcessNeedsNoSignatureCheck() {
        assertEquals(ServiceRuleSet.CALLER_OK, rules.callerVerdict(10123, 10123, () -> {
            throw new AssertionError("no debía consultar la firma");
        }));
    }

    @Test
    public void otherUserIsRefusedBeforeTheSignature() {
        assertEquals(ServiceRuleSet.CALLER_OTHER_USER, rules.callerVerdict(1010123, 10200, () -> {
            throw new AssertionError("no debía consultar la firma");
        }));
    }

    @Test
    public void sameUserDependsOnTheSignature() {
        assertEquals(ServiceRuleSet.CALLER_OK, rules.callerVerdict(10200, 10123, () -> true));
        assertEquals(ServiceRuleSet.CALLER_BAD_SIGNATURE, rules.callerVerdict(10200, 10123, () -> false));
    }

    @Test
    public void signatureLookupExceptionsPassThrough() {
        IllegalStateException e = assertThrows(IllegalStateException.class,
                () -> rules.callerVerdict(10200, 10123, () -> {
                    throw new IllegalStateException("pm");
                }));
        assertEquals("pm", e.getMessage());
    }

    // --------------------------------------------------- permiso de cambio

    @Test
    public void nonceIsNonZeroSingleUseAndExpiresAfterTwoMinutes() {
        long[] gate = new long[2];
        long[] seq = {0, 0, 42};
        int[] i = {0};
        assertEquals(42, rules.gateIssue(gate, 1_000, () -> seq[i[0]++]));
        assertEquals(3, i[0]);
        assertArrayEquals(new long[] {42, 121_000}, gate);
        assertFalse(rules.gateConsume(gate, 41, 2_000));
        // El intento fallido también lo gasta.
        assertFalse(rules.gateConsume(gate, 42, 2_000));
        assertEquals(0, gate[0]);
        rules.gateIssue(gate, 1_000, () -> 7);
        assertFalse(rules.gateConsume(gate, 7, 121_000));
        rules.gateIssue(gate, 1_000, () -> 7);
        assertTrue(rules.gateConsume(gate, 7, 120_999));
        assertFalse(rules.gateConsume(gate, 0, 0));
    }

    @Test
    public void aNewNonceReplacesTheOldOne() {
        long[] gate = new long[2];
        rules.gateIssue(gate, 0, () -> 5);
        rules.gateIssue(gate, 0, () -> 6);
        assertFalse(rules.gateConsume(gate, 5, 1));
    }

    @Test
    public void randomFailureLeavesTheGateAlone() {
        long[] gate = {9, 99};
        assertThrows(IllegalStateException.class, () -> rules.gateIssue(gate, 5, () -> {
            throw new IllegalStateException("rng");
        }));
        assertArrayEquals(new long[] {9, 99}, gate);
    }

    @Test
    public void gateMustHoldTwoValues() {
        assertThrows(IllegalArgumentException.class, () -> rules.gateIssue(new long[3], 0, () -> 1));
        assertThrows(IllegalArgumentException.class, () -> rules.gateConsume(new long[1], 1, 0));
    }

    /** Entorno que anota cada consulta. */
    private static final class Env implements ServiceRuleSet.ModeEnv {
        boolean consentMissing;
        boolean configured;
        final List<String> calls = new ArrayList<>();

        @Override
        public boolean needsConsent() {
            calls.add("consent");
            return consentMissing;
        }

        @Override
        public boolean vpnConfigured() {
            calls.add("configured");
            return configured;
        }

        @Override
        public void apply(int mode) {
            calls.add("apply " + mode);
        }
    }

    @Test
    public void modeChangeChecksInOrderAndAppliesOnlyWithConsent() {
        Env e = new Env();
        assertEquals(IUnboundTunnel.RESULT_DENIED, rules.modeChange(false, IUnboundTunnel.MODE_TOR, e));
        assertEquals(IUnboundTunnel.RESULT_INVALID, rules.modeChange(true, 4, e));
        assertEquals(IUnboundTunnel.RESULT_INVALID, rules.modeChange(true, -1, e));
        assertEquals(List.of(), e.calls);
        e.consentMissing = true;
        assertEquals(IUnboundTunnel.RESULT_NEEDS_CONSENT, rules.modeChange(true, IUnboundTunnel.MODE_TOR, e));
        assertEquals(List.of("consent"), e.calls);
    }

    @Test
    public void vpnWithoutCatalogueIsSavedButReportedNotConfigured() {
        Env e = new Env();
        assertEquals(IUnboundTunnel.RESULT_NOT_CONFIGURED, rules.modeChange(true, IUnboundTunnel.MODE_VPN, e));
        assertEquals(List.of("consent", "configured", "apply 2"), e.calls);
        e.calls.clear();
        assertEquals(IUnboundTunnel.RESULT_OK, rules.modeChange(true, IUnboundTunnel.MODE_LOCAL, e));
        assertEquals(List.of("consent", "apply 3"), e.calls);
        e.configured = true;
        assertEquals(IUnboundTunnel.RESULT_OK, rules.modeChange(true, IUnboundTunnel.MODE_VPN, e));
        assertEquals(IUnboundTunnel.RESULT_OK, rules.modeChange(true, IUnboundTunnel.MODE_BLOCK, e));
    }

    @Test
    public void invalidRequestsNeverTouchTheEnvironment() {
        assertEquals(IUnboundTunnel.RESULT_DENIED, rules.modeChange(false, IUnboundTunnel.MODE_TOR, null));
        assertEquals(IUnboundTunnel.RESULT_INVALID, rules.modeChange(true, 9, null));
        assertThrows(NullPointerException.class, () -> rules.modeChange(true, IUnboundTunnel.MODE_TOR, null));
    }

    @Test
    public void environmentExceptionsStopTheChange() {
        List<String> calls = new ArrayList<>();
        ServiceRuleSet.ModeEnv e = new ServiceRuleSet.ModeEnv() {
            @Override
            public boolean needsConsent() {
                return false;
            }

            @Override
            public boolean vpnConfigured() {
                throw new SecurityException("keystore");
            }

            @Override
            public void apply(int mode) {
                calls.add("apply");
            }
        };
        assertThrows(SecurityException.class, () -> rules.modeChange(true, IUnboundTunnel.MODE_VPN, e));
        assertEquals(List.of(), calls);
    }

    // ------------------------------------------------------------- catálogo

    @Test
    public void importResults() {
        assertEquals(IUnboundTunnel.RESULT_OK, rules.importResult(null));
        assertEquals(IUnboundTunnel.RESULT_BAD_SIGNATURE, rules.importResult(ConfigBundle.Error.BAD_SIGNATURE));
        assertEquals(IUnboundTunnel.RESULT_BAD_SIGNATURE, rules.importResult(ConfigBundle.Error.UNKNOWN_KEY));
        assertEquals(IUnboundTunnel.RESULT_EXPIRED, rules.importResult(ConfigBundle.Error.EXPIRED));
        assertEquals(IUnboundTunnel.RESULT_EXPIRED, rules.importResult(ConfigBundle.Error.NOT_YET_VALID));
        assertEquals(IUnboundTunnel.RESULT_INVALID, rules.importResult(ConfigBundle.Error.INVALID));
    }

    @Test
    public void configuredModesAndStoppedCause() {
        assertEquals(1 << IUnboundTunnel.MODE_TOR, rules.configuredModes(false));
        assertEquals(1 << IUnboundTunnel.MODE_TOR | 1 << IUnboundTunnel.MODE_VPN, rules.configuredModes(true));
        assertEquals("servicio detenido", rules.stoppedCause(true));
        assertEquals("sin consentimiento VPN", rules.stoppedCause(false));
    }

    // ----------------------------------------------------------------- vigía

    /** Igual que GuardService.RestartPolicy: recuerda lo que devuelve la regla. */
    private final class Restarts {
        long[] recent = new long[0];

        long delayFor(long now) {
            long[] r = rules.restartDelay(recent, now);
            recent = Arrays.copyOfRange(r, 1, r.length);
            return r[0];
        }
    }

    @Test
    public void threeImmediateRestartsThenBackoffWithinAMinute() {
        Restarts p = new Restarts();
        assertEquals(0, p.delayFor(1_000));
        assertEquals(0, p.delayFor(5_000));
        assertEquals(0, p.delayFor(9_000));
        assertEquals(ServiceRules.RESTART_BACKOFF_MS, p.delayFor(12_000));
    }

    @Test
    public void restartsOlderThanTheWindowAreForgotten() {
        Restarts p = new Restarts();
        p.delayFor(0);
        p.delayFor(1_000);
        p.delayFor(2_000);
        // Un minuto después de los tres primeros, vuelve a ser inmediato.
        assertEquals(0, p.delayFor(62_000));
        assertArrayEquals(new long[] {62_000}, p.recent);
    }

    @Test
    public void aDeferredRestartCountsAtItsOwnTime() {
        Restarts p = new Restarts();
        p.delayFor(0);
        p.delayFor(0);
        p.delayFor(0);
        // Diferido a los 30 s: cuenta en la ventana hasta los 90 s.
        assertEquals(ServiceRules.RESTART_BACKOFF_MS, p.delayFor(0));
        assertEquals(0, p.delayFor(60_000)); // los tres primeros ya caducaron
        assertEquals(0, p.delayFor(60_001));
        assertEquals(ServiceRules.RESTART_BACKOFF_MS, p.delayFor(60_002));
    }

    // ----------------------------------------------------------- direcciones

    @Test
    public void addressesFromSeed() {
        TunAddresses t = rules.tunAddresses(new byte[] {0x3a, 0x00, (byte) 0x9c, (byte) 0xe1, (byte) 0xf0,
                (byte) 0xb8, 0x07});
        assertEquals(TunAddresses.fromSeed(new byte[] {0x3a, 0x00, (byte) 0x9c, (byte) 0xe1, (byte) 0xf0,
                (byte) 0xb8, 0x07}).toString(), t.toString());
        assertEquals("10.200.7.2", t.ipv4);
        TunAddresses fixed = rules.tunAddresses(new byte[] {0x75, 0x6e, 0x62, 0x6f, 0x75, 95, 0});
        assertEquals(TunAddresses.FIXED.toString(), fixed.toString());
        assertThrows(IllegalArgumentException.class, () -> rules.tunAddresses(null));
        assertThrows(IllegalArgumentException.class, () -> rules.tunAddresses(new byte[6]));
        assertThrows(IllegalArgumentException.class, () -> rules.tunAddresses(new byte[8]));
    }

    // ------------------------------------------- bloqueo, perfil, arranque…

    /** UserManager.DISALLOW_ADD_CLONE_PROFILE, oculta en el SDK. */
    private static final String CLONE = "no_add_clone_profile";

    @Test
    public void android8ForbidsVpnChangesTetheringUsersAndWorkProfiles() {
        assertEquals(new HashSet<>(Arrays.asList(
                        UserManager.DISALLOW_CONFIG_VPN, UserManager.DISALLOW_CONFIG_TETHERING,
                        UserManager.DISALLOW_ADD_USER, UserManager.DISALLOW_ADD_MANAGED_PROFILE)),
                new HashSet<>(rules.ownerRestrictions(26)));
    }

    @Test
    public void cloneProfilesFromAndroid14AndPrivateSpaceFromAndroid15() {
        assertFalse(rules.ownerRestrictions(33).contains(CLONE));
        assertTrue(rules.ownerRestrictions(34).contains(CLONE));
        assertFalse(rules.ownerRestrictions(34).contains(UserManager.DISALLOW_ADD_PRIVATE_PROFILE));
        List<String> v35 = rules.ownerRestrictions(35);
        assertTrue(v35.contains(CLONE));
        assertTrue(v35.contains(UserManager.DISALLOW_ADD_PRIVATE_PROFILE));
        assertEquals(6, v35.size());
        assertEquals(v35, rules.ownerRestrictions(37));
        assertEquals(v35.size(), new HashSet<>(v35).size());
    }

    @Test
    public void lowMemoryProfile() {
        assertTrue(rules.lowMemory("lite", false, false, 0));
        assertFalse(rules.lowMemory("LITE", true, false, 8L << 30));
        assertFalse(rules.lowMemory(null, false, true, 1));
        assertTrue(rules.lowMemory(null, true, true, 8L << 30));
        assertTrue(rules.lowMemory("normal", true, false, ServiceRules.LOW_MEMORY_BYTES));
        assertFalse(rules.lowMemory(null, true, false, ServiceRules.LOW_MEMORY_BYTES + 1));
        assertFalse(rules.lowMemory(null, true, false, 0));
        assertFalse(rules.lowMemory(null, true, false, -1));
    }

    @Test
    public void onlyTheProtectedBootBroadcastsStartTheTunnel() {
        assertTrue(rules.isSystemBoot("android.intent.action.LOCKED_BOOT_COMPLETED"));
        assertTrue(rules.isSystemBoot("android.intent.action.BOOT_COMPLETED"));
        assertTrue(rules.isSystemBoot("android.intent.action.MY_PACKAGE_REPLACED"));
        // Lo que puede mandar cualquier app con un intent explícito.
        assertFalse(rules.isSystemBoot(null));
        assertFalse(rules.isSystemBoot(""));
        assertFalse(rules.isSystemBoot("com.example.START"));
        assertFalse(rules.isSystemBoot("android.intent.action.boot_completed"));
        assertFalse(rules.isSystemBoot("android.intent.action.PACKAGE_REPLACED"));
    }

    @Test
    public void privateDnsDefaultsToOffFromAndroid9WithoutOverridingOff() {
        assertNull(rules.privateDnsWanted(26, null));
        assertNull(rules.privateDnsWanted(27, "opportunistic"));
        assertEquals("off", rules.privateDnsWanted(28, null));
        assertEquals("off", rules.privateDnsWanted(35, ""));
        assertEquals("off", rules.privateDnsWanted(35, "opportunistic"));
        assertEquals("off", rules.privateDnsWanted(35, "hostname"));
        assertEquals("off", rules.privateDnsWanted(37, "OFF"));
        assertNull(rules.privateDnsWanted(28, "off"));
        assertNull(rules.privateDnsWanted(35, "off"));
    }

    @Test
    public void labKeyOnlyInDebugBuildsWithAKey() {
        assertTrue(rules.useLabKey(true, true));
        assertFalse(rules.useLabKey(false, true));
        assertFalse(rules.useLabKey(true, false));
        assertFalse(rules.useLabKey(false, false));
    }
}
