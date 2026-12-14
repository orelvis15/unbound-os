package com.neomambi.unbound.ui;

import android.annotation.SuppressLint;
import android.content.Context;
import android.os.Bundle;
import android.view.Choreographer;
import android.view.MotionEvent;
import android.view.ViewConfiguration;
import android.view.accessibility.AccessibilityEvent;
import android.view.accessibility.AccessibilityNodeInfo;

/**
 * Lista perezosa ({@code LazyColumn}): coloca los elementos que dejó la
 * medida de Rust y convierte el arrastre, el lanzamiento y las acciones de
 * accesibilidad en desplazamiento.
 *
 * <p>Como {@code LazyListState.scrollBy} en Compose, cada desplazamiento se
 * aplica en el acto: se pide a Rust, se vuelve a medir y colocar la ventana
 * ({@link UnboundHost#relayoutNow()}) y se lee lo consumido, que es lo que
 * para un lanzamiento al llegar a un extremo. Los gestos son los de
 * {@code Modifier.scrollable} ({@link ScrollDragDetector}) y el lanzamiento el
 * de {@code DefaultFlingBehavior} ({@link FlingAnimator}).
 */
@SuppressLint("ViewConstructor")
final class LazyList extends NodeLayout implements ScrollDragDetector.Listener, Choreographer.FrameCallback {

    private final UnboundHost host;
    private final ScrollDragDetector drag;
    private final SplineDecay decay;
    /** Nodo de Rust de esta lista. */
    long nodeId;
    private FlingAnimator fling;
    /** Último estado leído de Rust (ver {@code NativeUi.listInfo}). */
    private float[] info = new float[0];

    // Memoria reutilizada para convertir cada MotionEvent.
    private int[] ids = new int[4];
    private float[] positions = new float[4];
    private boolean[] pressed = new boolean[4];
    private long[] historicalTimes = new long[8];
    private float[] historicalPositions = new float[32];

    LazyList(Context ctx, UnboundHost host) {
        super(ctx, host, false);
        this.host = host;
        ViewConfiguration vc = ViewConfiguration.get(ctx);
        drag = new ScrollDragDetector(vc.getScaledTouchSlop(), vc.getScaledMaximumFlingVelocity(), this);
        decay = new SplineDecay(ViewConfiguration.getScrollFriction(),
                ctx.getResources().getDisplayMetrics().density);
        setClipChildren(true);
        setFocusable(false);
    }

    /** Si hay un desplazamiento en curso (arrastre o lanzamiento): {@code isScrollInProgress}. */
    boolean isScrollInProgress() {
        return drag.isDragging() || (fling != null && fling.isRunning());
    }

    /** Estado de Rust tras la última colocación. */
    void setInfo(float[] i) {
        if (i != null && i.length >= 9) {
            info = i;
        }
    }

    /** Lo consumido en la última colocación. */
    float consumedInfo() {
        return info.length >= 9 ? info[0] : 0f;
    }

    boolean canScrollBackward() {
        return info.length >= 9 && info[1] != 0f;
    }

    boolean canScrollForward() {
        return info.length >= 9 && info[2] != 0f;
    }

    /**
     * {@code scrollBy}: desplaza {@code px} (positivo hacia delante, el
     * contenido sube) y devuelve lo consumido.
     */
    float scrollBy(float px) {
        if (px == 0f || nodeId == 0) {
            return 0f;
        }
        float consumed = host.scrollList(this, px);
        if (consumed != 0f) {
            awakenScrollBars();
        }
        return consumed;
    }

    // ------------------------------------------------------------------
    // Gestos.

    @Override
    public boolean onInterceptTouchEvent(MotionEvent ev) {
        feed(ev);
        return drag.isDragging();
    }

    @SuppressLint("ClickableViewAccessibility")
    @Override
    public boolean onTouchEvent(MotionEvent ev) {
        feed(ev);
        return true;
    }

    // Si ningún hijo toma el toque, el mismo evento pasa por la intercepción
    // y luego por onTouchEvent: Compose lo ve una sola vez.
    private long fedTime = Long.MIN_VALUE;
    private int fedAction = -1;
    private float fedY = Float.NaN;

