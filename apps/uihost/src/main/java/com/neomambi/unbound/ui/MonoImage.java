// SPDX-License-Identifier: GPL-3.0-or-later
package com.neomambi.unbound.ui;

import android.content.Context;
import android.content.res.Resources;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.ColorFilter;
import android.graphics.Paint;
import android.graphics.PixelFormat;
import android.graphics.Rect;
import android.graphics.drawable.Drawable;

/**
 * Imagen de un bit por punto que compone la app (un código QR, por ejemplo),
 * con clave {@code mono:ANCHOxALTO:hex}: los puntos por filas, de arriba abajo
 * y de izquierda a derecha, ocho por byte empezando por el bit alto, sin
 * relleno entre filas; 1 es oscuro (negro) y 0 claro (blanco).
 *
 * <p>Se dibuja como {@code QRCodeWriter.renderResult} de ZXing: cada punto
 * ocupa el mismo número entero de píxeles, el mayor que cabe, y lo que sobra
 * queda en blanco repartido a los lados. Así los módulos salen nítidos y
 * todos iguales a cualquier tamaño. No tiene tamaño propio: ocupa lo que le
 * dé la medida.
 */
final class MonoImage implements ImageSource {

    static final String SCHEME = "mono";

    @Override
    public Drawable load(Context ctx, String key) {
        State s = parse(key);
        return s == null ? null : new MonoDrawable(s);
    }

    /** {@code ANCHOxALTO:hex}, o {@code null} si no cuadra. */
    static State parse(String key) {
        int x = key.indexOf('x');
        int colon = key.indexOf(':');
        if (x <= 0 || colon <= x + 1) {
            return null;
        }
        int w;
        int h;
        try {
            w = Integer.parseInt(key.substring(0, x));
            h = Integer.parseInt(key.substring(x + 1, colon));
        } catch (NumberFormatException e) {
            return null;
        }
        String hex = key.substring(colon + 1);
        if (w <= 0 || h <= 0 || w > 4096 || h > 4096 || hex.length() != ((long) w * h + 7) / 8 * 2) {
            return null;
        }
        byte[] bits = new byte[hex.length() / 2];
        for (int i = 0; i < bits.length; i++) {
            int hi = Character.digit(hex.charAt(2 * i), 16);
            int lo = Character.digit(hex.charAt(2 * i + 1), 16);
            if (hi < 0 || lo < 0) {
                return null;
            }
            bits[i] = (byte) (hi << 4 | lo);
        }
        return new State(w, h, bits);
    }

    /**
     * Posición de la imagen en {@code width}×{@code height} píxeles:
     * {@code [izquierda, arriba, lado del punto]}, como {@code renderResult}.
     */
    static int[] placement(int w, int h, int width, int height) {
        int outW = Math.max(width, w);
        int outH = Math.max(height, h);
        int multiple = Math.min(outW / w, outH / h);
        return new int[] {(outW - w * multiple) / 2, (outH - h * multiple) / 2, multiple};
    }

    static final class State extends Drawable.ConstantState {
        final int w;
        final int h;
        final byte[] bits;

        State(int w, int h, byte[] bits) {
            this.w = w;
            this.h = h;
            this.bits = bits;
        }

        boolean dark(int x, int y) {
            int i = y * w + x;
            return (bits[i >>> 3] >>> (7 - (i & 7)) & 1) != 0;
        }

        @Override
        public Drawable newDrawable() {
            return new MonoDrawable(this);
        }

        @Override
        public Drawable newDrawable(Resources res) {
            return new MonoDrawable(this);
        }

        @Override
        public int getChangingConfigurations() {
            return 0;
        }
    }

    static final class MonoDrawable extends Drawable {
        private final State state;
        private final Paint paint = new Paint();

        MonoDrawable(State state) {
            this.state = state;
            paint.setAntiAlias(false);
        }

        @Override
        public void draw(Canvas canvas) {
            Rect b = getBounds();
            if (b.isEmpty()) {
                return;
            }
            paint.setColor(Color.WHITE);
            canvas.drawRect(b, paint);
            int[] p = placement(state.w, state.h, b.width(), b.height());
            int m = p[2];
            paint.setColor(Color.BLACK);
            for (int y = 0; y < state.h; y++) {
                int top = b.top + p[1] + y * m;
                for (int x = 0; x < state.w; x++) {
                    if (state.dark(x, y)) {
                        int left = b.left + p[0] + x * m;
                        canvas.drawRect(left, top, left + m, top + m, paint);
                    }
                }
            }
        }

        @Override
        public void setAlpha(int alpha) {
            paint.setAlpha(alpha);
        }

        @Override
        public void setColorFilter(ColorFilter cf) {
            paint.setColorFilter(cf);
        }

        @Override
        public int getOpacity() {
            return PixelFormat.OPAQUE;
        }

        @Override
        public ConstantState getConstantState() {
            return state;
        }
    }
}
