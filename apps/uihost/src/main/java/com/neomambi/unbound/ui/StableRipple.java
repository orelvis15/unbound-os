package com.neomambi.unbound.ui;

import android.content.res.ColorStateList;
import android.graphics.drawable.Drawable;
import android.graphics.drawable.RippleDrawable;
import java.util.Arrays;

/**
 * {@link RippleDrawable} que no reacciona a que la ventana gane o pierda el
 * foco.
 *
 * <p>Desde Android 12 la onda tiene estilo «patterned». Con ese estilo, cada
 * cambio de estado sin foco ni puntero encima arranca una animación de fondo
 * de 80 ms hacia la opacidad 0, aunque ya esté en 0
 * ({@code exitPatternedBackgroundAnimation}). Al abrir o cerrar un diálogo,
 * todas las vistas de la ventana que pierde o gana el foco cambian de estado
 * ({@code state_window_focused}), así que cada onda redibuja su vista unos
 * fotogramas sin que se vea nada.
 *
 * <p>Compose usa esta misma onda de la plataforma, pero su
 * {@code RippleHostView} anula {@code refreshDrawableState} para que la vista
 * no le pase su estado. Aquí se ignoran solo los cambios de
 * {@code state_window_focused}; pulsado, foco, puntero y habilitado llegan
 * como siempre.
 */
final class StableRipple extends RippleDrawable {

    private int[] last;

    StableRipple(ColorStateList color, Drawable content, Drawable mask) {
        super(color, content, mask);
    }

    @Override
    protected boolean onStateChange(int[] stateSet) {
        int[] relevant = withoutWindowFocus(stateSet);
        if (last != null && Arrays.equals(last, relevant)) {
            return false;
        }
        last = relevant;
        return super.onStateChange(stateSet);
    }

    static int[] withoutWindowFocus(int[] stateSet) {
        int n = 0;
        for (int s : stateSet) {
            if (s != 0 && s != android.R.attr.state_window_focused) {
                n++;
            }
        }
        int[] out = new int[n];
        int i = 0;
        for (int s : stateSet) {
            if (s != 0 && s != android.R.attr.state_window_focused) {
                out[i++] = s;
            }
        }
        Arrays.sort(out);
        return out;
    }
}
