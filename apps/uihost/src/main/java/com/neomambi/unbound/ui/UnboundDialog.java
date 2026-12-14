package com.neomambi.unbound.ui;

import android.app.Activity;
import android.app.Dialog;
import android.content.Context;
import android.graphics.Outline;
import android.os.Build;
import android.view.ContextThemeWrapper;
import android.view.Gravity;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewGroup;
import android.view.ViewOutlineProvider;
import android.view.Window;
import android.view.WindowManager;
import android.view.accessibility.AccessibilityEvent;
import android.widget.FrameLayout;

/**
 * Ventana de un nodo {@code Dialog}, como {@code DialogWrapper} de
 * androidx.compose.ui 1.13.0 ({@code AndroidDialog.android.kt}) con
 * {@code DialogProperties()} por defecto: tema {@code DialogWindowTheme} sobre
 * el de la actividad, sin título, fondo transparente, centrada, ancho de la
 * plataforma ({@code usePlatformDefaultWidth}) y {@code decorFitsSystemWindows}.
 *
 * <p>Atrás, Esc y un toque fuera del contenido no la cierran: piden cerrarla
 * ({@code onDismissRequest}) y la app decide; se cierra cuando la app deja de
 * declarar el diálogo. {@link #cancel()} no hace nada, como en Compose.
 */
final class UnboundDialog extends Dialog {

    interface Listener {
        void dismissRequest();
    }

    /** {@code DialogWrapper.maxSupportedElevation}. */
    private static final float MAX_SUPPORTED_ELEVATION_DP = 8f;

    private final ContentLayout layout;
    private final Listener listener;
    private boolean pressOutside;

    UnboundDialog(Activity activity, View content, boolean rtl, Listener listener) {
        super(new ContextThemeWrapper(activity, R.style.UnboundDialogWindowTheme));
        this.listener = listener;
        Window window = getWindow();
        if (window == null) {
            throw new IllegalStateException("el diálogo no tiene ventana");
        }
        window.requestFeature(Window.FEATURE_NO_TITLE);
        window.setBackgroundDrawableResource(android.R.color.transparent);
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            window.setDecorFitsSystemWindows(true);
        }
        window.setGravity(Gravity.CENTER);

