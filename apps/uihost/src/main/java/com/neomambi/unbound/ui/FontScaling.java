package com.neomambi.unbound.ui;

import java.util.Arrays;

/**
 * Escala de fuente no lineal de Compose: sp → dp y dp → sp para una escala.
 *
 * <p>Porta {@code androidx.compose.ui.unit.fontscaling.FontScaleConverterFactory},
 * {@code FontScaleConverterTable} y {@code MathUtils} (ui-unit 1.13.0) y la
 * conversión por defecto de {@code FontScaling.toDp}/{@code toSp}. Compose la
 * aplica en todas las versiones de Android, no solo desde API 34 como la
 * plataforma, así que el anfitrión usa esta copia y no
 * {@code TypedValue.applyDimension}. Los textos grandes crecen menos que los
 * pequeños: con escala 1,3, 14 sp pasan a 18,8 dp y 24 sp a 26,4 dp.
 *
 * <p>Las tablas interpoladas se guardan, como en androidx, y sirven de
 * extremo para las siguientes; la aritmética es la misma, operación a
 * operación, en {@code float}. Derivado de AOSP/androidx bajo Apache-2.0.
 */
final class FontScaling {

    private FontScaling() {}

    /** {@code FontScaleConverterFactory.MinScaleForNonLinear}. */
    private static final float MIN_SCALE_FOR_NON_LINEAR = 1.03f;
    private static final float SCALE_KEY_MULTIPLIER = 100f;
    private static final float[] COMMON_FONT_SIZES = {8f, 10f, 12f, 14f, 18f, 20f, 24f, 30f, 100f};

    /** Claves ordenadas y tablas, sustituidas enteras al escribir (copia y cambio). */
    private static int[] keys = new int[0];
    private static Table[] tables = new Table[0];

    static {
        put(1.15f, new Table(COMMON_FONT_SIZES, new float[] {9.2f, 11.5f, 13.8f, 16.4f, 19.8f, 21.8f, 25.2f, 30f, 100f}));
        put(1.3f, new Table(COMMON_FONT_SIZES, new float[] {10.4f, 13f, 15.6f, 18.8f, 21.6f, 23.6f, 26.4f, 30f, 100f}));
        put(1.5f, new Table(COMMON_FONT_SIZES, new float[] {12f, 15f, 18f, 22f, 24f, 26f, 28f, 30f, 100f}));
        put(1.8f, new Table(COMMON_FONT_SIZES, new float[] {14.4f, 18f, 21.6f, 24.4f, 27.6f, 30.8f, 32.8f, 34.8f, 100f}));
        put(2f, new Table(COMMON_FONT_SIZES, new float[] {16f, 20f, 24f, 26f, 30f, 34f, 36f, 38f, 100f}));
    }

    /** {@code FontScaleConverterFactory.isNonLinearFontScalingActive}. */
    static boolean nonLinearActive(float fontScale) {
        return fontScale >= MIN_SCALE_FOR_NON_LINEAR;
    }

    /** {@code FontScaling.toDp(TextUnit)} con la escala dada. */
    static float spToDp(float sp, float fontScale) {
        if (!nonLinearActive(fontScale)) {
            return sp * fontScale;
        }
        Table t = forScale(fontScale);
        return t == null ? sp * fontScale : t.spToDp(sp);
    }

    /** {@code FontScaling.toSp(Dp)} con la escala dada. */
    static float dpToSp(float dp, float fontScale) {
        if (!nonLinearActive(fontScale)) {
            return dp / fontScale;
        }
        Table t = forScale(fontScale);
        return t == null ? dp / fontScale : t.dpToSp(dp);
    }

    /** {@code FontScaleConverterFactory.forScale}. */
    static synchronized Table forScale(float fontScale) {
        if (!nonLinearActive(fontScale)) {
            return null;
        }
        int key = key(fontScale);
        int index = Arrays.binarySearch(keys, key);
        if (index >= 0) {
            return tables[index];
        }
        int lowerIndex = -(index + 1) - 1;
        int higherIndex = lowerIndex + 1;
        Table result;
        if (higherIndex >= keys.length) {
            // Por encima de la última tabla: escala lineal.
            result = new Table(new float[] {1f}, new float[] {fontScale});
        } else {
            float startScale;
            Table startTable;
            if (lowerIndex < 0) {
                startScale = 1f;
                startTable = new Table(COMMON_FONT_SIZES, COMMON_FONT_SIZES);
            } else {
                startScale = scaleFromKey(keys[lowerIndex]);
                startTable = tables[lowerIndex];
            }
            float endScale = scaleFromKey(keys[higherIndex]);
            float t = constrainedMap(0f, 1f, startScale, endScale, fontScale);
            result = interpolated(startTable, tables[higherIndex], t);
        }
        put(fontScale, result);
        return result;
    }

