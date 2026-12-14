import android.view.ViewConfiguration;
import androidx.compose.animation.SplineBasedFloatDecayAnimationSpec;
import androidx.compose.animation.core.AnimationVector1D;
import androidx.compose.animation.core.DecayAnimation;
import androidx.compose.animation.core.DecayAnimationSpec;
import androidx.compose.animation.core.DecayAnimationSpecKt;
import androidx.compose.animation.core.TwoWayConverter;
import androidx.compose.animation.core.VectorConvertersKt;
import androidx.compose.foundation.gestures.FlingBehavior;
import androidx.compose.foundation.gestures.Orientation;
import androidx.compose.foundation.gestures.ScrollScope;
import androidx.compose.runtime.MonotonicFrameClock;
import androidx.compose.ui.geometry.OffsetKt;
import androidx.compose.ui.input.pointer.HistoricalChange;
import androidx.compose.ui.input.pointer.PointerInputChange;
import androidx.compose.ui.input.pointer.util.VelocityTracker;
import androidx.compose.ui.unit.Density;
import androidx.compose.ui.unit.DensityKt;
import androidx.compose.ui.unit.VelocityKt;
import java.lang.reflect.Constructor;
import java.lang.reflect.Method;
import java.util.ArrayList;
import java.util.List;
import java.util.Random;
import kotlin.coroutines.AbstractCoroutineContextElement;
import kotlin.coroutines.Continuation;
import kotlin.jvm.functions.Function1;
import kotlin.jvm.internal.FloatCompanionObject;
import kotlinx.coroutines.BuildersKt;

/**
 * Valores de referencia del desplazamiento táctil de Compose 1.13.0 para los
 * ports de apps/uihost (SplineDecay, FlingAnimator, Lsq2VelocityTracker y la
 * pendiente de ScrollDragDetector), calculados con las clases originales de
 * androidx en la JVM:
 *
 * <ul>
 *   <li>{@code decay}: {@code DecayAnimation} con
 *       {@code SplineBasedFloatDecayAnimationSpec} (animation 1.13.0).
 *   <li>{@code fling}: {@code DefaultFlingBehavior.performFling} (foundation
 *       1.13.0) con un reloj de fotogramas propio y un contenedor con topes.
 *   <li>{@code velocity}: {@code VelocityTracker} de ui 1.13.0 alimentado con
 *       {@code PointerInputChange} como lo hace {@code DragGestureNode}.
 *   <li>{@code slop}: {@code TouchSlopDetector} vertical (foundation 1.13.0).
 * </ul>
 *
 * Lo poco que esas clases piden a Android lo dan sustitutos en stubs/: el
 * rozamiento ({@code ViewConfiguration.getScrollFriction()}, de la propiedad
 * {@code unbound.scrollFriction}), {@code Looper} (sin hilo principal, como con
 * android.jar) y {@code Parcelable} (el estado de runtime lo implementa). Ver
 * tests/reference/tools/scroll-golden.sh.
 */
public class ScrollGolden {

    public static void main(String[] a) throws Exception {
        switch (a[0]) {
            case "decay" -> decay(a[1]);
            case "fling" -> fling();
            case "velocity" -> velocity();
            case "slop" -> slop();
            default -> throw new IllegalArgumentException(a[0]);
        }
    }

    static String hex(float f) {
        return Integer.toHexString(Float.floatToIntBits(f));
    }

    // ---------------------------------------------------------------- decay

    static final float[] DECAY_VELOCITIES = {
        0f, 0.5f, 1f, 1.0000001f, 1.5f, 2f, 10f, 50f, 100f, 333.3f, 1000f, 2500f, 5000f, 8000f,
        12345.678f, 21000f, 28000f, 50000f, 1e6f, Float.MAX_VALUE, Float.POSITIVE_INFINITY, Float.NaN,
        -0.5f, -1f, -1.5f, -2f, -100f, -1000f, -4321.5f, -8000f, -21000f, -28000f, -1e6f,
        Float.NEGATIVE_INFINITY,
    };

