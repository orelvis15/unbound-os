package com.neomambi.unbound.ui;

import static org.junit.Assert.assertEquals;

import java.util.List;
import org.junit.Test;

/**
 * El medidor de velocidad da los mismos bits que el {@code VelocityTracker} de
 * ui 1.13.0 alimentado con {@code PointerInputChange} como lo hace
 * {@code DragGestureNode} (DOWN, MOVE con historial y UP, máximo de fling),
 * después de cada evento y con y sin recorte: 89 trazas con muestreo regular
 * de 60 a 240 Hz, irregular, por lotes, con tiempos repetidos, pausas antes de
 * soltar alrededor de los 40 ms, huecos, cambios de sentido, más de 20
 * muestras, velocidades recortadas, sub-píxel, quietas, uptime grande y dos
 * gestos seguidos. Referencia: tests/reference/tools/scroll-golden.sh.
 */
public class Lsq2VelocityTrackerTest {

    @Test
    public void matchesAndroidxVelocityTrackerBitForBit() throws Exception {
        List<String[]> rows = Golden.rows("velocity-golden.txt");
        Lsq2VelocityTracker tracker = null;
        String trace = null;
        float max = 0f;
        int traces = 0;
        int events = 0;
        for (String[] f : rows) {
            if (f[0].equals("T")) {
                trace = f[1];
                max = Golden.f(f[2]);
                tracker = new Lsq2VelocityTracker();
                traces++;
                continue;
            }
            char kind = f[0].charAt(0);
            long t = Long.parseLong(f[1]);
            float y = Golden.f(f[2]);
            int eq = 3;
            while (!f[eq].equals("=")) {
                eq++;
            }
            int historySize = (eq - 3) / 2;
            long[] ht = new long[historySize];
            float[] hy = new float[historySize];
            for (int h = 0; h < historySize; h++) {
                ht[h] = Long.parseLong(f[3 + 2 * h]);
                hy[h] = Golden.f(f[4 + 2 * h]);
            }
            tracker.addPointerInputChange(kind == 'D', kind == 'U', t, y, historySize, ht, hy);
            String at = trace + ", " + kind + " t=" + t;
            assertEquals(at + ": recortada", f[eq + 1], Golden.hex(tracker.calculateVelocity(max)));
            assertEquals(at + ": libre", f[eq + 2], Golden.hex(tracker.calculateVelocity()));
            events++;
        }
        assertEquals(89, traces);
        assertEquals(1640, events);
    }

    @Test
    public void liftAfterPauseLongerThan40MsGivesNoVelocity() {
        Lsq2VelocityTracker tracker = new Lsq2VelocityTracker();
        tracker.addPointerInputChange(true, false, 1000, 500f, 0, null, null);
        for (int i = 1; i <= 5; i++) {
            tracker.addPointerInputChange(false, false, 1000 + 16L * i, 500f - 40f * i, 0, null, null);
        }
        tracker.addPointerInputChange(false, true, 1080 + 40, 300f, 0, null, null);
        assertEquals(-2500f, tracker.calculateVelocity(8000f), 1f);
        Lsq2VelocityTracker late = new Lsq2VelocityTracker();
        late.addPointerInputChange(true, false, 1000, 500f, 0, null, null);
        late.addPointerInputChange(false, false, 1016, 460f, 0, null, null);
        late.addPointerInputChange(false, true, 1016 + 41, 460f, 0, null, null);
        assertEquals(0f, late.calculateVelocity(8000f), 0f);
    }
}
