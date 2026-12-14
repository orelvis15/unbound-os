package com.neomambi.unbound.ui;

/**
 * Curva de frenado de un fling de Compose: distancia, duración, posición y
 * velocidad en cada instante, igual que en Android.
 *
 * <p>Porta, de animation 1.13.0, {@code SplineBasedFloatDecayAnimationSpec}
 * (lo que devuelven {@code rememberSplineBasedDecay()} y
 * {@code splineBasedDecay(density)}, la curva de {@code DefaultFlingBehavior}),
 * {@code FlingCalculator} con su {@code FlingInfo} y {@code AndroidFlingSpline}
 * con {@code computeSplineInfo}; y de animation-core 1.13.0
 * {@code DecayAnimation} para un {@code Float} ({@link Animation}). La
 * aritmética es la misma operación a operación, con los mismos pasos entre
 * {@code float}, {@code double} y {@code long}.
 *
 * <p>Los dos valores que Compose lee de Android se pasan al construir: el
 * rozamiento ({@code ViewConfiguration.getScrollFriction()}, 0,015 en AOSP,
 * configurable por {@code config_scrollFriction}) y la densidad
 * ({@code LocalDensity}, {@code DisplayMetrics.density}). Sin llamadas al
 * marco: se prueba en la JVM. Derivado de AOSP/androidx bajo Apache-2.0.
 */
final class SplineDecay {

    /** {@code GravityEarth}: gravedad terrestre en m/s². */
    private static final float GRAVITY_EARTH = 9.80665f;

    /** {@code InchesPerMeter}. */
    private static final float INCHES_PER_METER = 39.37f;

    /** {@code DecelerationRate}: {@code (ln(0.78) / ln(0.9)).toFloat()}. */
    private static final float DECELERATION_RATE = (float) (Math.log(0.78) / Math.log(0.9));

    /**
     * {@code absVelocityThreshold} de {@code SplineBasedFloatDecayAnimationSpec}:
     * cero, así que la velocidad final de la animación es ±0.
     */
    static final float ABS_VELOCITY_THRESHOLD = 0f;

    private final float friction;

    /** {@code magicPhysicalCoefficient}: deceleración en píxeles para la densidad. */
    private final float magicPhysicalCoefficient;

    /**
     * @param friction rozamiento de la plataforma, {@code ViewConfiguration.getScrollFriction()}
     * @param density densidad de la pantalla ({@code Density.density})
     */
    SplineDecay(float friction, float density) {
        this.friction = friction;
        this.magicPhysicalCoefficient = computeDeceleration(0.84f, density);
    }

    /** {@code computeDeceleration(friction, density)} de FlingCalculator.kt. */
    private static float computeDeceleration(float friction, float density) {
        return GRAVITY_EARTH * INCHES_PER_METER * density * 160f * friction;
    }

    /** {@code FlingCalculator.getSplineDeceleration}. */
    private double splineDeceleration(float velocity) {
        return Spline.deceleration(velocity, friction * magicPhysicalCoefficient);
    }

    /** {@code FlingCalculator.flingDuration}: duración en milisegundos. */
    long flingDuration(float velocity) {
        double l = splineDeceleration(velocity);
        double decelMinusOne = DECELERATION_RATE - 1.0;
        return (long) (1000.0 * Math.exp(l / decelMinusOne));
    }

    /** {@code FlingCalculator.flingDistance}: distancia absoluta en píxeles. */
    float flingDistance(float velocity) {
        double l = splineDeceleration(velocity);
        double decelMinusOne = DECELERATION_RATE - 1.0;
        return (float) (friction * magicPhysicalCoefficient * Math.exp(DECELERATION_RATE / decelMinusOne * l));
    }

    /** {@code FlingCalculator.flingInfo}. */
    FlingInfo flingInfo(float velocity) {
        double l = splineDeceleration(velocity);
        double decelMinusOne = DECELERATION_RATE - 1.0;
        return new FlingInfo(
                velocity,
                (float) (friction * magicPhysicalCoefficient * Math.exp(DECELERATION_RATE / decelMinusOne * l)),
                (long) (1000.0 * Math.exp(l / decelMinusOne)));
    }

    /** {@code SplineBasedFloatDecayAnimationSpec.getTargetValue}. */
    float getTargetValue(float initialValue, float initialVelocity) {
        return initialValue + flingDistance(initialVelocity) * Math.signum(initialVelocity);
    }

    /** {@code SplineBasedFloatDecayAnimationSpec.getValueFromNanos}. */
    float getValueFromNanos(long playTimeNanos, float initialValue, float initialVelocity) {
        long playTimeMillis = playTimeNanos / 1_000_000L;
        return initialValue + flingInfo(initialVelocity).position(playTimeMillis);
    }