    /** Línea: densidad v iv duración destino : t valor velocidad ... */
    static void decay(String variant) {
        float friction = ViewConfiguration.getScrollFriction();
        float[] densities = variant.equals("main") ? new float[] {1f, 2f, 2.625f, 3f, 3.5f} : new float[] {2.625f};
        StringBuilder sb = new StringBuilder();
        sb.append("# rozamiento ").append(friction).append('\n');
        TwoWayConverter<Float, AnimationVector1D> conv = VectorConvertersKt.getVectorConverter(FloatCompanionObject.INSTANCE);
        for (float d : densities) {
            DecayAnimationSpec<Float> spec = DecayAnimationSpecKt.generateDecayAnimationSpec(
                    new SplineBasedFloatDecayAnimationSpec(DensityKt.Density(d, 1f)));
            float[] initialValues = variant.equals("main") && d == 2.625f ? new float[] {0f, 250.5f} : new float[] {0f};
            for (float iv : initialValues) {
                for (float v : DECAY_VELOCITIES) {
                    DecayAnimation<Float, AnimationVector1D> anim = new DecayAnimation<>(spec, conv, iv, v);
                    long dur = anim.getDurationNanos();
                    float target = anim.getTargetValue();
                    sb.append(hex(friction)).append(' ').append(hex(d)).append(' ').append(hex(v)).append(' ')
                      .append(hex(iv)).append(' ').append(dur).append(' ').append(hex(target)).append(" :");
                    for (long t : playTimes(dur)) {
                        float value = anim.getValueFromNanos(t);
                        float vel = anim.getVelocityVectorFromNanos(t).getValue();
                        sb.append(' ').append(t).append(' ').append(hex(value)).append(' ').append(hex(vel));
                    }
                    sb.append("   # d=").append(d).append(" v=").append(v).append(" iv=").append(iv)
                      .append(" dur=").append(dur).append(" destino=").append(target).append('\n');
                }
            }
        }
        System.out.print(sb);
    }

    static long[] playTimes(long dur) {
        long[] fixed = {
            -1_000_000L, 0L, 999_999L, 1_000_000L, 8_333_333L, 16_666_667L, 33_333_333L, 100_000_000L,
            250_000_000L, 500_000_000L, 1_000_000_000L, 2_000_000_000L, 10_000_000_000L,
        };
        List<Long> out = new ArrayList<>();
        for (long t : fixed) out.add(t);
        if (dur > 0 && dur < Long.MAX_VALUE / 4) {
            out.add(dur / 3);
            out.add(dur / 2);
            out.add(dur - 1_000_000L);
            out.add(dur - 1L);
            out.add(dur);
            out.add(dur + 1L);
        }
        long[] r = new long[out.size()];
        for (int i = 0; i < r.length; i++) r[i] = out.get(i);
        return r;
    }

    // ---------------------------------------------------------------- fling

    /** Reloj de fotogramas: t0 y pasos cíclicos. */
    static final class Clock extends AbstractCoroutineContextElement implements MonotonicFrameClock {
        final long t0;
        final long[] steps;
        int frame;

        Clock(long t0, long[] steps) {
            super(MonotonicFrameClock.Key);
            this.t0 = t0;
            this.steps = steps;
        }

        long time(int k) {
            long t = t0;
            for (int i = 0; i < k; i++) t += steps[i % steps.length];
            return t;
        }

        @Override
        public <R> Object withFrameNanos(Function1<? super Long, ? extends R> onFrame, Continuation<? super R> c) {
            long t = time(frame++);
            return onFrame.invoke(t);
        }
    }

    /** Contenedor con topes: consume lo pedido hasta agotar el margen de cada lado. */
    static final class Bounded implements ScrollScope {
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

    static long[] steps(double hz) {
        long[] s = new long[(int) Math.round(hz)];
        long prev = 0;
        for (int i = 0; i < s.length; i++) {
            long next = Math.round((i + 1) * 1e9 / hz);
            s[i] = next - prev;
            prev = next;
        }
        return s;
    }

