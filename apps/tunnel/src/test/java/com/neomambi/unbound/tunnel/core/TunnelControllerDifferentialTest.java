package com.neomambi.unbound.tunnel.core;

import static com.neomambi.unbound.tunnel.core.TunnelController.*;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertTrue;

import java.util.ArrayList;
import java.util.List;
import java.util.Random;

import org.junit.BeforeClass;
import org.junit.Test;

/**
 * Prueba diferencial del controlador: las mismas secuencias aleatorias de
 * eventos (con semilla) contra {@link TunnelController} y {@link
 * NativeTunnelController}. Cada {@code Env} registra todas sus llamadas con
 * sus argumentos y lo que devolvió, lee el estado desde dentro de
 * {@code onStateChanged} (como TunnelService) y decide al azar con su propia
 * semilla: fallos de la interfaz, configuración ausente, motor que no
 * arranca, identificadores raros, excepciones en cualquier llamada y
 * números aleatorios fuera de rango. Tras cada paso, registro, estado,
 * causa, último fallo, generación, eventos tardíos, motor y excepción
 * tienen que coincidir.
 */
public class TunnelControllerDifferentialTest {

    static final int SEQUENCES = 5_000;
    static final int STEPS = 40;

    @BeforeClass
    public static void requireNative() {
        Impl.requireNative();
    }

    /** Doble del servicio: registra cada llamada y decide con su propia semilla. */
    static final class RecordingEnv implements Env {
        final List<String> log = new ArrayList<>();
        final Random rnd;
        TunnelControl owner;
        long nextHandle = 1;

        RecordingEnv(long seed) {
            rnd = new Random(seed);
        }

        private void maybeThrow(String where) {
            if (rnd.nextInt(150) == 0) {
                log.add("throw:" + where);
                throw new IllegalStateException("fallo en " + where);
            }
        }

        @Override public boolean establishTun(int mode) {
            maybeThrow("tun");
            boolean ok = rnd.nextInt(8) != 0;
            log.add("tun:" + mode + "=" + ok);
            return ok;
        }

        @Override public String engineConfig(int mode, long generation) {
            maybeThrow("config");
            String c = rnd.nextInt(10) == 0 ? null : "cfg:" + mode + ":" + generation + ":" + Fuzz.text(rnd, 4);
            log.add("config:" + mode + ":" + generation + "=" + c);
            return c;
        }

        @Override public String noConfigCause() {
            maybeThrow("why");
            String c = rnd.nextInt(3) == 0 ? null : Fuzz.text(rnd, 4);
            log.add("why=" + c);
            return c;
        }

        @Override public long startEngine(String configJson, long generation) {
            maybeThrow("start");
            long h;
            switch (rnd.nextInt(12)) {
                case 0: h = 0; break;
                case 1: h = -1; break;
                case 2: h = Long.MIN_VALUE; break;
                case 3: h = Long.MAX_VALUE; break;
                default: h = nextHandle++; break;
            }
            log.add("start:" + configJson + ":" + generation + "=" + h);
            return h;
        }

        @Override public void stopEngine(long handle) {
            log.add("stop:" + handle);
            maybeThrow("stop");
        }

        @Override public void scheduleRetry(long delayMillis) {
            log.add("retry:" + delayMillis);
            maybeThrow("retry");
        }

        @Override public void cancelRetry() {
            log.add("cancel");
            maybeThrow("cancel");
        }

        @Override public void onStateChanged(int state, String cause, long generation) {
            // Lectura reentrante, como TunnelService.broadcastStatus().
            log.add("state:" + state + ":" + cause + ":" + generation + " -> " + snapshot(owner));
            maybeThrow("state");
        }

        double random() {
            maybeThrow("random");
            double v;
            switch (rnd.nextInt(16)) {
                case 0: v = 0.0; break;
                case 1: v = 0.9999999999999999; break;
                case 2: v = 1.0; break;
                case 3: v = Double.NaN; break;
                case 4: v = Double.POSITIVE_INFINITY; break;
                case 5: v = -0.75; break;
                case 6: v = 3.5; break;
                case 7: v = 0.5; break;
                default: v = rnd.nextDouble(); break;
            }
            log.add("rand=" + v);
            return v;
        }
    }

    static String snapshot(TunnelControl c) {
        return c.requestedMode() + "/" + c.state() + "/" + c.cause() + "/" + c.lastFailure() + "/"
                + c.generation() + "/" + c.lateEvents() + "/" + c.engineHandle();
    }

