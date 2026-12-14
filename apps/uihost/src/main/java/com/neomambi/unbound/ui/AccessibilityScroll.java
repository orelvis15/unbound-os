package com.neomambi.unbound.ui;

/**
 * Cuánto desplaza Compose un contenedor vertical con
 * {@code ACTION_SCROLL_FORWARD} / {@code ACTION_SCROLL_BACKWARD} de
 * accesibilidad.
 *
 * <p>Porta la rama de esas acciones en
 * {@code AndroidComposeViewAccessibilityDelegateCompat.performActionHelper}
 * (ui 1.13.0) para un nodo con {@code VerticalScrollAxisRange} y
 * {@code ScrollBy}, sin acciones de página ni {@code ProgressBarRangeInfo}
 * (listas y {@code verticalScroll}; un {@code Pager} pasa página en su lugar):
 *
 * <ul>
 *   <li>La cantidad es una ventana: {@code GetScrollViewportLength} si el nodo
 *       la da (las listas perezosas: {@code viewport − contentPadding}) o, si
 *       no, el alto del nodo en su padre ({@code boundsInParent().height}).
 *   <li>Hacia atrás se niega, y se vuelve a negar si el eje es
 *       {@code reverseScrolling}.
 *   <li>Solo se desplaza si se puede: cantidad negativa con valor > 0, o
 *       positiva con valor < máximo. Si no, la acción devuelve {@code false}.
 * </ul>
 *
 * <p>La cantidad va a {@code ScrollBy(0, cantidad)}, que Compose anima con un
 * muelle y aplica en unidades del estado (positiva = adelante). La horizontal
 * con {@code FORWARD}/{@code BACKWARD} se mira antes en Compose y aquí no se
 * porta: un contenedor solo vertical no tiene {@code HorizontalScrollAxisRange}.
 * Derivado de AOSP/androidx bajo Apache-2.0.
 */
final class AccessibilityScroll {

    private AccessibilityScroll() {}

    /**
     * Cantidad para {@code ScrollBy}, o 0 si la acción no desplaza (y devuelve
     * {@code false}).
     *
     * @param forward {@code ACTION_SCROLL_FORWARD} (si no, {@code BACKWARD})
     * @param viewportLength {@code GetScrollViewportLength}, o el alto del nodo
     * @param reverseScrolling {@code ScrollAxisRange.reverseScrolling}
     * @param value {@code ScrollAxisRange.value()}
     * @param maxValue {@code ScrollAxisRange.maxValue()}
     */
    static float verticalAmount(boolean forward, float viewportLength, boolean reverseScrolling, float value,
            float maxValue) {
        float amountToScroll = viewportLength;
        if (!forward) {
            amountToScroll = -amountToScroll;
        }
        if (reverseScrolling) {
            amountToScroll = -amountToScroll;
        }
        return canScroll(amountToScroll, value, maxValue) ? amountToScroll : 0f;
    }

    /** {@code ScrollAxisRange.canScroll(amount)}. */
    static boolean canScroll(float amount, float value, float maxValue) {
        return amount < 0 && value > 0 || amount > 0 && value < maxValue;
    }
}