    /** {@code SplineBasedFloatDecayAnimationSpec.getDurationNanos}. */
    long getDurationNanos(float initialValue, float initialVelocity) {
        return flingDuration(initialVelocity) * 1_000_000L;
    }

    /** {@code SplineBasedFloatDecayAnimationSpec.getVelocityFromNanos}. */
    float getVelocityFromNanos(long playTimeNanos, float initialValue, float initialVelocity) {
        long playTimeMillis = playTimeNanos / 1_000_000L;
        return flingInfo(initialVelocity).velocity(playTimeMillis);
    }

    /** Animación de frenado que parte de {@code initialValue} con {@code initialVelocity}. */
    Animation animation(float initialValue, float initialVelocity) {
        return new Animation(this, initialValue, initialVelocity);
    }

    /**
     * {@code FlingCalculator.FlingInfo}: un fling ya calculado. Las unidades de
     * la velocidad (píxeles/s) dan las de la distancia y la duración (ms).
     */
    static final class FlingInfo {
        final float initialVelocity;
        final float distance;
        final long duration;

        FlingInfo(float initialVelocity, float distance, long duration) {
            this.initialVelocity = initialVelocity;
            this.distance = distance;
            this.duration = duration;
        }

        /** {@code FlingInfo.position(time)}, con el tiempo en milisegundos. */
        float position(long time) {
            float splinePos = duration > 0 ? time / (float) duration : 1f;
            return distance * Math.signum(initialVelocity) * Spline.distanceCoefficient(splinePos);
        }

        /** {@code FlingInfo.velocity(time)}, con el tiempo en milisegundos. */
        float velocity(long time) {
            float splinePos = duration > 0 ? time / (float) duration : 1f;
            return Spline.velocityCoefficient(splinePos) * Math.signum(initialVelocity) * distance / duration * 1000.0f;
        }
    }

    /**
     * {@code DecayAnimation<Float, AnimationVector1D>} con esta curva: fija el
     * destino, la duración y la velocidad final al crearse, y devuelve el
     * destino y esa velocidad final cuando el tiempo de juego llega a la
     * duración ({@code isFinishedFromNanos}).
     */
    static final class Animation {
        private final SplineDecay spec;
        final float initialValue;
        final float initialVelocity;
        final float targetValue;
        final long durationNanos;
        final float endVelocity;

        Animation(SplineDecay spec, float initialValue, float initialVelocity) {
            this.spec = spec;
            this.initialValue = initialValue;
            this.initialVelocity = initialVelocity;
            this.targetValue = spec.getTargetValue(initialValue, initialVelocity);
            // VectorizedFloatDecaySpec.getDurationNanos: maxOf(0L, ...). Con velocidades
            // enormes la duración en ms satura y ×1e6 desborda a negativo: queda 0.
            this.durationNanos = Math.max(0L, spec.getDurationNanos(initialValue, initialVelocity));
            // endVelocity.coerceIn(-absVelocityThreshold, absVelocityThreshold): con
            // umbral cero queda ±0 (o NaN si la velocidad final lo es).
            float end = spec.getVelocityFromNanos(durationNanos, initialValue, initialVelocity);
            this.endVelocity = coerceIn(end, -ABS_VELOCITY_THRESHOLD, ABS_VELOCITY_THRESHOLD);
        }

        /** {@code Animation.isFinishedFromNanos}. */
        boolean isFinishedFromNanos(long playTimeNanos) {
            return playTimeNanos >= durationNanos;
        }

        /** {@code DecayAnimation.getValueFromNanos}. */
        float getValueFromNanos(long playTimeNanos) {
            if (!isFinishedFromNanos(playTimeNanos)) {
                return spec.getValueFromNanos(playTimeNanos, initialValue, initialVelocity);
            }
            return targetValue;
        }

        /** {@code DecayAnimation.getVelocityVectorFromNanos}, para una dimensión. */
        float getVelocityFromNanos(long playTimeNanos) {
            if (!isFinishedFromNanos(playTimeNanos)) {
                return spec.getVelocityFromNanos(playTimeNanos, initialValue, initialVelocity);
            }
            return endVelocity;
        }
    }

    /** {@code Float.coerceIn} de kotlin-stdlib, con el mismo trato de NaN y de ±0. */
    static float coerceIn(float value, float minimumValue, float maximumValue) {
        if (minimumValue > maximumValue) {
            throw new IllegalArgumentException("Cannot coerce value to an empty range: maximum "
                    + maximumValue + " is less than minimum " + minimumValue + '.');
        }
        if (value < minimumValue) {
            return minimumValue;
        }
        if (value > maximumValue) {
            return maximumValue;
        }
        return value;
    }

