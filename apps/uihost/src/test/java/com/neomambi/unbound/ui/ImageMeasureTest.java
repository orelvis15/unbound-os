package com.neomambi.unbound.ui;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;

import org.junit.Test;

/**
 * Casos de {@code PainterNode.modifyConstraints} (compose-ui 1.13.0) con
 * {@code ContentScale.Fit}, calculados a mano sobre el código original.
 */
public class ImageMeasureTest {

    private static final int INF = ImageMeasure.INFINITY;

    private static int[] measure(int iw, int ih, int minW, int maxW, int minH, int maxH) {
        int[] out = new int[2];
        ImageMeasure.measure(iw, ih, minW, maxW, minH, maxH, out);
        return out;
    }

    @Test
    public void fixedConstraintsWin() {
        // Modifier.size(48.dp) con un icono adaptable de 108 dp: 126 x 126 px.
        assertArrayEquals(new int[] {126, 126}, measure(284, 284, 126, 126, 126, 126));
        // Sin dibujo todavía.
        assertArrayEquals(new int[] {126, 126}, measure(-1, -1, 126, 126, 126, 126));
    }

    @Test
    public void boundedWithoutIntrinsicSizeTakesTheMaximum() {
        // useIntrinsicSize falso y cotas acotadas: minW = maxW, minH = maxH.
        assertArrayEquals(new int[] {400, 300}, measure(-1, -1, 0, 400, 0, 300));
        assertArrayEquals(new int[] {400, 300}, measure(50, -1, 0, 400, 0, 300));
    }

    @Test
    public void intrinsicSizeIsScaledToFit() {
        // Cabe entera: el tamaño propio.
        assertArrayEquals(new int[] {100, 50}, measure(100, 50, 0, 400, 0, 300));
        // Más ancha que las cotas: se reduce manteniendo la proporción.
        assertArrayEquals(new int[] {400, 200}, measure(800, 400, 0, 400, 0, 300));
        // Más alta: manda el alto.
        assertArrayEquals(new int[] {150, 300}, measure(400, 800, 0, 400, 0, 300));
        // Ancho mínimo mayor que el dibujo: el destino es 200 x 50 y Fit
        // escala por el menor factor (1), así que el alto queda en 50 y el
        // ancho sube al mínimo al constreñirlo.
        assertArrayEquals(new int[] {200, 50}, measure(100, 50, 200, 400, 0, 300));
    }

    @Test
    public void unboundedWidthUsesTheIntrinsicWidth() {
        assertArrayEquals(new int[] {120, 60}, measure(120, 60, 0, INF, 0, 60));
        assertArrayEquals(new int[] {60, 30}, measure(120, 60, 0, INF, 0, 30));
        // Sin tamaño propio y sin cota: lo mínimo.
        assertArrayEquals(new int[] {0, 0}, measure(-1, -1, 0, INF, 0, INF));
    }

    @Test
    public void zeroConstrainedSideCollapsesToZero() {
        // calculateScaledSize devuelve Size.Zero si un lado es 0.
        assertArrayEquals(new int[] {0, 0}, measure(100, 50, 0, 0, 0, 300));
    }

    @Test
    public void intrinsicsFollowTheSameRule() {
        // Ancho dado un alto de 25: 100 x 50 a escala 0,5.
        assertEquals(50, ImageMeasure.intrinsic(100, 50, 0, 25));
        assertEquals(50, ImageMeasure.intrinsic(100, 50, 1, 25));
        // Alto dado un ancho de 400: cabe entera.
        assertEquals(50, ImageMeasure.intrinsic(100, 50, 2, 400));
        assertEquals(25, ImageMeasure.intrinsic(100, 50, 3, 50));
        assertEquals(0, ImageMeasure.intrinsic(-1, -1, 0, 100));
    }
}
