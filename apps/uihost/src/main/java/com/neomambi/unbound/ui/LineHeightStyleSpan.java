package com.neomambi.unbound.ui;

import android.graphics.Paint;
import android.graphics.Rect;
import android.os.Build;
import android.text.TextPaint;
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
 *
 * <p>También porta los rellenos que {@code TextLayout} añade arriba y abajo
 * ({@code getLineHeightPaddings} y {@code getVerticalPaddings} en
 * {@code TextLayout.android.kt}): cuando la fuente es más alta que el
 * interlineado (árabe, por ejemplo), Compose no recorta la primera ni la
 * última línea. Aquí ese relleno se suma a la propia línea, que da el mismo
 * alto y la misma línea base que el relleno exterior de Compose sin que el
 * TextView recorte los trazos que suben por encima de la caja.
 * Derivado de AOSP/androidx bajo Apache-2.0.
 */
final class LineHeightStyleSpan implements LineHeightSpan.WithDensity {

    private static final float TOP_RATIO = 0.5f;

    private final float lineHeight;
    private final int startIndex;
    private final int endIndex;
    private int firstAscent = Integer.MIN_VALUE;
    private int ascent = Integer.MIN_VALUE;
    private int descent = Integer.MIN_VALUE;
    private int lastDescent = Integer.MIN_VALUE;
    /** fm.ascent − firstAscent: negativo si el interlineado recorta la fuente arriba. */
    private int firstAscentDiff;
    /** lastDescent − fm.descent: negativo si la recorta abajo. */
    private int lastDescentDiff;
    private final Rect bounds = new Rect();

    LineHeightStyleSpan(float lineHeightPx, int startIndex, int endIndex) {
        this.lineHeight = lineHeightPx;
        this.startIndex = startIndex;
        this.endIndex = endIndex;
    }

    /**
     * Para un texto editable: la primera y la última línea son las de donde
     * esté el span en cada momento (cubre todo el texto). Como Compose crea
     * spans nuevos en cada maquetación, el campo pone uno nuevo en cada
     * cambio de texto y así las métricas se calculan de nuevo.
     */
    static LineHeightStyleSpan editable(float lineHeightPx) {
        return new LineHeightStyleSpan(lineHeightPx, -1, -1);
    }

    @Override
    public void chooseHeight(CharSequence text, int start, int end, int spanstartv, int lineHeight,
            Paint.FontMetricsInt fm) {
        chooseHeight(text, start, end, spanstartv, lineHeight, fm, null);
    }

    @Override
    public void chooseHeight(CharSequence text, int start, int end, int spanstartv, int lineHeight,
            Paint.FontMetricsInt fm, TextPaint paint) {
        int currentHeight = fm.descent - fm.ascent;
        if (currentHeight <= 0) {
            return;
        }
        int first = startIndex;
        int last = endIndex;
        if (first < 0 && text instanceof android.text.Spanned s) {
            first = s.getSpanStart(this);
            last = s.getSpanEnd(this);
        }
        boolean isFirstLine = start == first;
        boolean isLastLine = end == last;
        if (firstAscent == Integer.MIN_VALUE) {
            calculateTargetMetrics(fm);
        }
        // getLineHeightPaddings: top = |firstAscentDiff| y, tal cual en Compose,
        // bottom = max(top, |lastDescentDiff|) solo si lastDescentDiff < 0.
        int topPad = firstAscentDiff < 0 ? -firstAscentDiff : 0;
        int bottomPad = lastDescentDiff < 0 ? Math.max(topPad, -lastDescentDiff) : 0;
        int top = firstAscent;
        int bottom = lastDescent;
        if (paint != null && !fallbackLineSpacingApplied()) {
            // getVerticalPaddings: sin espaciado de las fuentes de reserva,
            // Compose deja sitio a los trazos que salen de la línea.
            if (isFirstLine) {
                paint.getTextBounds(text, start, end, bounds);
                topPad = Math.max(topPad, bounds.top < firstAscent ? firstAscent - bounds.top : 0);
            }
            if (isLastLine) {
                paint.getTextBounds(text, start, end, bounds);
                bottomPad = Math.max(bottomPad, bounds.bottom > lastDescent ? bounds.bottom - lastDescent : 0);
            }
        }
        fm.ascent = isFirstLine ? top - topPad : ascent;
        fm.descent = isLastLine ? bottom + bottomPad : descent;
    }

    /**
     * {@code TextLayout.isFallbackLinespacingApplied}: Compose pide siempre el
     * espaciado de las fuentes de reserva, que StaticLayout aplica desde API 28.
     */
    private static boolean fallbackLineSpacingApplied() {
        return Build.VERSION.SDK_INT >= 28;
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
        firstAscentDiff = fm.ascent - firstAscent;
        lastDescentDiff = lastDescent - fm.descent;
    }
}
