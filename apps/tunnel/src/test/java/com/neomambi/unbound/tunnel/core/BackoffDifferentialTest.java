package com.neomambi.unbound.tunnel.core;

import static org.junit.Assert.assertEquals;

import java.util.Random;
import java.util.function.DoubleSupplier;

import org.junit.BeforeClass;
import org.junit.Test;

/**
 * Prueba diferencial de la espera exponencial: la misma fuente aleatoria
 * (misma semilla) para {@link Backoff} y {@link NativeBackoff}, con valores
 * fuera de [0, 1), NaN e infinitos incluidos, reinicios al azar y fuentes que
 * lanzan excepciones.
 */
public class BackoffDifferentialTest {

    static final int SEQUENCES = 3_000;
    static final int STEPS = 30;

    @BeforeClass
    public static void requireNative() {
        Impl.requireNative();
    }

    /** Fuente con valores normales y extremos, igual para las dos. */
    static DoubleSupplier source(long seed) {
        Random r = new Random(seed);
        return () -> {
            switch (r.nextInt(20)) {
                case 0: return 0.0;
                case 1: return 0.9999999999999999;
                case 2: return 1.0;
                case 3: return Double.NaN;
                case 4: return Double.POSITIVE_INFINITY;
                case 5: return Double.NEGATIVE_INFINITY;
                case 6: return -1.0e300;
                case 7: return Double.MIN_VALUE;
                case 8: return 0.5;
                case 9: return r.nextInt(64) / 64.0;
                case 10: return r.nextDouble() * 10 - 5;
                case 11: throw new ArithmeticException("fuente agotada");
                default: return r.nextDouble();
            }
        };
    }

    private static String next(RetryDelay b) {
        try {
            return Long.toString(b.nextDelayMillis());
        } catch (ArithmeticException e) {
            return "excepción " + e.getMessage();
        }
    }

    @Test
    public void sameRandomSourceSameDelays() {
        long delays = 0;
        for (int seq = 0; seq < SEQUENCES; seq++) {
            RetryDelay java = new Backoff(source(seq));
            RetryDelay rust = new NativeBackoff(source(seq));
            Random ops = new Random(~seq);
            for (int s = 0; s < STEPS; s++) {
                String where = "secuencia " + seq + ", paso " + s;
                if (ops.nextInt(10) == 0) {
                    java.reset();
                    rust.reset();
                } else {
                    assertEquals(where, next(java), next(rust));
                    delays++;
                }
                assertEquals(where, java.attempts(), rust.attempts());
            }
        }
        System.out.println("BackoffDifferentialTest: " + SEQUENCES + " secuencias, " + delays + " esperas");
    }

    @Test
    public void everyAttemptAndJitterBoundary() {
        // Intentos 0..40 con valores que caen justo en los bordes del redondeo.
        for (int attempts = 0; attempts < 40; attempts++) {
            for (int k = 0; k <= 1000; k++) {
                double r = k / 1000.0;
                RetryDelay java = new Backoff(() -> r);
                RetryDelay rust = new NativeBackoff(() -> r);
                for (int i = 0; i < attempts; i++) {
                    java.nextDelayMillis();
                    rust.nextDelayMillis();
                }
                assertEquals("intento " + attempts + ", r=" + r, java.nextDelayMillis(), rust.nextDelayMillis());
            }
        }
    }
}