    static void fling() throws Exception {
        long t0 = 5_000_000_000_123L;
        Random rnd = new Random(1311);
        long[] jitter = new long[64];
        for (int i = 0; i < jitter.length; i++) jitter[i] = 16_666_667L + rnd.nextInt(4_000_001) - 2_000_000;
        Object[][] patterns = {
            {"60", steps(60)},
            {"90", steps(90)},
            {"120", steps(120)},
            {"jank", new long[] {16_666_667, 16_666_666, 33_333_334, 16_666_667, 50_000_000, 8_333_333, 16_666_667, 100_000_000, 16_666_666, 1_000_000}},
            {"jitter", jitter},
        };
        StringBuilder sb = new StringBuilder();
        float friction = ViewConfiguration.getScrollFriction();
        sb.append("R ").append(hex(friction)).append(' ').append(t0).append("   # rozamiento ").append(friction)
          .append(", primer fotograma\n");
        for (Object[] p : patterns) {
            sb.append("P ").append(p[0]);
            for (long s : (long[]) p[1]) sb.append(' ').append(s);
            sb.append('\n');
        }
        Object[][] bounds = {
            {"libre", Float.POSITIVE_INFINITY, Float.POSITIVE_INFINITY},
            {"caja", 300f, 40f},
            {"justo", 2.5f, 2.5f},
        };
        Class<?> dfb = Class.forName("androidx.compose.foundation.gestures.DefaultFlingBehavior");
        Constructor<?> ctor = dfb.getConstructor(DecayAnimationSpec.class, Class.forName("androidx.compose.ui.MotionDurationScale"),
                int.class, Class.forName("kotlin.jvm.internal.DefaultConstructorMarker"));
        for (float d : new float[] {1f, 2f, 2.625f, 3.5f}) {
            float max = Math.round(8000f * d);
            float[] vs = {
                0.5f, 1f, 1.0000001f, 1.5f, 7f, 30f, 150f, 300f, 900f, 2000f, 5000f, max,
                -0.5f, -1f, -1.0000001f, -1.5f, -7f, -30f, -150f, -300f, -900f, -2000f, -5000f, -max,
            };
            Density density = DensityKt.Density(d, 1f);
            for (float v : vs) {
                for (Object[] b : bounds) {
                    for (Object[] p : patterns) {
                        boolean free = b[0].equals("libre");
                        if (!free && p[0].equals("90")) continue;
                        DecayAnimationSpec<Float> spec = DecayAnimationSpecKt.generateDecayAnimationSpec(
                                new SplineBasedFloatDecayAnimationSpec(density));
                        FlingBehavior behavior = (FlingBehavior) ctor.newInstance(spec, null, 2, null);
                        Clock clock = new Clock(t0, (long[]) p[1]);
                        Bounded scope = new Bounded((Float) b[1], (Float) b[2]);
                        Object left = BuildersKt.runBlocking(clock,
                                (s, cont) -> behavior.performFling(scope, v, (Continuation<? super Float>) cont));
                        sb.append("F ").append(hex(d)).append(' ').append(hex(v)).append(' ').append(p[0]).append(' ')
                          .append(b[0]).append(' ').append(scope.deltas.size()).append(' ').append(hex((Float) left));
                        for (float delta : scope.deltas) sb.append(' ').append(hex(delta));
                        sb.append('\n');
                    }
                }
            }
        }
        System.out.print(sb);
    }

    // ---------------------------------------------------------------- velocity

    static final Method ADD_CHANGE;
    static final Method CALC_MAX;
    static final Method CALC;
    static final Method VELOCITY_Y;
    static final Constructor<?> CHANGE;
    static final Constructor<?> HISTORICAL;
    static final int TOUCH;

    static {
        try {
            Class<?> vtk = Class.forName("androidx.compose.ui.input.pointer.util.VelocityTrackerKt");
            ADD_CHANGE = vtk.getMethod("addPointerInputChange-0AR0LA0", VelocityTracker.class, PointerInputChange.class, long.class);
            CALC_MAX = VelocityTracker.class.getMethod("calculateVelocity-AH228Gc", long.class);
            CALC = VelocityTracker.class.getMethod("calculateVelocity-9UxMQ8M");
            VELOCITY_Y = Class.forName("androidx.compose.ui.unit.Velocity").getMethod("getY-impl", long.class);
            Class<?> marker = Class.forName("kotlin.jvm.internal.DefaultConstructorMarker");
            CHANGE = PointerInputChange.class.getConstructor(long.class, long.class, long.class, boolean.class, float.class,
                    long.class, long.class, boolean.class, boolean.class, int.class, List.class, long.class, float.class,
                    long.class, long.class, marker);
            HISTORICAL = HistoricalChange.class.getConstructor(long.class, long.class, float.class, long.class, long.class, marker);
            Class<?> ptc = Class.forName("androidx.compose.ui.input.pointer.PointerType$Companion");
            Object companion = Class.forName("androidx.compose.ui.input.pointer.PointerType").getField("Companion").get(null);
            TOUCH = (Integer) ptc.getMethod("getTouch-T8wyACA").invoke(companion);
        } catch (ReflectiveOperationException e) {
            throw new ExceptionInInitializerError(e);
        }
    }

    /** Un evento de la traza: tipo (D, M, U), tiempo, posición e historial. */
    record Ev(char kind, long t, float y, long[] ht, float[] hy) {}

