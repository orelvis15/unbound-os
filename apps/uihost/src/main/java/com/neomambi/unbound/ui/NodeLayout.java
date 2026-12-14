package com.neomambi.unbound.ui;

import android.annotation.SuppressLint;
import android.content.Context;
import android.view.View;
import android.view.ViewGroup;
import android.widget.FrameLayout;
import android.widget.ScrollView;

/**
 * Contenedor sin política propia: coloca a cada hijo en el rectángulo que
 * calculó el motor de Rust. Solo la raíz llama al motor; los demás aplican lo
 * que la raíz les dejó en {@link Params}.
 */
@SuppressLint("ViewConstructor")
class NodeLayout extends ViewGroup {

    /** Posición y tamaño asignados, relativos al contenido del padre. */
    static final class Params extends ViewGroup.LayoutParams {
        int x;
        int y;

        Params() {
            super(0, 0);
        }
    }

    private final UnboundHost host;
    private final boolean root;
    /** Raíz de su pasada de medida: 0 la ventana, o el id de un diálogo. */
    long passRoot;
    /** Contenido de un {@link Scroll}: su tamaño no lo fija el padre. */
    boolean scrollContent;
    int contentWidth;
    int contentHeight;
    /** Última medida pedida a la raíz (para volver a colocar en el acto). */
    int lastWidthSpec = -1;
    int lastHeightSpec = -1;

    NodeLayout(Context ctx, UnboundHost host, boolean root) {
        super(ctx);
        this.host = host;
        this.root = root;
        setClipToPadding(true);
    }

    @Override
    protected void onMeasure(int widthSpec, int heightSpec) {
        if (root) {
            lastWidthSpec = widthSpec;
            lastHeightSpec = heightSpec;
            long size = host.measureRoot(this, widthSpec, heightSpec);
            setMeasuredDimension((int) (size >>> 32), (int) size);
            return;
        }
        int w;
        int h;
        if (scrollContent) {
            w = contentWidth;
            h = contentHeight;
        } else {
            w = MeasureSpec.getSize(widthSpec);
            h = MeasureSpec.getSize(heightSpec);
        }
        measureChildrenExactly();
        setMeasuredDimension(w, h);
    }

    /** Mide cada hijo con el tamaño exacto que le asignó el motor. */
    void measureChildrenExactly() {
        for (int i = 0, n = getChildCount(); i < n; i++) {
            View c = getChildAt(i);
            if (c.getVisibility() == GONE) {
                continue;
            }
            ViewGroup.LayoutParams lp = c.getLayoutParams();
            c.measure(
                    MeasureSpec.makeMeasureSpec(Math.max(0, lp.width), MeasureSpec.EXACTLY),
                    MeasureSpec.makeMeasureSpec(Math.max(0, lp.height), MeasureSpec.EXACTLY));
        }
    }

    @Override
    protected void onLayout(boolean changed, int l, int t, int r, int b) {
        int left = getPaddingLeft();
        int top = getPaddingTop();
        for (int i = 0, n = getChildCount(); i < n; i++) {
            View c = getChildAt(i);
            if (c.getVisibility() == GONE) {
                continue;
            }
            Params p = (Params) c.getLayoutParams();
            int x = left + p.x;
            int y = top + p.y;
            c.layout(x, y, x + c.getMeasuredWidth(), y + c.getMeasuredHeight());
        }
    }

    @Override
    public boolean shouldDelayChildPressedState() {
        return false;
    }

    @Override
    protected boolean checkLayoutParams(ViewGroup.LayoutParams p) {
        return p instanceof Params;
    }

    @Override
    protected ViewGroup.LayoutParams generateDefaultLayoutParams() {
        return new Params();
    }

    @Override
    protected ViewGroup.LayoutParams generateLayoutParams(ViewGroup.LayoutParams p) {
        return new Params();
    }

    @Override
    public CharSequence getAccessibilityClassName() {
        return ViewGroup.class.getName();
    }

    /** Desplazamiento vertical nativo con un {@link NodeLayout} de contenido. */
    @SuppressLint("ViewConstructor")
    static final class Scroll extends ScrollView {
        final NodeLayout content;

        Scroll(Context ctx, UnboundHost host) {
            super(ctx);
            setFillViewport(false);
            content = new NodeLayout(ctx, host, false);
            content.scrollContent = true;
            addView(content, new FrameLayout.LayoutParams(
                    FrameLayout.LayoutParams.WRAP_CONTENT, FrameLayout.LayoutParams.WRAP_CONTENT));
        }

        @Override
        protected void onMeasure(int widthSpec, int heightSpec) {
            // El motor ya fijó el tamaño de la ventana y el del contenido.
            content.measure(
                    MeasureSpec.makeMeasureSpec(content.contentWidth, MeasureSpec.EXACTLY),
                    MeasureSpec.makeMeasureSpec(content.contentHeight, MeasureSpec.EXACTLY));
            setMeasuredDimension(MeasureSpec.getSize(widthSpec), MeasureSpec.getSize(heightSpec));
        }
    }
}
