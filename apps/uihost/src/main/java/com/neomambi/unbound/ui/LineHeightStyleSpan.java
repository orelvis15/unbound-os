package com.neomambi.unbound.ui;

import android.graphics.Paint;
import android.text.style.LineHeightSpan;

/**
 * Interlineado fijo aplicado también a la primera y la última línea, como el
 * texto de Compose.
 *
 * <p>Porta {@code androidx.compose.ui.text.android.style.LineHeightStyleSpan}
 * (ui-text-android 1.13.0) en el modo {@code LineHeightStyle.Mode.Fixed} con
 * la alineación {@code Center} y sin recorte, que es el
 * {@code DefaultLineHeightStyle} de Material 3 1.4.0 ({@code TypographyTokens.kt}).
 * Un {@code TextView#setLineHeight} no basta: solo separa líneas sucesivas y
 * una etiqueta de una línea queda con la altura natural de la fuente.
 * Derivado de AOSP/androidx bajo Apache-2.0.
 */
final class LineHeightStyleSpan implements LineHeightSpan {

    /** Alineación {@code Center}: la mitad del espacio extra va arriba. */
    private static final float TOP_RATIO = 0.5f;

    private final float lineHeight;
    private final int startIndex;
    private final int endIndex;
    private int firstAscent = Integer.MIN_VALUE;
    private int ascent = Integer.MIN_VALUE;
    private int descent = Integer.MIN_VALUE;
    private int lastDescent = Integer.MIN_VALUE;

    LineHeightStyleSpan(float lineHeightPx, int startIndex, int endIndex) {
        this.lineHeight = lineHeightPx;
        this.startIndex = startIndex;
        this.endIndex = endIndex;
    }

    @Override
    public void chooseHeight(CharSequence text, int start, int end, int spanstartv, int lineHeight,
            Paint.FontMetricsInt fm) {
        int currentHeight = fm.descent - fm.ascent;
        if (currentHeight <= 0) {
            return;
        }
        boolean isFirstLine = start == startIndex;
        boolean isLastLine = end == endIndex;
        if (firstAscent == Integer.MIN_VALUE) {
            calculateTargetMetrics(fm);
        }
        fm.ascent = isFirstLine ? firstAscent : ascent;
        fm.descent = isLastLine ? lastDescent : descent;
    }

    private void calculateTargetMetrics(Paint.FontMetricsInt fm) {
        int currentHeight = fm.descent - fm.ascent;
        int ceiledLineHeight = (int) Math.ceil(lineHeight);
        int diff = ceiledLineHeight - currentHeight;
        int descentDiff = diff <= 0
                ? (int) Math.ceil(diff * TOP_RATIO)
                : (int) Math.ceil(diff * (1f - TOP_RATIO));
        descent = fm.descent + descentDiff;
        ascent = descent - ceiledLineHeight;
        // Modo Fixed sin recorte: primera y última línea con el mismo alto.
        firstAscent = ascent;
        lastDescent = descent;
    }
}