    private void feed(MotionEvent ev) {
        int action = ev.getActionMasked();
        if (ev.getEventTime() == fedTime && ev.getAction() == fedAction && ev.getY() == fedY) {
            return;
        }
        fedTime = ev.getEventTime();
        fedAction = ev.getAction();
        fedY = ev.getY();
        if (action == MotionEvent.ACTION_CANCEL) {
            drag.cancel();
            return;
        }
        int n = ev.getPointerCount();
        int h = ev.getHistorySize();
        if (ids.length < n) {
            ids = new int[n];
            positions = new float[n];
            pressed = new boolean[n];
        }
        if (historicalTimes.length < h) {
            historicalTimes = new long[h];
        }
        if (historicalPositions.length < n * h) {
            historicalPositions = new float[n * h];
        }
        int up = action == MotionEvent.ACTION_UP ? 0
                : action == MotionEvent.ACTION_POINTER_UP ? ev.getActionIndex() : -1;
        for (int i = 0; i < n; i++) {
            ids[i] = ev.getPointerId(i);
            positions[i] = ev.getY(i);
            pressed[i] = i != up;
            for (int k = 0; k < h; k++) {
                float x = ev.getHistoricalX(i, k);
                float y = ev.getHistoricalY(i, k);
                historicalPositions[i * h + k] = Float.isFinite(x) && Float.isFinite(y) ? y : Float.NaN;
            }
        }
        for (int k = 0; k < h; k++) {
            historicalTimes[k] = ev.getHistoricalEventTime(k);
        }
        drag.onPointerEvent(ev.getEventTime(), n, ids, positions, positions, pressed, h, historicalTimes,
                historicalPositions, isScrollInProgress());
        if (drag.isDragging() && getParent() != null) {
            getParent().requestDisallowInterceptTouchEvent(true);
        }
    }

    @Override
    public void onDragStarted() {
        // Compose corta el lanzamiento en curso al empezar a arrastrar.
        stopFling();
    }

    @Override
    public void onDragDelta(float delta) {
        // El dedo baja (delta > 0): el contenido baja, hacia atrás.
        scrollBy(-delta);
    }

    @Override
    public void onDragStopped(float velocity) {
        float v = -velocity;
        if (FlingAnimator.shouldAnimate(v)) {
            fling = new FlingAnimator(decay, v);
            Choreographer.getInstance().postFrameCallback(this);
        } else {
            scrolled();
        }
    }

    @Override
    public void doFrame(long frameTimeNanos) {
        FlingAnimator f = fling;
        if (f == null) {
            return;
        }
        if (f.doFrame(frameTimeNanos, this::scrollBy)) {
            Choreographer.getInstance().postFrameCallback(this);
        } else {
            fling = null;
            scrolled();
        }
    }

    void stopFling() {
        if (fling != null) {
            fling.cancel();
            fling = null;
            Choreographer.getInstance().removeFrameCallback(this);
        }
    }

    @Override
    protected void onDetachedFromWindow() {
        stopFling();
        super.onDetachedFromWindow();
    }

    /** Fin de un desplazamiento: se avisa a los servicios de accesibilidad. */
    private void scrolled() {
        sendAccessibilityEvent(AccessibilityEvent.TYPE_VIEW_SCROLLED);
    }

    // ------------------------------------------------------------------
    // Accesibilidad: las acciones y el rango de desplazamiento de Compose.

    @Override
    public void onInitializeAccessibilityNodeInfo(AccessibilityNodeInfo node) {
        super.onInitializeAccessibilityNodeInfo(node);
        boolean back = canScrollBackward();
        boolean fwd = canScrollForward();
        node.setScrollable(back || fwd);
        if (fwd) {
            node.addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_SCROLL_FORWARD);
            node.addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_SCROLL_DOWN);
        }
        if (back) {
            node.addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_SCROLL_BACKWARD);
            node.addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_SCROLL_UP);
        }
        if (info.length >= 9) {
            node.setCollectionInfo(AccessibilityNodeInfo.CollectionInfo.obtain((int) info[5], 1, false,
                    AccessibilityNodeInfo.CollectionInfo.SELECTION_MODE_NONE));
        }
    }

    @Override
    public boolean performAccessibilityAction(int action, Bundle args) {
        boolean forward;
        if (action == AccessibilityNodeInfo.ACTION_SCROLL_FORWARD
                || action == AccessibilityNodeInfo.AccessibilityAction.ACTION_SCROLL_DOWN.getId()) {
            forward = true;
        } else if (action == AccessibilityNodeInfo.ACTION_SCROLL_BACKWARD
                || action == AccessibilityNodeInfo.AccessibilityAction.ACTION_SCROLL_UP.getId()) {
            forward = false;
        } else {
            return super.performAccessibilityAction(action, args);
        }
        if (info.length < 9) {
            return false;
        }
        float amount = AccessibilityScroll.verticalAmount(forward, info[8], false, info[6], info[7]);
        if (amount == 0f) {
            return false;
        }
        stopFling();
        // Compose anima este desplazamiento (animateScrollBy); el destino es
        // el mismo.
        scrollBy(amount);
        scrolled();
        return true;
    }

    @Override
    public CharSequence getAccessibilityClassName() {
        return android.view.ViewGroup.class.getName();
    }
}
