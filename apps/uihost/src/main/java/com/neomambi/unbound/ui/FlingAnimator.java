package com.neomambi.unbound.ui;

/**
 * Un fling de un contenedor desplazable, fotograma a fotograma, como lo
 * anima Compose.
 *
 * <p>Porta {@code DefaultFlingBehavior.performFling} (foundation 1.13.0,
 * AbstractScrollableNode.kt) y el bucle de {@code animateDecay} /
 * {@code animate} / {@code doAnimationFrameWithScale} de animation-core
 * 1.13.0 (SuspendAnimation.kt) con un {@link SplineDecay}:
 *
 * <ul>
 *   <li>Solo hay animación si {@code |velocidad| > 1}; si no, el fling no hace
 *       nada y devuelve la velocidad entera ({@link #shouldAnimate}). Compose
 *       no aplica aquí {@code minimumFlingVelocity}.
 *   <li>El primer fotograma fija el inicio: su tiempo de juego es 0. En los
 *       siguientes, {@code ((frame − inicio) / escala).toLong()} con la escala
 *       de duración del fling, que es siempre 1
 *       ({@code DefaultScrollMotionDurationScale}: la escala de animaciones del
 *       sistema no afecta al fling); la resta pasa por {@code float}, como en
 *       el original.
 *   <li>Cada fotograma pide {@code scrollBy(valor − valorAnterior)} y se para si
 *       lo consumido difiere de lo pedido en más de 0,5 px (se llegó al final
 *       de la lista); la velocidad que queda es la de ese fotograma.
 *   <li>El último fotograma es el primero cuyo tiempo de juego alcanza la
 *       duración: lleva al destino exacto y deja velocidad ±0.
 * </ul>
 *
 * <p>Las unidades son las del estado desplazable: la velocidad y los deltas ya
 * van invertidos si el contenedor lo está ({@code reverseIfNeeded}). Derivado
 * de AOSP/androidx bajo Apache-2.0.
 */
final class FlingAnimator {

    /** {@code ScrollScope}: desplaza y devuelve lo que consumió. */
    interface ScrollScope {
        float scrollBy(float pixels);
    }

    /** Escala de duración del fling ({@code DefaultScrollMotionDurationScaleFactor}). */
    private static final float DURATION_SCALE = 1f;

    private final SplineDecay.Animation animation;
    private boolean running = true;
    private boolean started;
    private long startTimeNanos;
    private float lastValue;
    private float velocityLeft;
    private int frameCount;

    /**
     * Prepara el fling ({@code AnimationState(0f, initialVelocity)} y su
     * {@code DecayAnimation}). Antes llamar a {@link #shouldAnimate}: Compose
     * no crea la animación para velocidades de 1 o menos.
     */
    FlingAnimator(SplineDecay decay, float initialVelocity) {
        this.animation = decay.animation(0f, initialVelocity);
        this.velocityLeft = initialVelocity;
    }

    /**
     * {@code abs(initialVelocity) > 1f} de {@code DefaultFlingBehavior}: por
     * debajo, la curva daría NaN y el fling devuelve la velocidad sin moverse.
     */
    static boolean shouldAnimate(float initialVelocity) {
        return Math.abs(initialVelocity) > 1f;
    }

    /**
     * Un fotograma de Choreographer. Llama a {@code scope.scrollBy} una vez
     * con el delta de este fotograma (el primero puede ser casi cero) y
     * devuelve si el fling sigue después de él.
     *
     * @param frameTimeNanos tiempo del fotograma ({@code FrameCallback.doFrame})
     */
    boolean doFrame(long frameTimeNanos, ScrollScope scope) {
        if (!running) {
            return false;
        }
        if (!started) {
            started = true;
            startTimeNanos = frameTimeNanos;
        }
        long playTimeNanos = (long) ((float) (frameTimeNanos - startTimeNanos) / DURATION_SCALE);
        float value = animation.getValueFromNanos(playTimeNanos);
        float velocity = animation.getVelocityFromNanos(playTimeNanos);
        if (animation.isFinishedFromNanos(playTimeNanos)) {
            running = false;
        }
        float delta = value - lastValue;
        float consumed = scope.scrollBy(delta);
        lastValue = value;
        velocityLeft = velocity;
        // Evita errores de redondeo y se para si algo no se consumió.
        if (Math.abs(delta - consumed) > 0.5f) {
            running = false;
        }
        frameCount++;
        return running;
    }

    /** Corta el fling (otro gesto toma el desplazamiento); la velocidad queda la última. */
    void cancel() {
        running = false;
    }

    boolean isRunning() {
        return running;
    }

    /**
     * Lo que devuelve {@code performFling}: la velocidad del último fotograma
     * (±0 si llegó al final de la curva, la inicial si no hubo fotogramas).
     */
    float velocityLeft() {
        return velocityLeft;
    }

    /** Fotogramas animados ({@code lastAnimationCycleCount}). */
    int frameCount() {
        return frameCount;
    }

    /** Desplazamiento total si nada lo corta. */
    float targetValue() {
        return animation.targetValue;
    }

    long durationNanos() {
        return animation.durationNanos;
    }
}