    /**
     * {@code AndroidFlingSpline}: la curva de {@code android.widget.Scroller},
     * muestreada en 100 tramos y recorrida por interpolación lineal.
     */
    static final class Spline {

        private Spline() {}

        /** {@code Inflection}: las tangentes se cruzan en (Inflection, 1). */
        private static final float INFLECTION = 0.35f;
        private static final float START_TENSION = 0.5f;
        private static final float END_TENSION = 1.0f;
        private static final float P1 = START_TENSION * INFLECTION;
        private static final float P2 = 1.0f - END_TENSION * (1.0f - INFLECTION);

        private static final int NB_SAMPLES = 100;
        private static final float[] SPLINE_POSITIONS = new float[NB_SAMPLES + 1];
        private static final float[] SPLINE_TIMES = new float[NB_SAMPLES + 1];

        static {
            computeSplineInfo(SPLINE_POSITIONS, SPLINE_TIMES, NB_SAMPLES);
        }

        /** {@code computeSplineInfo} de SplineBasedDecay.kt. */
        private static void computeSplineInfo(float[] splinePositions, float[] splineTimes, int nbSamples) {
            float xMin = 0.0f;
            float yMin = 0.0f;
            for (int i = 0; i < nbSamples; i++) {
                float alpha = (float) i / nbSamples;
                float xMax = 1.0f;
                float x;
                float tx;
                float coef;
                while (true) {
                    x = xMin + (xMax - xMin) / 2.0f;
                    coef = 3.0f * x * (1.0f - x);
                    tx = coef * ((1.0f - x) * P1 + x * P2) + x * x * x;
                    if (Math.abs(tx - alpha) < 1E-5) {
                        break;
                    }
                    if (tx > alpha) {
                        xMax = x;
                    } else {
                        xMin = x;
                    }
                }
                splinePositions[i] = coef * ((1.0f - x) * START_TENSION + x) + x * x * x;
                float yMax = 1.0f;
                float y;
                float dy;
                while (true) {
                    y = yMin + (yMax - yMin) / 2.0f;
                    coef = 3.0f * y * (1.0f - y);
                    dy = coef * ((1.0f - y) * START_TENSION + y) + y * y * y;
                    if (Math.abs(dy - alpha) < 1E-5) {
                        break;
                    }
                    if (dy > alpha) {
                        yMax = y;
                    } else {
                        yMin = y;
                    }
                }
                splineTimes[i] = coef * ((1.0f - y) * P1 + y * P2) + y * y * y;
            }
            splineTimes[nbSamples] = 1.0f;
            splinePositions[nbSamples] = splineTimes[nbSamples];
        }

        /**
         * {@code flingPosition(time).distanceCoefficient}: fracción de la distancia
         * recorrida en el progreso {@code time} (0 a 1, se recorta a ese rango).
         */
        static float distanceCoefficient(float time) {
            float clampedTime = coerceIn(time, 0f, 1f);
            int index = (int) (NB_SAMPLES * clampedTime);
            float distanceCoef = 1f;
            if (index < NB_SAMPLES) {
                float tInf = (float) index / NB_SAMPLES;
                float tSup = (float) (index + 1) / NB_SAMPLES;
                float dInf = SPLINE_POSITIONS[index];
                float dSup = SPLINE_POSITIONS[index + 1];
                float velocityCoef = (dSup - dInf) / (tSup - tInf);
                distanceCoef = dInf + (clampedTime - tInf) * velocityCoef;
            }
            return distanceCoef;
        }

        /**
         * {@code flingPosition(time).velocityCoefficient}: velocidad instantánea en
         * distancias totales por unidad de progreso; 0 al final.
         */
        static float velocityCoefficient(float time) {
            float clampedTime = coerceIn(time, 0f, 1f);
            int index = (int) (NB_SAMPLES * clampedTime);
            float velocityCoef = 0f;
            if (index < NB_SAMPLES) {
                float tInf = (float) index / NB_SAMPLES;
                float tSup = (float) (index + 1) / NB_SAMPLES;
                float dInf = SPLINE_POSITIONS[index];
                float dSup = SPLINE_POSITIONS[index + 1];
                velocityCoef = (dSup - dInf) / (tSup - tInf);
            }
            return velocityCoef;
        }

        /** {@code AndroidFlingSpline.deceleration}: {@code ln(Inflection·|v| / friction)}. */
        static double deceleration(float velocity, float friction) {
            return Math.log(INFLECTION * Math.abs(velocity) / (double) friction);
        }
    }
}
