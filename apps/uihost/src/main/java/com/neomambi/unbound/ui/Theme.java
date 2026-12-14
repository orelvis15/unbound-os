package com.neomambi.unbound.ui;

import android.content.Context;
import android.content.res.ColorStateList;
import android.content.res.Configuration;
import android.graphics.Typeface;
import android.graphics.drawable.Drawable;
import android.graphics.drawable.GradientDrawable;
import android.os.Build;
import android.util.TypedValue;
import android.view.Gravity;
import android.widget.Button;
import android.widget.TextView;

/**
 * Valores de referencia de Material 3 (esquema base y escala tipográfica de
 * {@code androidx.compose.material3}: {@code ColorLightTokens},
 * {@code ColorDarkTokens}, {@code TypographyTokens}, {@code FilledButtonTokens}).
 */
final class Theme {

    /** Estilos de texto ({@code TextStyle} en Rust). */
    static final int BODY = 0;
    static final int BODY_SMALL = 1;
    static final int LABEL = 2;
    static final int TITLE = 3;
    static final int HEADLINE = 4;
    static final int BODY_MEDIUM = 5;
    static final int LABEL_SMALL = 6;
    static final int TITLE_MEDIUM = 7;

    final boolean dark;
    final float density;
    /** Escala de texto pedida por la app sobre la del sistema. */
    final float textScale;
    /**
     * Escala de fuente efectiva, la del sistema por la de la app: la
     * {@code fontScale} de la densidad de Compose.
     */
    final float fontScale;
    final int primary;
    final int onPrimary;
    final int surface;
    final int onSurface;
    final int onSurfaceVariant;
    final int primaryContainer;
    final int onPrimaryContainer;
    final int outline;
    /** Fondo de los diálogos (Neutral92 / Neutral17). */
    final int surfaceContainerHigh;

    Theme(Context ctx) {
        this(ctx, systemDark(ctx), 1f);
    }

    Theme(Context ctx, boolean dark, float textScale) {
        this.dark = dark;
        this.textScale = textScale > 0f ? textScale : 1f;
        density = ctx.getResources().getDisplayMetrics().density;
        fontScale = ctx.getResources().getConfiguration().fontScale * this.textScale;
        if (dark) {
            primary = 0xFFD0BCFF;
            onPrimary = 0xFF381E72;
            surface = 0xFF141218;
            onSurface = 0xFFE6E0E9;
            onSurfaceVariant = 0xFFCAC4D0;
            primaryContainer = 0xFF4F378B;
            onPrimaryContainer = 0xFFEADDFF;
            outline = 0xFF938F99;
            surfaceContainerHigh = 0xFF2B2930;
        } else {
            primary = 0xFF6750A4;
            onPrimary = 0xFFFFFFFF;
            surface = 0xFFFEF7FF;
            onSurface = 0xFF1D1B20;
            onSurfaceVariant = 0xFF49454F;
            primaryContainer = 0xFFEADDFF;
            onPrimaryContainer = 0xFF21005D;
            outline = 0xFF79747E;
            surfaceContainerHigh = 0xFFECE6F0;
        }
    }

    /**
     * Rol del esquema de color ({@code ColorRole} de unbound-ui), con los
     * valores de {@code lightColorScheme()}/{@code darkColorScheme()} de
     * material3 1.4.0 (ColorLightTokens/ColorDarkTokens).
     */
    int role(int id) {
        return switch (id) {
            case 0 -> primary;
            case 1 -> onPrimary;
            case 2 -> primaryContainer;
            case 3 -> onPrimaryContainer;
            case 4 -> surface;
            case 6 -> onSurfaceVariant;
            case 7 -> surfaceContainerHigh;
            default -> onSurface;
        };
    }

    static boolean systemDark(Context ctx) {
        int night = ctx.getResources().getConfiguration().uiMode & Configuration.UI_MODE_NIGHT_MASK;
        return night == Configuration.UI_MODE_NIGHT_YES;
    }

    /**
     * sp a píxeles como {@code TextUnit.toPx()} de Compose: escala no lineal
     * ({@link FontScaling}) con la del sistema por la de la app.
     */
    float spToPx(float sp) {
        return FontScaling.spToDp(sp, fontScale) * density;
    }

    int dp(float v) {
        return Math.round(v * density);
    }

    /** Tamaño, interlineado y espaciado (sp) y peso de cada estilo. */
    private static float[] spec(int style) {
        return switch (style) {
            // bodySmall
            case BODY_SMALL -> new float[] {12f, 16f, 0.4f, 400f};
            // labelLarge
            case LABEL -> new float[] {14f, 20f, 0.1f, 500f};
            // titleLarge
            case TITLE -> new float[] {22f, 28f, 0f, 400f};
            // headlineSmall
            case HEADLINE -> new float[] {24f, 32f, 0f, 400f};
            // bodyMedium (material3 1.4.0: 0,2 sp de espaciado)
            case BODY_MEDIUM -> new float[] {14f, 20f, 0.2f, 400f};
            // labelSmall
            case LABEL_SMALL -> new float[] {11f, 16f, 0.5f, 500f};
            // titleMedium (material3 1.4.0: 0,2 sp de espaciado)
            case TITLE_MEDIUM -> new float[] {16f, 24f, 0.2f, 500f};
            // bodyLarge
            default -> new float[] {16f, 24f, 0.5f, 400f};
        };
    }

