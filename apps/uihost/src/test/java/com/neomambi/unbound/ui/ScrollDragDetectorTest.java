package com.neomambi.unbound.ui;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

import java.util.ArrayList;
import java.util.List;
import org.junit.Test;

/**
 * Detección del arrastre de {@code Modifier.scrollable} (DragGestureNode de
 * foundation 1.13.0). La aritmética de la pendiente se compara bit a bit con
 * {@code TouchSlopDetector(Vertical)} (240 secuencias con seis pendientes,
 * pasos sub-píxel, de ida y vuelta y con movimiento cruzado; referencia en
 * tests/reference/tools/scroll-golden.sh). La máquina de estados no se puede
 * ejecutar fuera de un árbol de Compose: se prueba con los casos que se leen
 * en Draggable.kt.
 */
public class ScrollDragDetectorTest {

    private static final float SLOP = 8f;
    private static final float MAX = 8000f;
    private static final long[] NO_TIMES = new long[0];
    private static final float[] NO_POSITIONS = new float[0];

    private static final class Recorder implements ScrollDragDetector.Listener {
        final List<String> events = new ArrayList<>();
        float lastVelocity = Float.NaN;

        @Override
        public void onDragStarted() {
            events.add("inicio");
        }

        @Override
        public void onDragDelta(float delta) {
            events.add("delta " + delta);
        }

        @Override
        public void onDragStopped(float velocity) {
            lastVelocity = velocity;
            events.add("fin");
        }
    }

    private final Recorder recorder = new Recorder();
    private final ScrollDragDetector detector = new ScrollDragDetector(SLOP, MAX, recorder);

    /** Un evento de un dedo (id 0). */
    private void one(long t, float y, boolean pressed) {
        detector.onPointerEvent(t, 1, new int[] {0}, new float[] {y}, new float[] {y}, new boolean[] {pressed}, 0,
                NO_TIMES, NO_POSITIONS, false);
    }

    private void two(long t, int id0, float y0, boolean p0, int id1, float y1, boolean p1) {
        float[] ys = {y0, y1};
        detector.onPointerEvent(t, 2, new int[] {id0, id1}, ys, ys, new boolean[] {p0, p1}, 0, NO_TIMES,
                NO_POSITIONS, false);
    }

    @Test
    public void slopMatchesAndroidxTouchSlopDetectorBitForBit() throws Exception {
        List<String[]> rows = Golden.rows("touchslop-golden.txt");
        assertEquals(240, rows.size());
        int steps = 0;
        int crossed = 0;
        for (String[] f : rows) {
            float slop = Golden.f(f[1]);
            float prevY = Golden.f(f[3]);
            ScrollDragDetector.TouchSlop detector = new ScrollDragDetector.TouchSlop();
            for (int i = 4; i < f.length; i += 4) {
                assertEquals("|", f[i]);
                float y = Golden.f(f[i + 2]);
                boolean over = detector.addPositionChange(y - prevY, slop);
                String at = "pendiente " + slop + ", paso " + (i / 4);
                if (f[i + 3].equals("-")) {
                    assertFalse(at, over);
                } else {
                    assertTrue(at, over);
                    assertEquals(at, f[i + 3], Golden.hex(detector.postSlopOffset(slop)));
                    crossed++;
                }
                prevY = y;
                steps++;
            }
        }
        assertTrue(steps > 1500);
        assertTrue(crossed > 300);
    }

    @Test
    public void slopIsSwallowedAndFirstDeltaIsTheExcess() {
        one(1000, 100f, true);
        one(1016, 103f, true);
        one(1032, 107f, true);
        assertTrue(recorder.events.isEmpty());
        one(1048, 112f, true);
        one(1064, 120f, true);
        one(1074, 120f, true);
        one(1080, 120f, false);
        assertEquals(List.of("inicio", "delta 4.0", "delta 8.0", "delta 0.0", "fin"), recorder.events);

        // La velocidad es la del medidor del puntero con todos sus eventos, también los previos a la pendiente.
        Lsq2VelocityTracker ref = new Lsq2VelocityTracker();
        ref.addPointerInputChange(true, false, 1000, 100f, 0, null, null);
        ref.addPointerInputChange(false, false, 1016, 103f, 0, null, null);
        ref.addPointerInputChange(false, false, 1032, 107f, 0, null, null);
        ref.addPointerInputChange(false, false, 1048, 112f, 0, null, null);
        ref.addPointerInputChange(false, false, 1064, 120f, 0, null, null);
        ref.addPointerInputChange(false, false, 1074, 120f, 0, null, null);
        ref.addPointerInputChange(false, true, 1080, 120f, 0, null, null);
        assertEquals(Float.floatToIntBits(ref.calculateVelocity(MAX)), Float.floatToIntBits(recorder.lastVelocity));
        assertTrue(recorder.lastVelocity > 0f);
        assertFalse(detector.isDragging());
    }

    @Test
    public void slopInTheOtherDirection() {
        one(1000, 500f, true);
        one(1016, 497f, true);
        one(1032, 490f, true);
        assertEquals(List.of("inicio", "delta -2.0"), recorder.events);
        assertTrue(detector.isDragging());
    }

