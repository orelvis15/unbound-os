package com.neomambi.unbound.ui;

/**
 * Medida de una imagen como {@code Image(painter, contentScale =
 * ContentScale.Fit)} de Compose: port de {@code PainterNode.modifyConstraints}
 * y {@code calculateScaledSize} (compose-ui 1.13.0,
 * {@code ui/draw/PainterModifier.kt}, Apache-2.0) con
 * {@code sizeToIntrinsics = true}. El {@code Layout} interior de
 * {@code Image} mide lo mínimo de las cotas que le dejan.
 *
 * <p>El tamaño propio del dibujo es el de {@code Drawable.getIntrinsicWidth()}
 * y {@code getIntrinsicHeight()}, como {@code DrawablePainter}; un valor ≤ 0
 * es «sin especificar». Sin dibujo todavía (se carga aparte), el tamaño propio
 * no está especificado y la imagen mide lo mínimo de las cotas.
 */
final class ImageMeasure {

    private ImageMeasure() {}

    /** Cota sin límite, como {@code Constraints.Infinity}. */
    static final int INFINITY = Integer.MAX_VALUE;

    /**
     * Deja en {@code out} ancho y alto para las cotas dadas. {@code iw} e
     * {@code ih} son el tamaño propio en píxeles o ≤ 0 si no lo hay.
     */
    static void measure(int iw, int ih, int minW, int maxW, int minH, int maxH, int[] out) {
        int[] c = modify(iw, ih, minW, maxW, minH, maxH);
        out[0] = c[0];
        out[1] = c[2];
    }

    /**
     * {@code modifyConstraints}: {@code [minW, maxW, minH, maxH]} con las que
     * se mide el contenido (que ocupa el mínimo).
     */
    static int[] modify(int iw, int ih, int minW, int maxW, int minH, int maxH) {
        // painter.intrinsicSize.isSpecified: ancho y alto especificados (un
        // DrawablePainter con un lado ≤ 0 tiene Size.Unspecified entero).
        boolean useIntrinsic = iw > 0 && ih > 0;
        boolean bounded = maxW != INFINITY && maxH != INFINITY;
        boolean fixed = minW == maxW && minH == maxH;
        if ((!useIntrinsic && bounded) || fixed) {
            return new int[] {maxW, maxW, maxH, maxH};
        }
        int intrinsicW = useIntrinsic ? iw : minW;
        int intrinsicH = useIntrinsic ? ih : minH;
        int cw = clamp(intrinsicW, minW, maxW);
        int ch = clamp(intrinsicH, minH, maxH);
        float sw;
        float sh;
        if (!useIntrinsic) {
            sw = cw;
            sh = ch;
        } else if (cw != 0 && ch != 0) {
            // ContentScale.Fit: el menor de los dos factores, igual en ambos ejes.
            float scale = Math.min((float) cw / iw, (float) ch / ih);
            sw = iw * scale;
            sh = ih * scale;
        } else {
            sw = 0f;
            sh = 0f;
        }
        int w = clamp(Math.round(sw), minW, maxW);
        int h = clamp(Math.round(sh), minH, maxH);
        return new int[] {w, maxW, h, maxH};
    }

    /**
     * Intrínsecas de {@code PainterNode}: 0 = ancho mínimo, 1 = ancho máximo
     * (dado un alto), 2 = alto mínimo, 3 = alto máximo (dado un ancho). El
     * {@code Layout} de {@code Image} no tiene hijos: sus intrínsecas son 0.
     */
    static int intrinsic(int iw, int ih, int which, int value) {
        if (!(iw > 0 && ih > 0)) {
            return 0;
        }
        if (which < 2) {
            return Math.max(modify(iw, ih, 0, INFINITY, 0, value)[0], 0);
        }
        return Math.max(modify(iw, ih, 0, value, 0, INFINITY)[2], 0);
    }

    private static int clamp(int v, int min, int max) {
        return Math.max(min, Math.min(max, v));
    }
}