    /** Construye trazas y las pasa por el medidor original como DragGestureNode. */
    static final class Traces {
        final StringBuilder sb = new StringBuilder();

        void trace(String name, float maxVelocity, List<Ev> events) throws Exception {
            sb.append("T ").append(name).append(' ').append(hex(maxVelocity)).append('\n');
            VelocityTracker tracker = new VelocityTracker();
            boolean prevPressed = false;
            long prevT = 0;
            float prevY = 0;
            for (Ev e : events) {
                boolean pressed = e.kind != 'U';
                if (e.kind == 'D') {
                    prevPressed = false;
                    prevT = e.t;
                    prevY = e.y;
                }
                List<HistoricalChange> hist = new ArrayList<>();
                for (int h = 0; h < e.ht.length; h++) {
                    long pos = OffsetKt.Offset(0f, e.hy[h]);
                    hist.add((HistoricalChange) HISTORICAL.newInstance(e.ht[h], pos, 1f, 0L, pos, null));
                }
                long pos = OffsetKt.Offset(0f, e.y);
                PointerInputChange change = (PointerInputChange) CHANGE.newInstance(1L, e.t, pos, pressed, 1f, prevT,
                        OffsetKt.Offset(0f, prevY), prevPressed, false, TOUCH, hist, 0L, 1f, 0L, pos, null);
                // DragGestureNode.preProcessVelocity: addPointerInputChange(change, rootOffset = Offset.Zero).
                ADD_CHANGE.invoke(null, tracker, change, OffsetKt.Offset(0f, 0f));
                long vmax = (Long) CALC_MAX.invoke(tracker, VelocityKt.Velocity(maxVelocity, maxVelocity));
                long vfree = (Long) CALC.invoke(tracker);
                sb.append(e.kind).append(' ').append(e.t).append(' ').append(hex(e.y));
                for (int h = 0; h < e.ht.length; h++) sb.append(' ').append(e.ht[h]).append(' ').append(hex(e.hy[h]));
                sb.append(" = ").append(hex((Float) VELOCITY_Y.invoke(null, vmax))).append(' ')
                  .append(hex((Float) VELOCITY_Y.invoke(null, vfree)));
                sb.append("   # ").append(e.kind).append(" t=").append(e.t).append(" y=").append(e.y)
                  .append(" v=").append(VELOCITY_Y.invoke(null, vmax)).append('\n');
                prevPressed = pressed;
                prevT = e.t;
                prevY = e.y;
            }
        }
    }

    static Ev d(long t, float y) {
        return new Ev('D', t, y, new long[0], new float[0]);
    }

    static Ev m(long t, float y) {
        return new Ev('M', t, y, new long[0], new float[0]);
    }

    static Ev u(long t, float y) {
        return new Ev('U', t, y, new long[0], new float[0]);
    }

    /** Movimiento a velocidad (px/ms) y aceleración (px/ms²) constantes, con pasos dados. */
    static List<Ev> motion(long t0, float y0, long[] steps, float v, float acc, long liftAfter) {
        List<Ev> ev = new ArrayList<>();
        ev.add(d(t0, y0));
        long t = t0;
        float y = y0;
        for (long s : steps) {
            t += s;
            float dt = t - t0;
            y = y0 + v * dt + 0.5f * acc * dt * dt;
            ev.add(m(t, y));
        }
        ev.add(u(t + liftAfter, y));
        return ev;
    }

    static long[] repeat(long step, int n) {
        long[] s = new long[n];
        java.util.Arrays.fill(s, step);
        return s;
    }