    @Test
    public void touchDuringScrollStartsDragAtOnce() {
        float[] y = {300f};
        detector.onPointerEvent(1000, 1, new int[] {0}, y, y, new boolean[] {true}, 0, NO_TIMES, NO_POSITIONS, true);
        assertEquals(List.of("inicio", "delta 0.0"), recorder.events);
        one(1016, 301f, true);
        assertEquals("delta 1.0", recorder.events.get(2));
    }

    @Test
    public void liftBeforeSlopDoesNothing() {
        one(1000, 100f, true);
        one(1016, 107.9f, true);
        one(1030, 107.9f, false);
        assertTrue(recorder.events.isEmpty());
        // El siguiente gesto vuelve a esperar la pendiente desde cero.
        one(2000, 100f, true);
        one(2016, 104f, true);
        assertTrue(recorder.events.isEmpty());
    }

    @Test
    public void secondFingerTakesOverWhenFirstLifts() {
        one(1000, 100f, true);
        one(1016, 120f, true);
        two(1024, 0, 120f, true, 1, 300f, true);
        two(1032, 0, 125f, true, 1, 310f, true);
        two(1040, 0, 125f, false, 1, 315f, true);
        one2(1048, 330f, true);
        one2(1056, 351f, true);
        one2(1060, 351f, false);
        assertEquals(List.of("inicio", "delta 12.0", "delta 0.0", "delta 5.0", "delta 15.0", "delta 21.0", "fin"),
                recorder.events);

        // Velocidad del segundo dedo, desde que bajó.
        Lsq2VelocityTracker ref = new Lsq2VelocityTracker();
        ref.addPointerInputChange(true, false, 1024, 300f, 0, null, null);
        ref.addPointerInputChange(false, false, 1032, 310f, 0, null, null);
        ref.addPointerInputChange(false, false, 1040, 315f, 0, null, null);
        ref.addPointerInputChange(false, false, 1048, 330f, 0, null, null);
        ref.addPointerInputChange(false, false, 1056, 351f, 0, null, null);
        ref.addPointerInputChange(false, true, 1060, 351f, 0, null, null);
        assertEquals(Float.floatToIntBits(ref.calculateVelocity(MAX)), Float.floatToIntBits(recorder.lastVelocity));
    }

    /** Un evento con solo el dedo de id 1. */
    private void one2(long t, float y, boolean pressed) {
        detector.onPointerEvent(t, 1, new int[] {1}, new float[] {y}, new float[] {y}, new boolean[] {pressed}, 0,
                NO_TIMES, NO_POSITIONS, false);
    }

    @Test
    public void slopKeepsAccumulatingWithTheNextFinger() {
        one(1000, 100f, true);
        one(1016, 105f, true);
        two(1020, 0, 105f, true, 1, 400f, true);
        two(1030, 0, 105f, false, 1, 400f, true);
        one2(1040, 402f, true);
        assertTrue(recorder.events.isEmpty());
        one2(1050, 404f, true);
        assertEquals(List.of("inicio", "delta 1.0"), recorder.events);
    }

    @Test
    public void cancelEndsDragWithZeroVelocity() {
        one(1000, 100f, true);
        one(1016, 140f, true);
        one(1032, 180f, true);
        detector.cancel();
        assertEquals(List.of("inicio", "delta 32.0", "delta 40.0", "fin"), recorder.events);
        assertEquals(0f, recorder.lastVelocity, 0f);
        assertFalse(detector.isDragging());
    }

    @Test
    public void velocityIsClampedAndHistoryIsUsed() {
        one(1000, 100f, true);
        // Un MOVE con historial; la muestra no finita se descarta, como en Compose.
        float[] y = {400f};
        detector.onPointerEvent(1016, 1, new int[] {0}, y, y, new boolean[] {true}, 3, new long[] {1004, 1008, 1012},
                new float[] {170f, Float.NaN, 310f}, false);
        one(1018, 440f, false);
        assertEquals(MAX, recorder.lastVelocity, 0f);

        Recorder slow = new Recorder();
        ScrollDragDetector d = new ScrollDragDetector(SLOP, MAX, slow);
        float[] p = {100f};
        d.onPointerEvent(1000, 1, new int[] {0}, p, p, new boolean[] {true}, 0, NO_TIMES, NO_POSITIONS, false);
        p[0] = 110f;
        d.onPointerEvent(1016, 1, new int[] {0}, p, p, new boolean[] {true}, 3, new long[] {1004, 1008, 1012},
                new float[] {102f, Float.NaN, 107f}, false);
        d.onPointerEvent(1017, 1, new int[] {0}, p, p, new boolean[] {false}, 0, NO_TIMES, NO_POSITIONS, false);
        Lsq2VelocityTracker ref = new Lsq2VelocityTracker();
        ref.addPointerInputChange(true, false, 1000, 100f, 0, null, null);
        ref.addPointerInputChange(false, false, 1016, 110f, 2, new long[] {1004, 1012}, new float[] {102f, 107f});
        ref.addPointerInputChange(false, true, 1017, 110f, 0, null, null);
        assertEquals(Float.floatToIntBits(ref.calculateVelocity(MAX)), Float.floatToIntBits(slow.lastVelocity));
    }
}