        layout = new ContentLayout(getContext());
        // DialogProperties.windowTitle por defecto.
        setTitle("");
        layout.setClipChildren(false);
        layout.setElevation(MAX_SUPPORTED_ELEVATION_DP * activity.getResources().getDisplayMetrics().density);
        layout.setOutlineProvider(new ViewOutlineProvider() {
            @Override
            public void getOutline(View view, Outline result) {
                result.setRect(0, 0, view.getWidth(), view.getHeight());
                result.setAlpha(0f);
            }
        });
        if (window.getDecorView() instanceof ViewGroup decor) {
            disableClipping(decor);
        }
        layout.addView(content, new FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));
        setContentView(layout);

        // updateParameters: SecureFlagPolicy.Inherit, dirección, ancho de la
        // plataforma, toque fuera y teclado.
        Window owner = activity.getWindow();
        boolean secure = owner != null
                && (owner.getAttributes().flags & WindowManager.LayoutParams.FLAG_SECURE) != 0;
        window.setFlags(secure ? WindowManager.LayoutParams.FLAG_SECURE : 0,
                WindowManager.LayoutParams.FLAG_SECURE);
        setRtl(rtl);
        // Alto siempre WRAP_CONTENT (DialogLayout.updateProperties).
        window.setLayout(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        setCanceledOnTouchOutside(true);
        window.setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_ADJUST_UNSPECIFIED);
    }

    /** {@code LocalLayoutDirection} de la app. */
    void setRtl(boolean rtl) {
        layout.setLayoutDirection(rtl ? View.LAYOUT_DIRECTION_RTL : View.LAYOUT_DIRECTION_LTR);
    }

    private static void disableClipping(ViewGroup g) {
        g.setClipChildren(false);
        if (g instanceof ContentLayout) {
            return;
        }
        for (int i = 0; i < g.getChildCount(); i++) {
            if (g.getChildAt(i) instanceof ViewGroup c) {
                disableClipping(c);
            }
        }
    }

    /** Como {@code DialogWrapper.cancel}: la ventana no se cierra sola. */
    @Override
    public void cancel() {}

    /**
     * Eventos que envía la propia ventana (aparecer, recibir el foco): con
     * {@code Dialog} su texto sería el de todas las vistas del contenido, y
     * TalkBack lo tomaría como título y leería el diálogo entero al abrirse.
     * En Compose el contenido es una sola {@code AndroidComposeView} sin vistas
     * de texto, así que el texto queda vacío y lo que se anuncia es el título
     * del panel. Mismos datos que {@code Dialog}, sin el texto del contenido.
     */
    @Override
    public boolean dispatchPopulateAccessibilityEvent(AccessibilityEvent event) {
        super.dispatchPopulateAccessibilityEvent(event);
        return true;
    }

    /** {@code onBackPressedDispatcher} con {@code dismissOnBackPress}. */
    @Override
    @SuppressWarnings("deprecation")
    public void onBackPressed() {
        listener.dismissRequest();
    }

    @Override
    public boolean onKeyUp(int keyCode, KeyEvent event) {
        if (event.isTracking() && !event.isCanceled() && keyCode == KeyEvent.KEYCODE_ESCAPE) {
            listener.dismissRequest();
            return true;
        }
        return super.onKeyUp(keyCode, event);
    }

    /** {@code DialogWrapper.onTouchEvent} con {@code dismissOnClickOutside}. */
    @Override
    public boolean onTouchEvent(MotionEvent event) {
        boolean result = super.onTouchEvent(event);
        if (!layout.isInsideContent(event)) {
            switch (event.getActionMasked()) {
                case MotionEvent.ACTION_DOWN -> {
                    pressOutside = true;
                    result = true;
                }
                case MotionEvent.ACTION_UP -> {
                    if (pressOutside) {
                        listener.dismissRequest();
                        result = true;
                        pressOutside = false;
                    }
                }
                case MotionEvent.ACTION_CANCEL -> pressOutside = false;
                default -> {}
            }
        } else {
            switch (event.getActionMasked()) {
                case MotionEvent.ACTION_DOWN, MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL ->
                        pressOutside = false;
                default -> {}
            }
        }
        return result;
    }

    /**
     * {@code DialogLayout} con {@code usePlatformDefaultWidth} y
     * {@code decorFitsSystemWindows}: mide su hijo con {@code AT_MOST} en lo
     * que dejan la ventana y el relleno, y lo coloca ocupando todo su interior
     * ({@code AbstractComposeView.internalOnLayout}).
     */
    static final class ContentLayout extends FrameLayout {
        ContentLayout(Context ctx) {
            super(ctx);
        }

        @Override
        protected void onMeasure(int widthSpec, int heightSpec) {
            View child = getChildAt(0);
            if (child == null) {
                super.onMeasure(widthSpec, heightSpec);
                return;
            }
            int width = MeasureSpec.getSize(widthSpec);
            int height = MeasureSpec.getSize(heightSpec);
            int widthMode = MeasureSpec.getMode(widthSpec);
            int heightMode = MeasureSpec.getMode(heightSpec);
            int hp = getPaddingLeft() + getPaddingRight();
            int vp = getPaddingTop() + getPaddingBottom();
            int remainingWidth = Math.max(0, width - hp);
            int remainingHeight = Math.max(0, height - vp);
            int childWidthSpec = widthMode == MeasureSpec.UNSPECIFIED ? widthSpec
                    : MeasureSpec.makeMeasureSpec(remainingWidth, MeasureSpec.AT_MOST);
            int childHeightSpec = heightMode == MeasureSpec.UNSPECIFIED ? heightSpec
                    : MeasureSpec.makeMeasureSpec(remainingHeight, MeasureSpec.AT_MOST);
            child.measure(childWidthSpec, childHeightSpec);
            int w = switch (widthMode) {
                case MeasureSpec.EXACTLY -> width;
                case MeasureSpec.AT_MOST -> Math.min(width, child.getMeasuredWidth() + hp);
                default -> child.getMeasuredWidth() + hp;
            };
            int h = switch (heightMode) {
                case MeasureSpec.EXACTLY -> height;
                case MeasureSpec.AT_MOST -> Math.min(height, child.getMeasuredHeight() + vp);
                default -> child.getMeasuredHeight() + vp;
            };
            setMeasuredDimension(w, h);
        }

        @Override
        protected void onLayout(boolean changed, int l, int t, int r, int b) {
            View child = getChildAt(0);
            if (child != null) {
                child.layout(getPaddingLeft(), getPaddingTop(), r - l - getPaddingRight(), b - t - getPaddingBottom());
            }
        }

        /** {@code DialogLayout.isInsideContent}. */
        boolean isInsideContent(MotionEvent event) {
            float x = event.getX();
            float y = event.getY();
            if (!Float.isFinite(x) || !Float.isFinite(y)) {
                return false;
            }
            View child = getChildAt(0);
            if (child == null) {
                return false;
            }
            int left = getLeft() + child.getLeft();
            int right = left + child.getWidth();
            int top = getTop() + child.getTop();
            int bottom = top + child.getHeight();
            int ix = Math.round(x);
            int iy = Math.round(y);
            return ix >= left && ix <= right && iy >= top && iy <= bottom;
        }
    }
}