    void text(TextView tv, int style) {
        text(tv, style, false);
    }

    /**
     * Como {@link #text(TextView, int)}; con {@code monospace}, la familia
     * monoespaciada del sistema con el peso del estilo
     * ({@code FontFamily.Monospace}).
     */
    void text(TextView tv, int style, boolean monospace) {
        float[] s = spec(style);
        float size = spToPx(s[0]);
        tv.setTextSize(TypedValue.COMPLEX_UNIT_PX, size);
        // Compose: LetterSpacingSpanPx(letterSpacing.toPx()) divide por el
        // tamaño del texto, y toPx() pasa por la misma escala no lineal; con
        // fuente grande el espaciado relativo crece (0,5 sp / 16 sp a 2,0:
        // 1 dp / 28 dp, no 1/32).
        tv.setLetterSpacing(s[2] == 0f ? 0f : spToPx(s[2]) / size);
        // Compose no añade el relleno de fuente (PlatformTextStyle por defecto).
        tv.setIncludeFontPadding(false);
        if (monospace) {
            tv.setTypeface(Build.VERSION.SDK_INT >= 28
                    ? Typeface.create(Typeface.MONOSPACE, (int) s[3], false)
                    : Typeface.MONOSPACE);
        } else if (Build.VERSION.SDK_INT >= 28) {
            tv.setTypeface(Typeface.create(Typeface.DEFAULT, (int) s[3], false));
        } else {
            tv.setTypeface(s[3] >= 500f ? Typeface.create("sans-serif-medium", Typeface.NORMAL) : Typeface.DEFAULT);
        }
    }

    /** Interlineado del estilo en píxeles. */
    float lineHeightPx(int style) {
        float[] s = spec(style);
        return lineHeightPx(s[0], s[1]);
    }

    /**
     * {@code resolveLineHeightInPx} (SpannableExtensions.android.kt): con la
     * escala no lineal activa (fontScale &gt; 1,05) el interlineado guarda su
     * proporción con el tamaño de letra ya escalado; si no, se convierte como
     * cualquier sp.
     */
    float lineHeightPx(float fontSp, float lineSp) {
        if ((double) fontScale > 1.05d) {
            float fontPx = spToPx(fontSp);
            float fontSpBack = FontScaling.dpToSp(fontPx / density, fontScale);
            float ratio = lineSp / fontSpBack;
            return ratio * fontPx;
        }
        return spToPx(lineSp);
    }

    /** Texto con el interlineado de Compose ({@link LineHeightStyleSpan}). */
    CharSequence styled(TextView tv, String text, int style) {
        if (text == null || text.isEmpty()) {
            return text == null ? "" : text;
        }
        android.text.SpannableString s = new android.text.SpannableString(text);
        s.setSpan(new LineHeightStyleSpan(lineHeightPx(style), 0, text.length()),
                0, text.length(), android.text.Spanned.SPAN_INCLUSIVE_INCLUSIVE);
        return s;
    }

    /** Botón relleno: contenedor de 40 dp dentro de un área táctil de 48 dp. */
    void filledButton(Button b, Integer container) {
        int bg = container != null ? container : primary;
        GradientDrawable shape = new GradientDrawable();
        shape.setCornerRadius(dp(20));
        shape.setColor(new ColorStateList(
                new int[][] {{-android.R.attr.state_enabled}, {}},
                new int[] {withAlpha(onSurface, 0.12f), bg}));
        GradientDrawable mask = new GradientDrawable();
        mask.setCornerRadius(dp(20));
        mask.setColor(0xFFFFFFFF);
        Drawable ripple = new StableRipple(
                ColorStateList.valueOf(withAlpha(onPrimary, 0.12f)), shape, mask);
        b.setBackground(new TouchTarget(ripple, b, dp(40)));
        b.setStateListAnimator(null);
        b.setAllCaps(false);
        b.setGravity(Gravity.CENTER);
        b.setMinHeight(dp(48));
        b.setMinimumHeight(dp(48));
        b.setMinWidth(dp(58));
        b.setMinimumWidth(dp(58));
        // ButtonDefaults.ContentPadding: 24 dp a los lados y 8 dp arriba y abajo.
        b.setPadding(dp(24), dp(8), dp(24), dp(8));
        b.setTextColor(new ColorStateList(
                new int[][] {{-android.R.attr.state_enabled}, {}},
                new int[] {withAlpha(onSurface, 0.38f), onPrimary}));
    }