    /** Un paso al azar; devuelve su descripción. */
    static String step(Random ev, TunnelControl c) {
        switch (ev.nextInt(10)) {
            case 0: {
                int mode = Fuzz.pick(ev, MODE_BLOCK, MODE_TOR, MODE_VPN, MODE_LOCAL, -1, 4, 42, Integer.MIN_VALUE);
                boolean up = ev.nextBoolean();
                c.start(mode, up);
                return "start(" + mode + "," + up + ")";
            }
            case 1: {
                int mode = Fuzz.pick(ev, MODE_BLOCK, MODE_TOR, MODE_VPN, MODE_LOCAL, MODE_TOR, MODE_VPN, 7);
                c.setMode(mode);
                return "setMode(" + mode + ")";
            }
            case 2:
                c.onNetworkAvailable();
                return "available";
            case 3:
                c.onNetworkLost();
                return "lost";
            case 4:
                c.onNetworkChanged();
                return "changed";
            case 5:
                if (ev.nextInt(3) == 0) {
                    c.onRevoked();
                    return "revoked";
                }
                c.onRetry();
                return "retry";
            case 6:
                c.onEngineDied();
                return "died";
            default: {
                long g = c.generation();
                long gen;
                switch (ev.nextInt(8)) {
                    case 0: gen = g - 1; break;
                    case 1: gen = g + 1; break;
                    case 2: gen = 0; break;
                    case 3: gen = ev.nextLong(); break;
                    default: gen = g; break;
                }
                int state = ev.nextInt(10) == 0 ? ev.nextInt() : ev.nextInt(8) - 1;
                String cause;
                switch (ev.nextInt(6)) {
                    case 0: cause = null; break;
                    case 1: cause = ""; break;
                    case 2: cause = Fuzz.pickOf(ev, "ok", "verified", "bootstrap-timeout", "handshake", "bootstrap 40%"); break;
                    default: cause = Fuzz.text(ev, 10); break;
                }
                c.onEngineState(gen, state, cause);
                return "engine(" + gen + "," + state + "," + cause + ")";
            }
        }
    }

    private static final class Run {
        final RecordingEnv env;
        final TunnelControl controller;

        Run(Impl impl, long seed) {
            env = new RecordingEnv(seed);
            controller = impl.controller(env, env::random);
            env.owner = controller;
        }

        /** Ejecuta el paso y devuelve la descripción con la excepción, si la hubo. */
        String apply(Random ev) {
            try {
                return step(ev, controller);
            } catch (IllegalStateException e) {
                return "excepción " + e.getClass().getName() + ": " + e.getMessage();
            }
        }
    }

    @Test
    public void randomSequencesMatchStepByStep() {
        long events = 0;
        long stateChanges = 0;
        long exceptions = 0;
        for (int seq = 0; seq < SEQUENCES; seq++) {
            long seed = 0x5eed_0000L + seq;
            Run java = new Run(Impl.JAVA, seed);
            Run rust = new Run(Impl.NATIVE, seed);
            Random evJava = new Random(seed * 31 + 7);
            Random evRust = new Random(seed * 31 + 7);
            for (int s = 0; s < STEPS; s++) {
                String a = java.apply(evJava);
                String b = rust.apply(evRust);
                String where = "secuencia " + seq + ", paso " + s + " (" + a + ")";
                assertEquals(where, a, b);
                assertEquals(where, java.env.log, rust.env.log);
                assertEquals(where, snapshot(java.controller), snapshot(rust.controller));
                events++;
                if (a.startsWith("excepción")) {
                    exceptions++;
                }
            }
            for (String line : java.env.log) {
                if (line.startsWith("state:")) {
                    stateChanges++;
                }
            }
        }
        // Que la prueba recorra de verdad los caminos interesantes.
        assertTrue(events == (long) SEQUENCES * STEPS);
        assertTrue("cambios de estado: " + stateChanges, stateChanges > events / 2);
        assertTrue("excepciones: " + exceptions, exceptions > 100);
        System.out.println("TunnelControllerDifferentialTest: " + SEQUENCES + " secuencias, " + events
                + " eventos, " + stateChanges + " cambios de estado, " + exceptions + " excepciones del Env");
    }

    @Test
    public void readyIsReachedInBothWithAWellBehavedEnv() {
        // Comprobación de cobertura: con un Env sin fallos las secuencias
        // llegan a READY por las dos vías.
        for (Impl impl : Impl.values()) {
            TunnelControllerTest.FakeEnv env = new TunnelControllerTest.FakeEnv();
            TunnelControl c = impl.controller(env, () -> 0.5);
            c.start(MODE_TOR, true);
            c.onEngineState(c.generation(), STATE_READY_TOR, "verified");
            assertEquals(impl.name(), STATE_READY_TOR, c.state());
        }
    }
}
