package com.neomambi.unbound.ui;

/**
 * Detecta el arrastre de un contenedor desplazable a partir de los eventos
 * táctiles, como {@code Modifier.scrollable} en Compose: espera la pendiente
 * táctil, entrega los deltas en el eje y, al soltar, la velocidad del dedo.
 *
 * <p>Porta la detección de {@code DragGestureNode} (foundation 1.13.0,
 * Draggable.kt) con las opciones activas por omisión en esa versión
 * ({@code isDraggableVelocityTrackerFixEnabled},
 * {@code isDraggableInitialPassConsumptionFixEnabled},
 * {@code isDraggableZeroDeltaConsumptionEnabled}), su {@code TouchSlopDetector}
 * (DragGestureDetector.kt) con orientación y la parte del productor de
 * cambios de ui ({@code PointerInputChangeEventProducer}) que da la posición
 * anterior de cada puntero. Para un contenedor sin otros nodos de gestos que
 * consuman eventos:
 *
 * <ul>
 *   <li>Al bajar el primer dedo: si ya hay un desplazamiento en curso (un
 *       fling; {@code startDragImmediately} =
 *       {@code isScrollInProgress}), el arrastre empieza ya, sin pendiente, con
 *       un delta 0. Si no, se espera la pendiente.
 *   <li>Pendiente: la de {@code ViewConfiguration.scaledTouchSlop} (Compose,
 *       {@code pointerSlop} para dedo o lápiz). Se acumula el movimiento en el
 *       eje del contenedor y se cruza cuando {@code |total| ≥ pendiente}. La
 *       pendiente se come: el primer delta es {@code total − signo·pendiente}.
 *       El eje cruzado no cuenta.
 *   <li>Arrastrando: cada evento entrega el cambio de posición del puntero
 *       seguido, aunque sea 0. Si ese dedo sube y queda otro, se sigue al
 *       primero de los que quedan (por orden de bajada).
 *   <li>Al subir el último dedo: velocidad del {@link Lsq2VelocityTracker} de
 *       ese puntero, recortada a {@code maximumFlingVelocity}. Cada puntero tiene
 *       el suyo desde que baja y recibe todos sus eventos, también los de antes
 *       de cruzar la pendiente.
 *   <li>{@link #cancel()} (ACTION_CANCEL) termina el arrastre con velocidad 0.
 * </ul>
 *
 * <p>Los deltas y la velocidad van en el sentido del dedo; el contenedor los
 * invierte si su dirección lo pide ({@code ScrollableDefaults.reverseDirection}:
 * para una lista vertical normal, desplazamiento = −delta y fling con
 * −velocidad). No se portan: la espera a que otro gesto suelte el evento
 * ({@code AwaitGesturePickup}), la comparación del ángulo con contenedores
 * padres que esperan la pendiente, ni el desplazamiento del nodo en pantalla
 * durante el gesto ({@code rootOffset}). Derivado de AOSP/androidx bajo
 * Apache-2.0.
 */
final class ScrollDragDetector {

    /** Lo que Compose envía por su canal de eventos de arrastre. */
    interface Listener {
        /** {@code DragStarted}. Compose corta aquí cualquier fling en curso. */
        void onDragStarted();

        /** {@code DragDelta} en el eje, en el sentido del dedo. */
        void onDragDelta(float delta);

        /** {@code DragStopped} con la velocidad, o {@code DragCancelled} con 0. */
        void onDragStopped(float velocity);
    }

    /** Mayor id de puntero de Android ({@code MotionEvent} admite 0 a 31). */
    static final int MAX_POINTER_ID = 31;

    private static final int AWAIT_DOWN = 0;
    private static final int AWAIT_TOUCH_SLOP = 1;
    private static final int DRAGGING = 2;

    private final float touchSlop;
    private final float maximumFlingVelocity;
    private final Listener listener;

    // Productor de cambios: datos del evento anterior de cada puntero bajado.
    private final boolean[] known = new boolean[MAX_POINTER_ID + 1];
    private final float[] lastPosition = new float[MAX_POINTER_ID + 1];
    private final long[] downOrder = new long[MAX_POINTER_ID + 1];
    private long nextDownOrder;

