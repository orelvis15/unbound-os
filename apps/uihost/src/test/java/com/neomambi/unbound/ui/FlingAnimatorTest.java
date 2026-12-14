package com.neomambi.unbound.ui;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import org.junit.Test;

/**
 * Un fling da, fotograma a fotograma, los mismos deltas, el mismo número de
 * fotogramas y la misma velocidad sobrante que
 * {@code DefaultFlingBehavior.performFling} de foundation 1.13.0 con
 * {@code splineBasedDecay(densidad)}: cuatro densidades, 24 velocidades (±1 y
 * por debajo no animan), relojes de 60, 90 y 120 Hz, con tirones y con
 * variación, y contenedores sin topes, con topes a 300/40 px y a 2,5 px (el
 * fling se corta al no consumirse más de 0,5 px). Referencia:
 * tests/reference/tools/scroll-golden.sh.
 */
public class FlingAnimatorTest {

    /** El mismo contenedor que usa el generador. */
    private static final class Bounded implements FlingAnimator.ScrollScope {
        float forwardRoom;
        float backwardRoom;
        final List<Float> deltas = new ArrayList<>();

        Bounded(float forwardRoom, float backwardRoom) {
            this.forwardRoom = forwardRoom;
            this.backwardRoom = backwardRoom;
        }

        @Override
        public float scrollBy(float d) {
            deltas.add(d);
            float c = d >= 0 ? Math.min(d, forwardRoom) : Math.max(d, -backwardRoom);
            forwardRoom -= c;
            backwardRoom += c;
            return c;
        }
    }

    private static Bounded bounds(String name) {
        switch (name) {
            case "libre":
                return new Bounded(Float.POSITIVE_INFINITY, Float.POSITIVE_INFINITY);
            case "caja":
                return new Bounded(300f, 40f);
            case "justo":
                return new Bounded(2.5f, 2.5f);
            default:
                throw new IllegalArgumentException(name);
        }
    }

    @Test
    public void matchesAndroidxDefaultFlingBehaviorBitForBit() throws Exception {
        List<String[]> rows = Golden.rows("fling-frames-golden.txt");
        float friction = 0f;
        long t0 = 0;
        Map<String, long[]> patterns = new HashMap<>();
        int runs = 0;
        int frames = 0;
        for (String[] f : rows) {
            switch (f[0]) {
                case "R":
                    friction = Golden.f(f[1]);
                    t0 = Long.parseLong(f[2]);
                    break;
                case "P": {
                    long[] steps = new long[f.length - 2];
                    for (int i = 0; i < steps.length; i++) {
                        steps[i] = Long.parseLong(f[i + 2]);
                    }
                    patterns.put(f[1], steps);
                    break;
                }
                default: {
                    float density = Golden.f(f[1]);
                    float velocity = Golden.f(f[2]);
                    long[] steps = patterns.get(f[3]);
                    Bounded scope = bounds(f[4]);
                    int expectedFrames = Integer.parseInt(f[5]);
                    String at = "densidad " + density + ", v " + velocity + ", " + f[3] + ", " + f[4];

                    float left;
                    int count;
                    if (!FlingAnimator.shouldAnimate(velocity)) {
                        left = velocity;
                        count = 0;
                    } else {
                        FlingAnimator fling = new FlingAnimator(new SplineDecay(friction, density), velocity);
                        long t = t0;
                        int k = 0;
                        while (fling.doFrame(t, scope)) {
                            t += steps[k % steps.length];
                            k++;
                        }
                        assertFalse(fling.isRunning());
                        left = fling.velocityLeft();
                        count = fling.frameCount();
                    }
                    assertEquals(at + ": fotogramas", expectedFrames, count);
                    assertEquals(at + ": scrollBy", expectedFrames, scope.deltas.size());
                    assertEquals(at + ": velocidad sobrante", f[6], Golden.hex(left));
                    for (int i = 0; i < expectedFrames; i++) {
                        assertEquals(at + ": delta " + i, f[7 + i], Golden.hex(scope.deltas.get(i)));
                    }
                    runs++;
                    frames += expectedFrames;
                }
            }
        }
        assertEquals(4 * 24 * (5 + 4 + 4), runs);
        assertEquals(17555, frames);
    }

    @Test
    public void slowFlingDoesNotAnimate() {
        assertFalse(FlingAnimator.shouldAnimate(1f));
        assertFalse(FlingAnimator.shouldAnimate(-1f));
        assertFalse(FlingAnimator.shouldAnimate(Float.NaN));
        assertTrue(FlingAnimator.shouldAnimate(1.0000001f));
    }

    @Test
    public void reachesTargetAndStopsAtListEnd() {
        SplineDecay decay = new SplineDecay(0.015f, 2.625f);
        // Sin topes: llega al destino exacto y no queda velocidad.
        FlingAnimator fling = new FlingAnimator(decay, 3000f);
        float[] scrolled = {0f};
        long t = 1_000_000_000L;
        while (fling.doFrame(t, d -> {
            scrolled[0] += d;
            return d;
        })) {
            t += 16_666_667L;
        }
        assertEquals(fling.targetValue(), scrolled[0], 0.01f);
        assertEquals(0f, fling.velocityLeft(), 0f);
        // Con la lista acabando a 100 px: se para al no consumirse, con la velocidad de ese fotograma.
        FlingAnimator hit = new FlingAnimator(decay, 3000f);
        float[] room = {100f};
        t = 0;
        while (hit.doFrame(t, d -> {
            float c = Math.min(d, room[0]);
            room[0] -= c;
            return c;
        })) {
            t += 16_666_667L;
        }
        assertEquals(0f, room[0], 0f);
        assertTrue(hit.velocityLeft() > 1000f);
        assertTrue(hit.frameCount() < 10);
    }
}
