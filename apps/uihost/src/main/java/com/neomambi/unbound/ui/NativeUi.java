package com.neomambi.unbound.ui;

/**
 * Frontera JNI con la app en Rust. Cada APK trae su propia biblioteca (la app
 * más el núcleo de unbound-ui), que exporta estas funciones con
 * {@code unbound_ui_android::export_app!}.
 *
 * <p>Todas las llamadas se hacen en el hilo principal. Las que cambian el estado
 * devuelven las órdenes pendientes (formato de {@link Commands}) o {@code null}.
 */
final class NativeUi {

    /** Clases de evento ({@code EventKind} en Rust). */
    static final int EVENT_CLICK = 1;
    static final int EVENT_TOGGLE = 2;
    /** Tecla de acción del teclado en un campo. */
    static final int EVENT_IME_ACTION = 3;
    /** Petición de cerrar un diálogo (atrás o un toque fuera). */
    static final int EVENT_DISMISS_REQUEST = 4;
    /** Pulsación larga (táctil o {@code ACTION_LONG_CLICK}). */
    static final int EVENT_LONG_CLICK = 5;
    /** «Atrás» de la ventana (el destino da igual). */
    static final int EVENT_BACK = 6;

    /** Eventos de plataforma ({@code PlatformEvent} en Rust). */
    static final int PLATFORM_DATA = 1;
    static final int PLATFORM_LOST = 2;

    private NativeUi() {}

    /**
     * Crea la ventana. {@code measureOut} es un búfer de 4 enteros que el
     * anfitrión rellena en {@link UnboundHost#measureLeaf}: ancho, alto, primera
     * y última línea base (-1 si no hay). {@code device} es el entorno del
     * dispositivo ({@link UnboundHost#deviceBytes}).
     */
    static native long create(UnboundHost host, byte[] saved, float density, float fontScale, boolean rtl,
            byte[] device, int[] measureOut);

    /** Órdenes pendientes tras crear (primera composición). */
    static native byte[] take(long handle);

    static native byte[] event(long handle, long target, int kind, boolean value);

    /** Texto nuevo de un campo, en UTF-8. */
    static native byte[] textChanged(long handle, long target, byte[] utf8);

    static native byte[] platform(long handle, long subscription, int kind, byte[] data);

    /** Respuesta a una orden: {@code ok} 1 con {@code data}; 0 si no se pudo atender. */
    static native byte[] callResult(long handle, long id, int ok, byte[] data);

    /** Recoge resultados de efectos (tras {@link UnboundHost#requestDrain}). */
    static native byte[] drain(long handle);

    /**
     * Mide y coloca el árbol de la ventana ({@code root} 0) o el contenido de
     * un diálogo ({@code root}, su id) con las restricciones dadas (píxeles;
     * {@link Integer#MAX_VALUE} = sin límite). Devuelve
     * {@code [ancho, alto, (índice, generación, x, y, w, h, wContenido, hContenido)*]};
     * x e y son relativas al contenido del padre.
     */
    static native int[] layout(long handle, long root, int minW, int maxW, int minH, int maxH);

    static native byte[] save(long handle);

    /** Desplaza la lista perezosa {@code node} (positivo: hacia delante) en la siguiente colocación. */
    static native void scroll(long handle, long node, float delta);

    /** Lleva la lista {@code node} al elemento {@code index} en la siguiente colocación. */
    static native void scrollToItem(long handle, long node, int index, int offset);

    /**
     * Estado de la lista tras la última colocación: {@code [consumido, atrás,
     * adelante, primer índice, su desplazamiento, elementos, valor y máximo del
     * rango de desplazamiento, alto visible]}; lo consumido se entrega una vez.
     */
    static native float[] listInfo(long handle, long node);

    static native void destroy(long handle);
}