    /** {@code velocityTrackerMulti}: uno por puntero, mientras está bajado. */
    private final Lsq2VelocityTracker[] trackers = new Lsq2VelocityTracker[MAX_POINTER_ID + 1];

    private final TouchSlop slop = new TouchSlop();
    private int state = AWAIT_DOWN;
    private int pointerId = -1;
    private boolean inDrag;

    // Cambios del evento en curso, ordenados como en Compose.
    private final int[] order = new int[MAX_POINTER_ID + 1];
    private final boolean[] previousPressed = new boolean[MAX_POINTER_ID + 1];
    private final float[] previousPosition = new float[MAX_POINTER_ID + 1];
    private long[] historyTimesScratch = new long[0];
    private float[] historyPositionsScratch = new float[0];

    /**
     * @param touchSlop {@code ViewConfiguration.getScaledTouchSlop()}, en píxeles
     * @param maximumFlingVelocity {@code ViewConfiguration.getScaledMaximumFlingVelocity()}, en píxeles/s
     * @param listener recibe el inicio, los deltas y el final del arrastre
     */
    ScrollDragDetector(float touchSlop, float maximumFlingVelocity, Listener listener) {
        this.touchSlop = touchSlop;
        this.maximumFlingVelocity = maximumFlingVelocity;
        this.listener = listener;
    }

    /** Si hay un arrastre en curso (entre {@code onDragStarted} y {@code onDragStopped}). */
    boolean isDragging() {
        return inDrag;
    }

    /**
     * Un {@code MotionEvent} táctil (no ACTION_CANCEL): un cambio por puntero.
     *
     * @param uptimeMillis {@code getEventTime()}
     * @param pointerCount número de punteros del evento
     * @param ids {@code getPointerId(i)}
     * @param positions posición de cada puntero en el eje del contenedor, en sus
     *     coordenadas locales (la {@code position} de Compose: da los deltas)
     * @param eventPositions la misma posición tal como llega en el evento
     *     ({@code getY(i)} o {@code getX(i)}: la {@code originalEventPosition}
     *     que usa la velocidad); puede ser el mismo array
     * @param pressed {@code false} solo para el puntero que sube (ACTION_UP,
     *     o el de {@code getActionIndex()} en ACTION_POINTER_UP)
     * @param historySize {@code getHistorySize()}
     * @param historicalTimes {@code getHistoricalEventTime(h)}
     * @param historicalPositions {@code getHistoricalY(i, h)} en
     *     {@code [i * historySize + h]}; NaN si alguna coordenada de esa muestra
     *     no es finita (Compose la descarta)
     * @param scrollInProgress si el contenedor se está desplazando ya (un fling);
     *     solo se mira al bajar el primer dedo
     */
    void onPointerEvent(long uptimeMillis, int pointerCount, int[] ids, float[] positions, float[] eventPositions,
            boolean[] pressed, int historySize, long[] historicalTimes, float[] historicalPositions,
            boolean scrollInProgress) {
        produceChanges(pointerCount, ids, positions, pressed);

        // preProcessVelocity (pasada Main): cada puntero, a su medidor.
        for (int k = 0; k < pointerCount; k++) {
            int i = order[k];
            int id = ids[i];
            Lsq2VelocityTracker tracker = trackers[id];
            if (tracker == null) {
                tracker = new Lsq2VelocityTracker();
                trackers[id] = tracker;
            }
            int count = finiteHistory(i, historySize, historicalTimes, historicalPositions);
            tracker.addPointerInputChange(changedToDown(i, pressed), changedToUp(i, pressed), uptimeMillis,
                    eventPositions[i], count, historyTimesScratch, historyPositionsScratch);
        }

        switch (state) {
            case AWAIT_DOWN:
                processInitialDown(pointerCount, ids, pressed, scrollInProgress);
                break;
            case AWAIT_TOUCH_SLOP:
                processAwaitTouchSlop(pointerCount, ids, positions, pressed);
                break;
            default:
                processDragging(pointerCount, ids, positions, pressed);
                break;
        }

        // postProcessVelocity: el medidor de un puntero que sube se descarta.
        for (int k = 0; k < pointerCount; k++) {
            int i = order[k];
            if (changedToUp(i, pressed)) {
                trackers[ids[i]] = null;
            }
        }
    }