    private static Table interpolated(Table start, Table end, float t) {
        float[] dp = new float[COMMON_FONT_SIZES.length];
        for (int i = 0; i < COMMON_FONT_SIZES.length; i++) {
            float sp = COMMON_FONT_SIZES[i];
            dp[i] = lerp(start.spToDp(sp), end.spToDp(sp), t);
        }
        return new Table(COMMON_FONT_SIZES, dp);
    }

    private static int key(float fontScale) {
        return (int) (fontScale * SCALE_KEY_MULTIPLIER);
    }

    private static float scaleFromKey(int key) {
        return key / SCALE_KEY_MULTIPLIER;
    }

    private static synchronized void put(float fontScale, Table table) {
        int key = key(fontScale);
        int index = Arrays.binarySearch(keys, key);
        if (index >= 0) {
            Table[] t = tables.clone();
            t[index] = table;
            tables = t;
            return;
        }
        int at = -(index + 1);
        int[] k = new int[keys.length + 1];
        Table[] t = new Table[tables.length + 1];
        System.arraycopy(keys, 0, k, 0, at);
        System.arraycopy(tables, 0, t, 0, at);
        k[at] = key;
        t[at] = table;
        System.arraycopy(keys, at, k, at + 1, keys.length - at);
        System.arraycopy(tables, at, t, at + 1, tables.length - at);
        keys = k;
        tables = t;
    }

    // MathUtils.android.kt
    static float lerp(float start, float stop, float amount) {
        return start + (stop - start) * amount;
    }

    static float lerpInv(float a, float b, float value) {
        return a != b ? (value - a) / (b - a) : 0f;
    }

    static float constrainedMap(float rangeMin, float rangeMax, float valueMin, float valueMax, float value) {
        return lerp(rangeMin, rangeMax, Math.max(0f, Math.min(1f, lerpInv(valueMin, valueMax, value))));
    }

    /** {@code FontScaleConverterTable}. */
    static final class Table {
        private final float[] fromSp;
        private final float[] toDp;

        Table(float[] fromSp, float[] toDp) {
            this.fromSp = fromSp;
            this.toDp = toDp;
        }

        float spToDp(float sp) {
            return lookupAndInterpolate(sp, fromSp, toDp);
        }

        float dpToSp(float dp) {
            return lookupAndInterpolate(dp, toDp, fromSp);
        }

        private static float lookupAndInterpolate(float sourceValue, float[] sourceValues, float[] targetValues) {
            float sourceValuePositive = Math.abs(sourceValue);
            float sign = Math.signum(sourceValue);
            int index = Arrays.binarySearch(sourceValues, sourceValuePositive);
            if (index >= 0) {
                return sign * targetValues[index];
            }
            int lowerIndex = -(index + 1) - 1;
            float startSp;
            float endSp;
            float startDp;
            float endDp;
            if (lowerIndex >= sourceValues.length - 1) {
                startSp = sourceValues[sourceValues.length - 1];
                startDp = targetValues[sourceValues.length - 1];
                if (startSp == 0f) {
                    return 0f;
                }
                float scalingFactor = startDp / startSp;
                return sourceValue * scalingFactor;
            } else if (lowerIndex == -1) {
                startSp = 0f;
                startDp = 0f;
                endSp = sourceValues[0];
                endDp = targetValues[0];
            } else {
                startSp = sourceValues[lowerIndex];
                endSp = sourceValues[lowerIndex + 1];
                startDp = targetValues[lowerIndex];
                endDp = targetValues[lowerIndex + 1];
            }
            return sign * constrainedMap(startDp, endDp, startSp, endSp, sourceValuePositive);
        }
    }
}
