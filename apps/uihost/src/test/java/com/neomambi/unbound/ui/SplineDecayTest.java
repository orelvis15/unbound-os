package com.neomambi.unbound.ui;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertTrue;

import java.util.List;
import org.junit.Test;

/**
 * La curva de frenado da los mismos bits que {@code DecayAnimation} con
 * {@code SplineBasedFloatDecayAnimationSpec} de animation 1.13.0: duración,
 * destino, y valor y velocidad en 19 tiempos de juego (negativos, entre
 * fotogramas, justo antes, en y después de la duración), para 34 velocidades
 * (0, ±1, 1 más un ulp, enormes, infinitas, NaN), cinco densidades y tres
 * rozamientos. Referencia: tests/reference/tools/scroll-golden.sh.
 */
public class SplineDecayTest {

    @Test
    public void matchesAndroidxDecayAnimationBitForBit() throws Exception {
        List<String[]> rows = Golden.rows("fling-decay-golden.txt");
        assertEquals(272, rows.size());
        int checked = 0;
        for (String[] f : rows) {
            float friction = Golden.f(f[0]);
            float density = Golden.f(f[1]);
            float velocity = Golden.f(f[2]);
            float initialValue = Golden.f(f[3]);
            String at = "rozamiento " + friction + ", densidad " + density + ", v " + velocity + ", inicio " + initialValue;
            SplineDecay.Animation anim = new SplineDecay(friction, density).animation(initialValue, velocity);
            assertEquals(at + ": duración", Long.parseLong(f[4]), anim.durationNanos);
            assertEquals(at + ": destino", f[5], Golden.hex(anim.targetValue));
            assertEquals(":", f[6]);
            for (int i = 7; i < f.length; i += 3) {
                long t = Long.parseLong(f[i]);
                assertEquals(at + ", t " + t + ": valor", f[i + 1], Golden.hex(anim.getValueFromNanos(t)));
                assertEquals(at + ", t " + t + ": velocidad", f[i + 2], Golden.hex(anim.getVelocityFromNanos(t)));
                checked++;
            }
        }
        assertTrue(checked > 4000);
    }

    @Test
    public void flingEndsAtTargetWithZeroVelocity() {
        // 2,625 de densidad (420 dpi) y el rozamiento de AOSP.
        SplineDecay decay = new SplineDecay(0.015f, 2.625f);
        SplineDecay.Animation anim = decay.animation(0f, -4000f);
        assertTrue(anim.targetValue < 0f);
        assertEquals(anim.targetValue, anim.getValueFromNanos(anim.durationNanos), 0f);
        assertEquals(Float.floatToIntBits(-0f), Float.floatToIntBits(anim.getVelocityFromNanos(anim.durationNanos)));
        // La distancia crece con la velocidad y baja con la densidad.
        assertTrue(decay.flingDistance(8000f) > decay.flingDistance(4000f));
        assertTrue(new SplineDecay(0.015f, 1f).flingDistance(4000f) > decay.flingDistance(4000f));
    }
}