    static void velocity() throws Exception {
        Traces tr = new Traces();
        long[] sixty = new long[12];
        for (int i = 0; i < sixty.length; i++) sixty[i] = i % 3 == 2 ? 16 : 17;
        tr.trace("regular60-constante", 21000f, motion(1000, 500f, sixty, -2.5f, 0f, 8));
        tr.trace("regular60-positiva", 8000f, motion(1000, 120f, sixty, 1.75f, 0f, 4));
        tr.trace("regular120-acelera", 21000f, motion(52_000, 900f, repeat(8, 20), -0.5f, -0.02f, 3));
        tr.trace("regular120-frena", 28000f, motion(52_000, 100f, repeat(8, 20), 4f, -0.1f, 5));
        tr.trace("regular240", 16000f, motion(7_777, 300f, repeat(4, 40), 3.1f, 0f, 2));
        for (long pause : new long[] {0, 30, 39, 40, 41, 45, 100}) {
            tr.trace("pausa-antes-de-soltar-" + pause, 21000f, motion(3_000, 800f, repeat(16, 10), -3f, 0f, pause));
        }
        // Pausa a mitad (más de 40 ms entre muestras).
        List<Ev> gap = new ArrayList<>(motion(9_000, 600f, repeat(16, 6), -2f, 0f, 0));
        gap.remove(gap.size() - 1);
        long tg = gap.get(gap.size() - 1).t;
        float yg = gap.get(gap.size() - 1).y;
        for (int i = 1; i <= 5; i++) gap.add(m(tg + 45 + 16L * i, yg + 1.2f * (45 + 16 * i)));
        gap.add(u(tg + 45 + 16 * 5 + 7, yg));
        tr.trace("hueco-a-mitad", 21000f, gap);
        // Cambio de sentido.
        List<Ev> rev = new ArrayList<>();
        rev.add(d(2_000, 400f));
        float y = 400f;
        for (int i = 1; i <= 16; i++) {
            y += i <= 8 ? 30f : -24f;
            rev.add(m(2_000 + 12L * i, y));
        }
        rev.add(u(2_000 + 12 * 16 + 6, y));
        tr.trace("cambio-de-sentido", 21000f, rev);
        List<Ev> rev2 = new ArrayList<>();
        rev2.add(d(2_000, 400f));
        y = 400f;
        for (int i = 1; i <= 16; i++) {
            y += i <= 13 ? -40f : 15f;
            rev2.add(m(2_000 + 16L * i, y));
        }
        rev2.add(u(2_000 + 16 * 16 + 2, y));
        tr.trace("cambio-tardio", 21000f, rev2);
        // Muchas muestras: el búfer circular da la vuelta y manda el horizonte de 100 ms.
        tr.trace("largo-5ms", 21000f, motion(20_000, 2000f, repeat(5, 60), -1.7f, 0.004f, 1));
        tr.trace("largo-3ms", 21000f, motion(20_000, 2000f, repeat(3, 45), 2.2f, 0f, 1));
        // Pocas muestras.
        tr.trace("solo-bajar-y-soltar", 21000f, List.of(d(100, 50f), u(130, 50f)));
        tr.trace("una-muestra-movida", 21000f, List.of(d(100, 50f), m(116, 80f), u(120, 80f)));
        tr.trace("dos-muestras-movidas", 21000f, List.of(d(100, 50f), m(116, 80f), m(132, 140f), u(133, 140f)));
        // Historial por lotes (MotionEvent con muestras intermedias), con tiempos repetidos.
        List<Ev> batch = new ArrayList<>();
        batch.add(d(5_000, 1000f));
        long tb = 5_000;
        float yb = 1000f;
        for (int i = 0; i < 8; i++) {
            long[] ht = {tb + 4, tb + 8, tb + 12};
            float[] hy = {yb - 9f, yb - 19f, yb - 30f};
            tb += 16;
            yb -= 42f + i;
            batch.add(new Ev('M', tb, yb, ht, hy));
        }
        batch.add(new Ev('M', tb, yb - 3f, new long[] {tb, tb}, new float[] {yb - 1f, yb - 2f}));
        batch.add(u(tb + 3, yb - 3f));
        tr.trace("lotes-con-historial", 28000f, batch);
        List<Ev> same = new ArrayList<>();
        same.add(d(800, 10f));
        for (int i = 1; i <= 6; i++) {
            same.add(m(800 + 10L * i, 10f + 25f * i));
            same.add(m(800 + 10L * i, 12f + 25f * i));
        }
        same.add(u(861, 162f));
        tr.trace("tiempos-repetidos", 21000f, same);
        // Rápido: se recorta al máximo.
        tr.trace("rapido-positivo", 8000f, motion(1_000, 0f, repeat(8, 10), 50f, 0f, 1));
        tr.trace("rapido-negativo", 21000f, motion(1_000, 5000f, repeat(8, 10), -60f, 0f, 1));
        tr.trace("muy-rapido", 28000f, motion(1_000, 0f, repeat(4, 10), 400f, 0f, 1));
        // Lento, sub-píxel, quieto.
        tr.trace("subpixel", 21000f, motion(1_000, 333.33f, repeat(16, 10), 0.0007f, 0f, 2));
        tr.trace("quieto", 21000f, motion(1_000, 333.33f, repeat(16, 10), 0f, 0f, 2));
        // Tiempos de uptime grandes.
        tr.trace("uptime-grande", 21000f, motion(987_654_321L, 1234.5f, sixty, -2.2f, 0.01f, 5));
        // El mismo medidor para dos gestos: el segundo DOWN vacía el historial.
        List<Ev> two = new ArrayList<>(motion(1_000, 500f, repeat(16, 6), -2f, 0f, 3));
        two.addAll(motion(1_300, 200f, repeat(16, 4), 3f, 0f, 60));
        tr.trace("dos-gestos", 21000f, two);
        // Trazas al azar: intervalos irregulares, velocidad variable y pausas.
        Random rnd = new Random(20261214);
        for (int n = 0; n < 60; n++) {
            List<Ev> ev = new ArrayList<>();
            long t = 10_000L + rnd.nextInt(1_000_000);
            float yy = 200f + rnd.nextFloat() * 1600f;
            ev.add(d(t, yy));
            int moves = 1 + rnd.nextInt(30);
            float vel = (rnd.nextFloat() - 0.5f) * 12f;
            for (int i = 0; i < moves; i++) {
                long dt = 1 + rnd.nextInt(rnd.nextInt(10) == 0 ? 60 : 22);
                vel += (rnd.nextFloat() - 0.5f) * 1.5f;
                int nh = rnd.nextInt(4) == 0 ? 1 + rnd.nextInt(4) : 0;
                long[] ht = new long[nh];
                float[] hy = new float[nh];
                for (int h = 0; h < nh; h++) {
                    t += 1 + rnd.nextInt(5);
                    yy += vel * 3f + (rnd.nextFloat() - 0.5f);
                    ht[h] = t;
                    hy[h] = yy;
                }
                t += dt;
                yy += vel * dt + (rnd.nextFloat() - 0.5f) * 2f;
                ev.add(new Ev('M', t, yy, ht, hy));
            }
            ev.add(u(t + rnd.nextInt(50), yy));
            float max = new float[] {8000f, 16000f, 21000f, 28000f}[rnd.nextInt(4)];
            tr.trace("azar-" + n, max, ev);
        }
        System.out.print(tr.sb);
    }

