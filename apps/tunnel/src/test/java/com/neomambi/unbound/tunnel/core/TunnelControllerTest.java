package com.neomambi.unbound.tunnel.core;

import static com.neomambi.unbound.tunnel.core.TunnelController.*;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

import java.util.ArrayList;
import java.util.List;

import org.junit.Before;
import org.junit.Test;
import org.junit.runner.RunWith;
import org.junit.runners.Parameterized;

/**
 * Reglas de §5 y casos NET-02, NET-03, NET-05 y NET-08 sobre la máquina de
 * estados, contra Java y contra Rust.
 */
@RunWith(Parameterized.class)
public class TunnelControllerTest {

    @Parameterized.Parameters(name = "{0}")
    public static List<Object[]> impls() {
        return Impl.both();
    }

    private final Impl impl;

    public TunnelControllerTest(Impl impl) {
        this.impl = impl;
        impl.check();
    }

    /** Doble del servicio que registra el orden de operaciones. */
    static final class FakeEnv implements Env {
        final List<String> log = new ArrayList<>();
        boolean configured = true;
        /** Lo que devuelve {@link #noConfigCause}; vacío = el valor por omisión. */
        String noConfig = "";
        boolean tunOk = true;
        long nextHandle = 1;
        long running;
        Long retryDelay;
        int tunMode = -1;

        @Override public boolean establishTun(int mode) {
            log.add("tun:" + mode);
            if (mode != MODE_BLOCK && !tunOk) {
                return false;
            }
            tunMode = mode;
            return true;
        }
        @Override public String engineConfig(int mode, long generation) {
            return configured ? "{\"generation\":" + generation + "}" : null;
        }
        @Override public String noConfigCause() {
            return "".equals(noConfig) ? Env.super.noConfigCause() : noConfig;
        }
        @Override public long startEngine(String configJson, long generation) {
            assertEquals("solo un motor a la vez", 0, running);
            running = nextHandle++;
            log.add("start:" + generation);
            return running;
        }
        @Override public void stopEngine(long handle) {
            assertEquals(running, handle);
            running = 0;
            log.add("stop");
        }
        @Override public void scheduleRetry(long delayMillis) { retryDelay = delayMillis; }
        @Override public void cancelRetry() { retryDelay = null; }
        @Override public void onStateChanged(int state, String cause, long generation) {
            log.add("state:" + state);
        }
    }

    private FakeEnv env;
    private TunnelControl c;

    @Before
    public void setUp() {
        env = new FakeEnv();
        c = impl.controller(env, () -> 0.5);
    }

    @Test
    public void startsBlockedWithoutSavedMode() {
        c.start(MODE_BLOCK, true);
        assertEquals(STATE_BLOCKED, c.state());
        assertEquals(0, env.running);
        assertEquals(MODE_BLOCK, env.tunMode);
    }

    @Test
    public void noNetworkStaysBlocked() {
        c.start(MODE_TOR, false);
        assertEquals(STATE_BLOCKED, c.state());
        assertEquals(0, env.running);
        c.onNetworkAvailable();
        assertEquals(STATE_CONNECTING, c.state());
    }

    @Test
    public void readyOnlyFromCurrentGeneration() {
        c.start(MODE_TOR, true);
        long g1 = c.generation();
        c.onNetworkChanged();
        long g2 = c.generation();
        assertTrue(g2 > g1);
        // Confirmación tardía del túnel anterior (NET-08).
        c.onEngineState(g1, STATE_READY_TOR, "tardío");
        assertEquals(STATE_CONNECTING, c.state());
        assertEquals(1, c.lateEvents());
        c.onEngineState(g2, STATE_READY_TOR, "ok");
        assertEquals(STATE_READY_TOR, c.state());
    }

    @Test
    public void noSilentModeSwitch() {
        c.start(MODE_TOR, true);
        // El motor dice READY_VPN aunque el usuario pidió Tor (NET-05).
        c.onEngineState(c.generation(), STATE_READY_VPN, "?");
        assertEquals(STATE_BLOCKED, c.state());
        assertEquals(0, env.running);
        assertEquals(MODE_TOR, c.requestedMode());
    }

    @Test
    public void blockBeforeReplacingRoutes() {
        c.start(MODE_VPN, true);
        c.onEngineState(c.generation(), STATE_READY_VPN, "ok");
        env.log.clear();
        c.onNetworkChanged();
        // Orden exigido: parar motor, interfaz de bloqueo, luego la nueva.
        assertEquals("stop", env.log.get(0));
        assertEquals("tun:" + MODE_BLOCK, env.log.get(1));
        assertTrue(env.log.indexOf("tun:" + MODE_VPN) > 1);
    }