    /**
     * ACTION_CANCEL ({@code onCancelPointerInput} → {@code resetDragDetectionState}):
     * vuelve a esperar un dedo, descarta los medidores y, si había arrastre,
     * lo termina con velocidad 0.
     */
    void cancel() {
        moveToAwaitDown();
        java.util.Arrays.fill(trackers, null);
        java.util.Arrays.fill(known, false);
        if (inDrag) {
            inDrag = false;
            listener.onDragStopped(0f);
        }
    }

    /** {@code PointerInputChangeEventProducer.produce}, y el orden de los cambios. */
    private void produceChanges(int pointerCount, int[] ids, float[] positions, boolean[] pressed) {
        for (int i = 0; i < pointerCount; i++) {
            int id = ids[i];
            if (id < 0 || id > MAX_POINTER_ID) {
                throw new IllegalArgumentException("id de puntero fuera de rango: " + id);
            }
            if (known[id]) {
                previousPressed[i] = true;
                previousPosition[i] = lastPosition[id];
            } else {
                previousPressed[i] = false;
                previousPosition[i] = positions[i];
                // Compose numera los punteros al aparecer y entrega los cambios en ese orden.
                downOrder[id] = nextDownOrder++;
            }
            if (pressed[i]) {
                known[id] = true;
                lastPosition[id] = positions[i];
            } else {
                known[id] = false;
            }
            order[i] = i;
        }
        // Inserción: pocos punteros.
        for (int a = 1; a < pointerCount; a++) {
            int v = order[a];
            int b = a - 1;
            while (b >= 0 && downOrder[ids[order[b]]] > downOrder[ids[v]]) {
                order[b + 1] = order[b];
                b--;
            }
            order[b + 1] = v;
        }
    }

    private int finiteHistory(int i, int historySize, long[] historicalTimes, float[] historicalPositions) {
        if (historyTimesScratch.length < historySize) {
            historyTimesScratch = new long[historySize];
            historyPositionsScratch = new float[historySize];
        }
        int count = 0;
        for (int h = 0; h < historySize; h++) {
            float p = historicalPositions[i * historySize + h];
            if (Float.isFinite(p)) {
                historyTimesScratch[count] = historicalTimes[h];
                historyPositionsScratch[count] = p;
                count++;
            }
        }
        return count;
    }

    private boolean changedToDown(int i, boolean[] pressed) {
        return !previousPressed[i] && pressed[i];
    }

    private boolean changedToUp(int i, boolean[] pressed) {
        return previousPressed[i] && !pressed[i];
    }

    /** Índice en el evento del primer cambio (en orden de Compose) que cumple la condición. */
    private int firstPressed(int pointerCount, boolean[] pressed) {
        for (int k = 0; k < pointerCount; k++) {
            if (pressed[order[k]]) {
                return order[k];
            }
        }
        return -1;
    }

    private int indexOf(int pointerCount, int[] ids, int id) {
        for (int k = 0; k < pointerCount; k++) {
            if (ids[order[k]] == id) {
                return order[k];
            }
        }
        return -1;
    }

    /** {@code processInitialDownState}. */
    private void processInitialDown(int pointerCount, int[] ids, boolean[] pressed, boolean scrollInProgress) {
        // isAnyChangedToDown: no empieza si otro dedo ya estaba bajado.
        int firstDown = -1;
        for (int k = 0; k < pointerCount; k++) {
            int i = order[k];
            boolean down = changedToDown(i, pressed);
            if (pressed[i] && !down) {
                return;
            }
            if (down && firstDown < 0) {
                firstDown = i;
            }
        }
        if (firstDown < 0) {
            return;
        }
        if (!scrollInProgress) {
            moveToAwaitTouchSlop(ids[firstDown]);
        } else {
            sendDragStart();
            sendDragEvent(0f);
            moveToDragging(ids[firstDown]);
        }
    }