    /**
     * {@code TextButton} de material3 1.4.0: sin contenedor (salvo que la app
     * pida uno), forma completa de 40 dp, texto primario y
     * {@code ButtonDefaults.TextButtonContentPadding} (12 dp a los lados y 8
     * arriba y abajo), con el mismo mínimo de 58 × 40 dp y área táctil de 48 dp
     * que {@code Button}.
     */
    void textButton(Button b, Integer container) {
        GradientDrawable shape = new GradientDrawable();
        shape.setCornerRadius(dp(20));
        int bg = container != null ? container : 0x00000000;
        shape.setColor(new ColorStateList(
                new int[][] {{-android.R.attr.state_enabled}, {}},
                new int[] {0x00000000, bg}));
        GradientDrawable mask = new GradientDrawable();
        mask.setCornerRadius(dp(20));
        mask.setColor(0xFFFFFFFF);
        Drawable ripple = new StableRipple(ColorStateList.valueOf(withAlpha(primary, 0.12f)), shape, mask);
        b.setBackground(new TouchTarget(ripple, b, dp(40)));
        b.setStateListAnimator(null);
        b.setAllCaps(false);
        b.setGravity(Gravity.CENTER);
        b.setMinHeight(dp(48));
        b.setMinimumHeight(dp(48));
        b.setMinWidth(dp(58));
        b.setMinimumWidth(dp(58));
        b.setPadding(dp(12), dp(8), dp(12), dp(8));
        // TextButtonTokens.DisabledLabelColor con DisabledLabelOpacity.
        b.setTextColor(new ColorStateList(
                new int[][] {{-android.R.attr.state_enabled}, {}},
                new int[] {withAlpha(onSurfaceVariant, 0.38f), primary}));
    }

    /**
     * Fondo de un botón como {@code minimumInteractiveComponentSize} de
     * Material 3: el contenedor mide lo que pide su contenido (al menos
     * {@code ButtonDefaults.MinHeight}, 40 dp) y queda centrado en un área
     * táctil de al menos 48 dp. Si el texto crece (fuente grande), el botón
     * crece con él y no queda margen; un margen fijo de 4 dp lo haría 8 dp más
     * alto que en Compose.
     */
    static final class TouchTarget extends android.graphics.drawable.DrawableWrapper {
        private final android.widget.TextView owner;
        private final int minContainer;

        TouchTarget(Drawable inner, android.widget.TextView owner, int minContainer) {
            super(inner);
            this.owner = owner;
            this.minContainer = minContainer;
        }

        @Override
        public void draw(android.graphics.Canvas canvas) {
            Drawable inner = getDrawable();
            if (inner == null) {
                return;
            }
            android.graphics.Rect b = getBounds();
            android.text.Layout layout = owner.getLayout();
            int content = layout == null ? b.height()
                    : layout.getHeight() + owner.getPaddingTop() + owner.getPaddingBottom();
            int container = Math.min(b.height(), Math.max(minContainer, content));
            int top = b.top + (b.height() - container) / 2;
            inner.setBounds(b.left, top, b.right, top + container);
            inner.draw(canvas);
        }
    }

    /** {@code RadioButtonDefaults.colors()}: primario elegido, onSurfaceVariant sin elegir. */
    ColorStateList radioTint() {
        return new ColorStateList(
                new int[][] {{-android.R.attr.state_enabled}, {android.R.attr.state_checked}, {}},
                new int[] {withAlpha(onSurface, 0.38f), primary, onSurfaceVariant});
    }

    /**
     * Fila de opción como la muestra de Material 3 (RadioGroupSample):
     * {@code Row(height 56, selectable, padding horizontal 16)} con
     * {@code RadioButton} (24 dp) y el texto con 16 dp delante. El círculo
     * queda centrado a 28 dp del inicio y el texto empieza a 56 dp.
     */
    void radioRow(android.widget.RadioButton r) {
        android.graphics.drawable.Drawable button = r.getButtonDrawable();
        if (button != null) {
            int w = button.getIntrinsicWidth();
            int inset = Math.max(0, dp(28) - w / 2);
            android.graphics.drawable.LayerDrawable row =
                    new android.graphics.drawable.LayerDrawable(new android.graphics.drawable.Drawable[] {button});
            row.setLayerInsetRelative(0, inset, 0, 0, 0);
            r.setButtonDrawable(row);
            r.setPaddingRelative(Math.max(0, dp(56) - inset - w), 0, dp(16), 0);
        }
        r.setBackground(rowRipple());
    }

    /** Onda de toda la fila (ripple de M3: onSurface al 10 %). */
    android.graphics.drawable.Drawable rowRipple() {
        return new StableRipple(
                ColorStateList.valueOf(withAlpha(onSurface, 0.10f)),
                null,
                new android.graphics.drawable.ColorDrawable(0xffffffff));
    }

    static int withAlpha(int color, float alpha) {
        return (Math.round(alpha * 255) << 24) | (color & 0x00FFFFFF);
    }
}