    @Test
    public void engineFailureBlocksAndRetriesWithBackoff() {
        c.start(MODE_VPN, true);
        c.onEngineState(c.generation(), STATE_BLOCKED, "handshake");
        assertEquals(STATE_BLOCKED, c.state());
        assertEquals(0, env.running);
        assertEquals(Long.valueOf(1000), env.retryDelay);
        c.onRetry();
        c.onEngineDied();
        assertEquals(Long.valueOf(2000), env.retryDelay);
        c.onRetry();
        assertEquals(STATE_CONNECTING, c.state());
    }

    @Test
    public void networkLostBlocksWithoutRetry() {
        c.start(MODE_TOR, true);
        c.onEngineState(c.generation(), STATE_READY_TOR, "ok");
        c.onNetworkLost();
        assertEquals(STATE_BLOCKED, c.state());
        assertEquals(0, env.running);
        assertEquals(null, env.retryDelay);
    }

    @Test
    public void unconfiguredTransportStaysBlocked() {
        env.configured = false;
        c.start(MODE_VPN, true);
        assertEquals(STATE_BLOCKED, c.state());
        assertEquals("sin configuración", c.cause());
        assertEquals(0, env.running);
    }

    @Test
    public void theServiceSaysWhyThereIsNoConfiguration() {
        env.configured = false;
        env.noConfig = "bridges-locked";
        c.start(MODE_TOR, true);
        assertEquals(STATE_BLOCKED, c.state());
        assertEquals("bridges-locked", c.cause());
        assertEquals("sin reintentos a ciegas: lo despierta el desbloqueo", null, env.retryDelay);
        env.noConfig = null;
        c.onRetry();
        assertEquals("sin configuración", c.cause());
        // Al desbloquear se vuelve a leer y conecta.
        env.configured = true;
        c.onRetry();
        assertEquals(STATE_CONNECTING, c.state());
        assertTrue(env.running > 0);
    }

    @Test
    public void tunFailureFallsBackToBlock() {
        env.tunOk = false;
        c.start(MODE_VPN, true);
        assertEquals(STATE_BLOCKED, c.state());
        assertEquals(MODE_BLOCK, env.tunMode);
        assertEquals(0, env.running);
    }

    @Test
    public void revokeStopsEverything() {
        c.start(MODE_TOR, true);
        c.onRevoked();
        assertEquals(STATE_BLOCKED, c.state());
        assertEquals(0, env.running);
        // Eventos posteriores del motor detenido se ignoran.
        c.onEngineState(c.generation(), STATE_READY_TOR, "ok");
        assertEquals(STATE_BLOCKED, c.state());
    }

    @Test
    public void localOnlyHasNoEngine() {
        c.start(MODE_LOCAL, true);
        assertEquals(STATE_LOCAL_ONLY, c.state());
        assertEquals(0, env.running);
        assertEquals(MODE_BLOCK, env.tunMode);
    }

    @Test
    public void invalidModeIsBlock() {
        c.start(42, true);
        assertEquals(MODE_BLOCK, c.requestedMode());
        assertFalse(env.running != 0);
    }

    @Test
    public void thirtyNetworkTogglesNeverLeaveEngineRunningUnverified() {
        c.start(MODE_VPN, true);
        for (int i = 0; i < 30; i++) {
            c.onNetworkLost();
            assertEquals(STATE_BLOCKED, c.state());
            assertEquals(0, env.running);
            c.onNetworkAvailable();
            assertEquals(STATE_CONNECTING, c.state());
        }
    }
    @Test
    public void lastFailureSurvivesRetriesUntilReadyOrModeChange() {
        c.start(MODE_TOR, true);
        assertEquals("", c.lastFailure());
        long g = c.generation();
        c.onEngineState(g, STATE_BLOCKED, "bootstrap-timeout");
        assertEquals("bootstrap-timeout", c.lastFailure());
        assertEquals("bootstrap-timeout", c.cause());
        c.onRetry();
        assertEquals(STATE_CONNECTING, c.state());
        assertEquals("el aviso sigue durante el reintento", "bootstrap-timeout", c.lastFailure());
        c.onEngineState(c.generation(), STATE_CONNECTING, "bootstrap 10%");
        assertEquals("bootstrap-timeout", c.lastFailure());
        c.onEngineState(c.generation(), STATE_READY_TOR, "verified");
        assertEquals("", c.lastFailure());

        c.onEngineState(c.generation(), STATE_BLOCKED, "verify-timeout");
        assertEquals("verify-timeout", c.lastFailure());
        c.setMode(MODE_VPN);
        assertEquals("un cambio de modo explícito limpia el aviso", "", c.lastFailure());
    }

    @Test
    public void lateEventsDoNotTouchLastFailure() {
        c.start(MODE_TOR, true);
        long old = c.generation();
        c.onNetworkChanged();
        c.onEngineState(old, STATE_BLOCKED, "bootstrap-failed");
        assertEquals("", c.lastFailure());
    }
}