    /** {@code processAwaitTouchSlop} sin consumo ajeno. */
    private void processAwaitTouchSlop(int pointerCount, int[] ids, float[] positions, boolean[] pressed) {
        int drag = indexOf(pointerCount, ids, pointerId);
        if (drag < 0) {
            int otherDown = firstPressed(pointerCount, pressed);
            if (otherDown < 0) {
                moveToAwaitDown();
                return;
            }
            pointerId = ids[otherDown];
            drag = otherDown;
        }
        if (changedToUp(drag, pressed)) {
            int otherDown = firstPressed(pointerCount, pressed);
            if (otherDown < 0) {
                moveToAwaitDown();
            } else {
                pointerId = ids[otherDown];
            }
            return;
        }
        float positionChange = positions[drag] - previousPosition[drag];
        if (slop.addPositionChange(positionChange, touchSlop)) {
            // Sin padres que esperen la pendiente, el ángulo no importa: empieza.
            float postSlopOffset = slop.postSlopOffset(touchSlop);
            sendDragStart();
            sendDragEvent(postSlopOffset);
            moveToDragging(ids[drag]);
        }
    }

    /** {@code processDraggingState} sin consumo ajeno. */
    private void processDragging(int pointerCount, int[] ids, float[] positions, boolean[] pressed) {
        int drag = indexOf(pointerCount, ids, pointerId);
        if (drag < 0) {
            return;
        }
        if (changedToUp(drag, pressed)) {
            int otherDown = firstPressed(pointerCount, pressed);
            if (otherDown < 0) {
                sendDragStopped(ids[drag]);
                moveToAwaitDown();
            } else {
                pointerId = ids[otherDown];
            }
        } else {
            sendDragEvent(positions[drag] - previousPosition[drag]);
        }
    }

    private void moveToAwaitDown() {
        state = AWAIT_DOWN;
        pointerId = -1;
    }

    private void moveToAwaitTouchSlop(int id) {
        state = AWAIT_TOUCH_SLOP;
        pointerId = id;
        slop.reset();
    }

    private void moveToDragging(int id) {
        state = DRAGGING;
        pointerId = id;
    }

    private void sendDragStart() {
        inDrag = true;
        listener.onDragStarted();
    }

    private void sendDragEvent(float delta) {
        listener.onDragDelta(delta);
    }

    /** {@code sendDragStopped}: velocidad del medidor del puntero, recortada. */
    private void sendDragStopped(int id) {
        Lsq2VelocityTracker tracker = trackers[id];
        float velocity = tracker == null ? 0f : tracker.calculateVelocity(maximumFlingVelocity);
        inDrag = false;
        listener.onDragStopped(Float.isNaN(velocity) ? 0f : velocity);
    }

    /**
     * {@code TouchSlopDetector} con orientación, en el eje del contenedor:
     * acumula los cambios de posición y dice cuándo se cruza la pendiente.
     */
    static final class TouchSlop {
        private float totalPositionChange;

        /** {@code reset(Offset.Zero)}. */
        void reset() {
            totalPositionChange = 0f;
        }

        /**
         * Suma el cambio ({@code getPostSlopOffset} con {@code shouldCommit}) y
         * dice si el total ya cruza la pendiente.
         */
        boolean addPositionChange(float positionChange, float touchSlop) {
            totalPositionChange += positionChange;
            float inDirection = Math.abs(totalPositionChange);
            return inDirection > 0.0f && inDirection >= touchSlop;
        }

        /** {@code calculatePostSlopOffset}: lo que pasa de la pendiente, con su signo. */
        float postSlopOffset(float touchSlop) {
            return totalPositionChange - (Math.signum(totalPositionChange) * touchSlop);
        }

        float totalPositionChange() {
            return totalPositionChange;
        }
    }
}
