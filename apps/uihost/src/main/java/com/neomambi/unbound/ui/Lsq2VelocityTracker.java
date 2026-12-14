package com.neomambi.unbound.ui;

/**
 * Velocidad de un puntero en un eje, calculada como la calcula Compose al
 * soltar un gesto de desplazamiento.
 *
 * <p>Porta, de ui 1.13.0, el {@code VelocityTracker} que usa
 * {@code Modifier.scrollable}/{@code draggable}: en Android es
 * {@code Lsq2VelocityTracker} ({@code AndroidComposeUiFlags.isFrameworkVelocityTrackerEnabled}
 * es {@code false} por omisión, así que no se usa el {@code VelocityTracker}
 * del marco), con un {@code VelocityTracker1D} de estrategia {@code Lsq2}
 * (polinomio de grado 2 por mínimos cuadrados, {@code polyFitLeastSquares})
 * por eje. Como los ejes son independientes, basta uno: el del
 * desplazamiento.
 *
 * <ul>
 *   <li>Historial circular de 20 muestras; se usan las de los últimos 100 ms
 *       ({@code HorizonMilliseconds}) mientras dos seguidas no disten más de
 *       40 ms ({@code AssumePointerMoveStoppedMilliseconds}).
 *   <li>Con menos de 2 muestras la velocidad es 0
 *       ({@code ComposeUiFlags.isVelocityTrackerMinSampleSizeFixEnabled}, activo
 *       por omisión; con 2 el ajuste baja a grado 1).
 *   <li>Un DOWN vacía el historial; cada evento que no es UP añade sus muestras
 *       históricas y luego la actual; un UP no añade nada, pero vacía el
 *       historial si llega más de 40 ms después del evento anterior (b/238654963).
 *   <li>{@link #calculateVelocity(float)} devuelve 0 para 0 o NaN y recorta al
 *       máximo; el máximo es {@code ViewConfiguration.maximumFlingVelocity}
 *       ({@code scaledMaximumFlingVelocity}).
 * </ul>
 *
 * <p>Las posiciones son las del evento original ({@code originalEventPosition}:
 * {@code MotionEvent.getY(i)} y {@code getHistoricalY}) y los tiempos los de
 * {@code getEventTime()}/{@code getHistoricalEventTime()} en milisegundos.
 * Derivado de AOSP/androidx bajo Apache-2.0.
 */
final class Lsq2VelocityTracker {

    private static final int ASSUME_POINTER_MOVE_STOPPED_MILLISECONDS = 40;
    private static final int HISTORY_SIZE = 20;
    private static final int HORIZON_MILLISECONDS = 100;

    /** {@code minSampleSize} de Lsq2 con la corrección activa. */
    private static final int MIN_SAMPLE_SIZE = 2;

    /** Muestras en un búfer circular; la actual está en {@link #index}. */
    private final long[] sampleTimes = new long[HISTORY_SIZE];
    private final float[] sampleData = new float[HISTORY_SIZE];
    private final boolean[] samplePresent = new boolean[HISTORY_SIZE];
    private int index;

    private final float[] reusableDataPointsArray = new float[HISTORY_SIZE];
    private final float[] reusableTimeArray = new float[HISTORY_SIZE];
    private final float[] reusableVelocityCoefficients = new float[3];

    /** {@code Lsq2VelocityTracker.lastMoveEventTimeStamp}. */
    private long lastMoveEventTimeStamp;

    /**
     * {@code Lsq2VelocityTracker.addPointerInputChange} para este eje.
     *
     * @param changedToDown el puntero acaba de bajar ({@code changedToDownIgnoreConsumed})
     * @param changedToUp el puntero acaba de subir ({@code changedToUpIgnoreConsumed})
     * @param uptimeMillis tiempo del evento
     * @param position posición del evento en este eje
     * @param historySize muestras intermedias del evento (las no finitas ya descartadas)
     * @param historicalTimes sus tiempos, de la más antigua a la más reciente
     * @param historicalPositions sus posiciones
     */
    void addPointerInputChange(boolean changedToDown, boolean changedToUp, long uptimeMillis, float position,
            int historySize, long[] historicalTimes, float[] historicalPositions) {
        if (changedToDown) {
            resetTracking();
        }
        if (!changedToUp) {
            for (int h = 0; h < historySize; h++) {
                addDataPoint(historicalTimes[h], historicalPositions[h]);
            }
            addDataPoint(uptimeMillis, position);
        }
        if (changedToUp && (uptimeMillis - lastMoveEventTimeStamp) > 40L) {
            resetTracking();
        }
        lastMoveEventTimeStamp = uptimeMillis;
    }

    /** {@code VelocityTracker1D.addDataPoint}. */
    void addDataPoint(long timeMillis, float dataPoint) {
        index = (index + 1) % HISTORY_SIZE;
        sampleTimes[index] = timeMillis;
        sampleData[index] = dataPoint;
        samplePresent[index] = true;
    }

    /** {@code Lsq2VelocityTracker.resetTracking}. */
    void resetTracking() {
        java.util.Arrays.fill(samplePresent, false);
        index = 0;
        lastMoveEventTimeStamp = 0L;
    }