    // ---------------------------------------------------------------- slop

    static void slop() throws Exception {
        Class<?> tsd = Class.forName("androidx.compose.foundation.gestures.TouchSlopDetector");
        Constructor<?> ctor = tsd.getConstructor(Orientation.class, long.class, Class.forName("kotlin.jvm.internal.DefaultConstructorMarker"));
        Method post = tsd.getMethod("getPostSlopOffset-qto3Fdw", long.class, float.class, boolean.class);
        Class<?> offset = Class.forName("androidx.compose.ui.geometry.Offset");
        Method getY = offset.getMethod("getY-impl", long.class);
        Method minus = offset.getMethod("minus-MK-Hz9U", long.class, long.class);
        long unspecified = 0x7fc00000_7fc00000L;
        StringBuilder sb = new StringBuilder();
        Random rnd = new Random(8);
        for (float slop : new float[] {8f, 16f, 21f, 24f, 28f, 0.5f}) {
            for (int n = 0; n < 40; n++) {
                Object det = ctor.newInstance(Orientation.Vertical, OffsetKt.Offset(0f, 0f), null);
                float x = 100f + rnd.nextFloat() * 900f;
                float y = 100f + rnd.nextFloat() * 1800f;
                long prev = OffsetKt.Offset(x, y);
                sb.append("S ").append(hex(slop)).append(' ').append(hex(x)).append(' ').append(hex(y));
                int steps = 1 + rnd.nextInt(14);
                float dir = rnd.nextBoolean() ? 1f : -1f;
                for (int i = 0; i < steps; i++) {
                    // Pasos sub-píxel, de ida y vuelta y en diagonal.
                    float dy = (rnd.nextFloat() * (n % 3 == 0 ? 1.5f : 7f) - (n % 5 == 0 ? 3f : 0.4f)) * dir;
                    float dx = (rnd.nextFloat() - 0.5f) * 12f;
                    x += dx;
                    y += dy;
                    long cur = OffsetKt.Offset(x, y);
                    long change = (Long) minus.invoke(null, cur, prev);
                    long r = (Long) post.invoke(det, change, slop, true);
                    sb.append(" | ").append(hex(x)).append(' ').append(hex(y)).append(' ')
                      .append(r == unspecified ? "-" : hex((Float) getY.invoke(null, r)));
                    prev = cur;
                }
                sb.append('\n');
            }
        }
        System.out.print(sb);
    }
}