    /** {@code VelocityTracker1D.calculateVelocity()}: unidades por segundo, sin límite. */
    float calculateVelocity() {
        float[] dataPoints = reusableDataPointsArray;
        float[] time = reusableTimeArray;
        int sampleCount = 0;
        int index = this.index;

        // La muestra en index es la más reciente; si no hay, no hay velocidad.
        if (!samplePresent[index]) {
            return 0f;
        }
        long newestTime = sampleTimes[index];
        long previousTime = newestTime;

        // Desde la más reciente hacia atrás, mientras el movimiento sea continuo.
        do {
            if (!samplePresent[index]) {
                break;
            }
            long sampleTime = sampleTimes[index];
            float age = (float) (newestTime - sampleTime);
            float delta = (float) Math.abs(sampleTime - previousTime);
            previousTime = sampleTime;
            if (age > HORIZON_MILLISECONDS || delta > ASSUME_POINTER_MOVE_STOPPED_MILLISECONDS) {
                break;
            }
            dataPoints[sampleCount] = sampleData[index];
            time[sampleCount] = -age;
            index = (index == 0 ? HISTORY_SIZE : index) - 1;
            sampleCount += 1;
        } while (sampleCount < HISTORY_SIZE);

        if (sampleCount >= MIN_SAMPLE_SIZE) {
            // De unidades/ms a unidades/s.
            return calculateLeastSquaresVelocity(dataPoints, time, sampleCount) * 1000;
        }
        // Sin estimación posible aunque hubiera alguna posición.
        return 0f;
    }

    /**
     * {@code VelocityTracker1D.calculateVelocity(maximumVelocity)}, con NaN
     * como 0 ({@code toValidVelocity} de Draggable lo haría igual).
     */
    float calculateVelocity(float maximumVelocity) {
        if (!(maximumVelocity > 0f)) {
            throw new IllegalStateException(
                    "maximumVelocity should be a positive value. You specified=" + maximumVelocity);
        }
        float velocity = calculateVelocity();
        if (velocity == 0.0f || Float.isNaN(velocity)) {
            return 0.0f;
        } else if (velocity > 0) {
            return velocity > maximumVelocity ? maximumVelocity : velocity;
        } else {
            return velocity < -maximumVelocity ? -maximumVelocity : velocity;
        }
    }

    /** {@code calculateLeastSquaresVelocity}: coeficiente 1 del ajuste, en unidades/ms. */
    private float calculateLeastSquaresVelocity(float[] dataPoints, float[] time, int sampleCount) {
        return polyFitLeastSquares(time, dataPoints, sampleCount, 2, reusableVelocityCoefficients)[1];
    }

    /**
     * {@code polyFitLeastSquares} de VelocityTracker.kt: ajuste por mínimos
     * cuadrados con descomposición QR de Gram-Schmidt y peso 1 en cada punto.
     * Si el grado no es menor que el número de puntos, se trunca.
     */
    static float[] polyFitLeastSquares(float[] x, float[] y, int sampleCount, int degree, float[] coefficients) {
        if (degree < 1) {
            throw new IllegalArgumentException("The degree must be at positive integer");
        }
        if (sampleCount == 0) {
            throw new IllegalArgumentException("At least one point must be provided");
        }
        int truncatedDegree = degree >= sampleCount ? sampleCount - 1 : degree;

        int m = sampleCount;
        int n = truncatedDegree + 1;

        // Matriz A con las potencias de x (pesos 1).
        float[][] a = new float[n][m];
        for (int h = 0; h < m; h++) {
            a[0][h] = 1f;
            for (int i = 1; i < n; i++) {
                a[i][h] = a[i - 1][h] * x[h];
            }
        }

        // Gram-Schmidt: Q ortonormal por columnas, R triangular superior por filas.
        float[][] q = new float[n][m];
        float[][] r = new float[n][n];
        for (int j = 0; j < n; j++) {
            float[] w = q[j];
            System.arraycopy(a[j], 0, w, 0, m);

            for (int i = 0; i < j; i++) {
                float[] z = q[i];
                float dot = dot(w, z);
                for (int h = 0; h < m; h++) {
                    w[h] -= dot * z[h];
                }
            }

            float norm = (float) Math.sqrt(dot(w, w));
            float inverseNorm = 1.0f / (norm < 1e-6f ? 1e-6f : norm);
            for (int h = 0; h < m; h++) {
                w[h] *= inverseNorm;
            }

            float[] v = r[j];
            for (int i = 0; i < n; i++) {
                v[i] = i < j ? 0.0f : dot(w, a[i]);
            }
        }

        // R·B = Qᵀ·W·Y, de abajo a la derecha hacia arriba a la izquierda.
        for (int i = n - 1; i >= 0; i--) {
            float c = dot(q[i], y);
            float[] ri = r[i];
            for (int j = n - 1; j >= i + 1; j--) {
                c -= ri[j] * coefficients[j];
            }
            coefficients[i] = c / ri[i];
        }
        return coefficients;
    }

    /** {@code FloatArray.dot}: recorre los índices del primer vector. */
    private static float dot(float[] self, float[] a) {
        float result = 0.0f;
        for (int i = 0; i < self.length; i++) {
            result += self[i] * a[i];
        }
        return result;
    }
}
