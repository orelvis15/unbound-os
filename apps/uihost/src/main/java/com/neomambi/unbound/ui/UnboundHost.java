package com.neomambi.unbound.ui;

import android.app.Activity;
import android.graphics.Insets;
import android.graphics.drawable.Drawable;
import android.graphics.drawable.GradientDrawable;
import android.os.Build;
import android.os.Handler;
import android.os.Looper;
import android.os.Trace;
import android.text.Layout;
import android.text.TextUtils;
import android.util.Log;
import android.view.View;
import android.view.ViewGroup;
import android.view.ViewParent;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.view.WindowManager;
import android.view.accessibility.AccessibilityNodeInfo;
import android.widget.Button;
import android.widget.Switch;
import android.widget.TextView;
import java.util.HashMap;
import java.util.Map;
import java.util.concurrent.atomic.AtomicBoolean;

/**
 * Anfitrión de una ventana de unbound-ui: aplica las órdenes del núcleo en Rust
 * sobre vistas de Android, mide las hojas cuando el motor lo pide y devuelve
 * los eventos. No decide nada de la app.
 *
 * <p>Todo ocurre en el hilo principal. Mientras se aplica un lote no se
 * reenvían eventos (un {@code setChecked} programático no es un toque), y el
 * núcleo nunca llama a Java mientras aplica un mensaje: las órdenes vuelven
 * como resultado de cada llamada.
 */
public final class UnboundHost implements Commands.Sink {

    private static final String TAG = "UnboundUi";

    /** Nodo publicado. */
    private static final class Node {
        final long id;
        final int kind;
        final View view;
        /** Donde van los hijos (contenedores); {@code null} en hojas. */
        final NodeLayout container;
        boolean enabled = true;
        boolean parentEnabled = true;
        boolean checked;
        boolean clickable;
        boolean heading;
        String testTag;
        Integer background;
        float cornerRadius;
        String text = "";
        int style = Theme.BODY;
        /** Fuente monoespaciada ({@code FontFamily.Monospace}). */
        boolean monospace;
        /** Color de texto explícito de la app ({@code null}: el del tema). */
        Integer color;
        /** Rol de Material 3 del texto ({@link Theme#role}) o -1. */
        int colorRole = -1;
        /** Rol de Material 3 del fondo o -1. */
        int backgroundRole = -1;
        /** Contenedor de opciones de selección única. */
        boolean selectableGroup;
        /** La app atiende la tecla de acción de este campo. */
        boolean imeHandler;
        /** {@code Commands.Props.BUTTON_*}. */
        int buttonStyle;
        /** Ventana de un nodo {@code KIND_DIALOG}. */
        UnboundDialog dialog;
        /** Clave de la imagen pedida ({@code KIND_IMAGE}). */
        String image;
        boolean longClickable;
        /** Nombre de la acción de pulsación larga para accesibilidad. */
        String longClickLabel;

        Node(long id, int kind, View view, NodeLayout container) {
            this.id = id;
            this.kind = kind;
            this.view = view;
            this.container = container;
        }
    }

    private final Activity activity;
    private Theme theme;
    private final NodeLayout root;
    /** Listas perezosas vivas. */
    private final java.util.List<LazyList> lazyLists = new java.util.ArrayList<>();
    /** Dentro de {@link #measureRoot} (para no volver a entrar). */
    private boolean measuring;
    /** Vueltas máximas de composición en una medida (como {@code MAX_LAZY_ROUNDS}). */
    private static final int MAX_LAZY_ROUNDS = 8;
    private final Map<Long, Node> nodes = new HashMap<>();
    /** Diálogos vivos, en orden de alta (el último queda encima). */
    private final java.util.LinkedHashSet<Node> dialogs = new java.util.LinkedHashSet<>();
    /** Diálogos creados en el lote en curso: se muestran al terminarlo. */
    private final java.util.List<Node> dialogsToShow = new java.util.ArrayList<>();
    /**
     * Suscripciones pedidas por la app. Como {@code repeatOnLifecycle(STARTED)}:
     * la fuente está abierta solo mientras la actividad está iniciada.
     */
    private final Map<Long, Subscription> subscriptions = new HashMap<>();
    private boolean started;

    private static final class Subscription {
        final String source;
        final byte[] args;
        /** Apertura vigente; los datos de una anterior se descartan. */
        int opening;
        AutoCloseable running;

        Subscription(String source, byte[] args) {
            this.source = source;
            this.args = args;
        }
    }
    private final Map<String, PlatformSource> sources;
    private final Map<String, PlatformAction> actions;
    private final ImageLoader images;
    /** Fuente fija {@code unbound.activity.newIntent}. */
    private final NewIntents newIntents = new NewIntents();
    /** La app atiende «atrás» ({@code App::back}). */
    private boolean backEnabled;
    private Object backCallback;
    private final Handler main = new Handler(Looper.getMainLooper());
    private final AtomicBoolean drainPosted = new AtomicBoolean();
    private final int[] measureOut = new int[4];
    private long handle;
    private boolean applying;
    private long lastVersion;

    UnboundHost(Activity activity, byte[] saved, Map<String, PlatformSource> sources) {
        this(activity, saved, sources, Map.of(), Map.of());
    }

    UnboundHost(Activity activity, byte[] saved, Map<String, PlatformSource> sources,
            Map<String, PlatformAction> actions) {
        this(activity, saved, sources, actions, Map.of());
    }

    UnboundHost(Activity activity, byte[] saved, Map<String, PlatformSource> sources,
            Map<String, PlatformAction> actions, Map<String, ImageSource> imageSources) {
        this.activity = activity;
        java.util.HashMap<String, PlatformSource> all = new java.util.HashMap<>(sources);
        all.put(NewIntents.SOURCE, newIntents);
        all.put(Documents.SOURCE, Documents.INSTANCE);
        all.put(ActivityResults.SOURCE, ActivityResults.INSTANCE);
        all.put(Permissions.SOURCE, Permissions.INSTANCE);
        all.put(Formats.SOURCE, new Formats());
        this.sources = all;
        this.actions = BuiltinActions.with(actions);
        java.util.HashMap<String, ImageSource> schemes = new java.util.HashMap<>(imageSources);
        schemes.putIfAbsent(MonoImage.SCHEME, new MonoImage());
        this.images = new ImageLoader(activity, schemes);
        this.theme = new Theme(activity);
        root = new NodeLayout(activity, this, true);
        Node r = new Node(0L, Commands.KIND_BOX, root, root);
        root.setTag(r);
        nodes.put(0L, r);
        installInsets();
        float fontScale = activity.getResources().getConfiguration().fontScale;
        boolean rtl = activity.getResources().getConfiguration().getLayoutDirection() == View.LAYOUT_DIRECTION_RTL;
        activity.getWindow().setBackgroundDrawable(new android.graphics.drawable.ColorDrawable(theme.surface));
        handle = NativeUi.create(this, saved, theme.density, fontScale, rtl, deviceBytes(), measureOut);
        if (handle == 0) {
            throw new IllegalStateException("unbound-ui: la app no arrancó");
        }
        run(NativeUi.take(handle));
    }

    View rootView() {
        return root;
    }

    /**
     * Entorno para la app: {@code 1 oscuro:u8 carpeta:cadena idioma:cadena api:u32}
     * (lo decodifica {@code decode_env} en rust/ui/android).
     */
    byte[] deviceBytes() {
        java.io.ByteArrayOutputStream o = new java.io.ByteArrayOutputStream();
        o.write(1);
        o.write(Theme.systemDark(activity) ? 1 : 0);
        writeString(o, activity.getFilesDir().getAbsolutePath());
        writeString(o, activity.getResources().getConfiguration().getLocales().get(0).toLanguageTag());
        for (int i = 0; i < 4; i++) {
            o.write((android.os.Build.VERSION.SDK_INT >>> (8 * i)) & 0xff);
        }
        return o.toByteArray();
    }

    private static void writeString(java.io.ByteArrayOutputStream o, String s) {
        byte[] b = s.getBytes(java.nio.charset.StandardCharsets.UTF_8);
        for (int i = 0; i < 4; i++) {
            o.write((b.length >>> (8 * i)) & 0xff);
        }
        o.write(b, 0, b.length);
    }

    byte[] save() {
        return handle == 0 ? null : NativeUi.save(handle);
    }

    void destroy() {
        if (handle == 0) {
            return;
        }
        long h = handle;
        handle = 0;
        // Como el onDispose de Dialog: la ventana se cierra con la composición.
        for (Node d : dialogs) {
            d.dialog.dismiss();
        }
        dialogs.clear();
        dialogsToShow.clear();
        NativeUi.destroy(h);
        for (Subscription sub : subscriptions.values()) {
            closeRunning(sub);
        }
        subscriptions.clear();
        setBackCallback(false);
        images.shutdown();
    }

    /** {@code onNewIntent} de la actividad (p. ej. Inicio con el lanzador delante). */
    void newIntent(android.content.Intent intent) {
        newIntents.deliver(activity, intent);
    }

    /**
     * «Atrás» sin {@code OnBackInvokedCallback} (antes de Android 13):
     * {@code true} si la app lo atendió.
     */
    boolean onBackPressed() {
        if (!backEnabled || handle == 0) {
            return false;
        }
        back();
        return true;
    }

    private void back() {
        if (handle != 0) {
            run(NativeUi.event(handle, 0L, NativeUi.EVENT_BACK, false));
        }
    }

    @Override
    public void backHandler(boolean enabled) {
        backEnabled = enabled;
        setBackCallback(enabled);
    }

    /**
     * Como {@code OnBackPressedDispatcher} de androidx en Android 13 o
     * posterior: el retroceso predictivo solo se intercepta mientras hay un
     * manejador activo; sin él, el sistema hace lo suyo (en una actividad
     * normal, cerrarla; en el lanzador, nada).
     */
    private void setBackCallback(boolean enabled) {
        if (Build.VERSION.SDK_INT < 33) {
            return;
        }
        android.window.OnBackInvokedDispatcher d = activity.getOnBackInvokedDispatcher();
        if (enabled && backCallback == null) {
            android.window.OnBackInvokedCallback cb = this::back;
            backCallback = cb;
            d.registerOnBackInvokedCallback(android.window.OnBackInvokedDispatcher.PRIORITY_DEFAULT, cb);
        } else if (!enabled && backCallback != null) {
            d.unregisterOnBackInvokedCallback((android.window.OnBackInvokedCallback) backCallback);
            backCallback = null;
        }
    }

    @Override
    public void relayout() {
        layout();
    }

    // ------------------------------------------------------------------
    // Llamadas desde Rust.

    /** Desde un hilo de trabajo: hay resultados de efectos por recoger. */
    @SuppressWarnings("unused")
    void requestDrain() {
        if (drainPosted.compareAndSet(false, true)) {
            main.post(() -> {
                drainPosted.set(false);
                if (handle != 0) {
                    byte[] cmds = NativeUi.drain(handle);
                    if (cmds == null && Log.isLoggable(TAG, Log.DEBUG)) {
                        // Efecto atendido sin cambios visibles: nada que dibujar.
                        Log.d(TAG, "recomposición sin cambios");
                    }
                    run(cmds);
                }
            });
        }
    }

    /**
     * Mide una hoja como {@code AndroidViewHolder} de Compose mide una vista
     * ({@code obtainMeasureSpec} con {@code WRAP_CONTENT}) y deja en
     * {@code measureOut} ancho, alto y líneas base.
     */
    @SuppressWarnings("unused")
    void measureLeaf(long id, int minW, int maxW, int minH, int maxH) {
        Node n = nodes.get(id);
        if (n == null) {
            measureOut[0] = minW;
            measureOut[1] = minH;
            measureOut[2] = -1;
            measureOut[3] = -1;
            return;
        }
        View v = n.view;
        if (n.kind == Commands.KIND_IMAGE) {
            // Como Image(painter) de Compose, no como ImageView.onMeasure.
            Drawable d = ((android.widget.ImageView) v).getDrawable();
            ImageMeasure.measure(d != null ? d.getIntrinsicWidth() : -1, d != null ? d.getIntrinsicHeight() : -1,
                    minW, maxW, minH, maxH, measureOut);
            v.measure(View.MeasureSpec.makeMeasureSpec(measureOut[0], View.MeasureSpec.EXACTLY),
                    View.MeasureSpec.makeMeasureSpec(measureOut[1], View.MeasureSpec.EXACTLY));
            measureOut[2] = -1;
            measureOut[3] = -1;
            return;
        }
        if (v instanceof TextFieldView) {
            // El texto lo cambia el teclado sin pasar por el anfitrión, y
            // TextView no pide nueva medida con un tamaño fijo: sin esto,
            // View.measure devolvería la medida en caché.
            v.forceLayout();
        }
        v.measure(spec(minW, maxW), spec(minH, maxH));
        measureOut[0] = clamp(v.getMeasuredWidth(), minW, maxW);
        measureOut[1] = clamp(v.getMeasuredHeight(), minH, maxH);
        int first = v.getBaseline();
        measureOut[2] = first;
        measureOut[3] = first < 0 ? -1 : lastBaseline(v, first);
    }

    /**
     * Medidas intrínsecas de una hoja, como {@code AndroidViewHolder}:
     * 0 = ancho mínimo, 1 = ancho máximo (dado un alto), 2 = alto mínimo,
     * 3 = alto máximo (dado un ancho).
     */
    @SuppressWarnings("unused")
    int leafIntrinsic(long id, int which, int value) {
        Node n = nodes.get(id);
        if (n == null) {
            return 0;
        }
        View v = n.view;
        if (n.kind == Commands.KIND_IMAGE) {
            Drawable d = ((android.widget.ImageView) v).getDrawable();
            return ImageMeasure.intrinsic(d != null ? d.getIntrinsicWidth() : -1,
                    d != null ? d.getIntrinsicHeight() : -1, which, value);
        }
        if (v instanceof TextFieldView) {
            v.forceLayout();
        }
        int unspecified = View.MeasureSpec.makeMeasureSpec(0, View.MeasureSpec.UNSPECIFIED);
        if (which < 2) {
            v.measure(unspecified, spec(0, value));
            return v.getMeasuredWidth();
        }
        v.measure(spec(0, value), unspecified);
        return v.getMeasuredHeight();
    }

    static int spec(int min, int max) {
        if (min == max) {
            return View.MeasureSpec.makeMeasureSpec(max, View.MeasureSpec.EXACTLY);
        }
        if (max != Integer.MAX_VALUE) {
            return View.MeasureSpec.makeMeasureSpec(max, View.MeasureSpec.AT_MOST);
        }
        return View.MeasureSpec.makeMeasureSpec(0, View.MeasureSpec.UNSPECIFIED);
    }

    private static int clamp(int v, int min, int max) {
        return Math.max(min, Math.min(max, v));
    }

    private static int lastBaseline(View v, int first) {
        if (v instanceof TextView tv) {
            Layout l = tv.getLayout();
            if (l != null && l.getLineCount() > 0) {
                return tv.getExtendedPaddingTop() + l.getLineBaseline(l.getLineCount() - 1);
            }
        }
        return first;
    }

    // ------------------------------------------------------------------
    // Medida y colocación (desde la raíz).

    /** Mide la raíz; devuelve {@code ancho << 32 | alto} ya resueltos. */
    long measureRoot(NodeLayout r, int widthSpec, int heightSpec) {
        int ph = r.getPaddingLeft() + r.getPaddingRight();
        int pv = r.getPaddingTop() + r.getPaddingBottom();
        int[] c = constraints(widthSpec, ph);
        int[] d = constraints(heightSpec, pv);
        int[] out = null;
        if (handle != 0) {
            Trace.beginSection("unbound:layout");
            measuring = true;
            try {
                out = NativeUi.layout(handle, r.passRoot, c[0], c[1], d[0], d[1]);
                // Una lista perezosa necesitó componer elementos: se crean sus
                // vistas y se repite (la subcomposición de LazyLayout).
                for (int round = 0; out != null && out.length == 1 && out[0] == -1
                        && round < MAX_LAZY_ROUNDS; round++) {
                    Trace.beginSection("unbound:lazy-compose");
                    try {
                        run(NativeUi.take(handle));
                    } finally {
                        Trace.endSection();
                    }
                    out = NativeUi.layout(handle, r.passRoot, c[0], c[1], d[0], d[1]);
                }
            } finally {
                measuring = false;
                Trace.endSection();
            }
        }
        if (out == null || out.length < 2) {
            return pack(View.resolveSize(0, widthSpec), View.resolveSize(0, heightSpec));
        }
        java.util.HashSet<View> placed = lazyLists.isEmpty() ? null : new java.util.HashSet<>();
        for (int i = 2; i + 8 <= out.length; i += 8) {
            long id = ((long) out[i + 1] << 32) | (out[i] & 0xffffffffL);
            Node n = nodes.get(id);
            if (n == null) {
                continue;
            }
            if (placed != null) {
                placed.add(n.view);
            }
            ViewGroup.LayoutParams lp = n.view.getLayoutParams();
            if (lp instanceof NodeLayout.Params p) {
                if (p.x != out[i + 2] || p.y != out[i + 3] || p.width != out[i + 4]
                        || p.height != out[i + 5]) {
                    // Solo cambia la posición (p. ej. al desplazar una lista):
                    // el padre debe volver a colocar aunque su medida no cambie.
                    forceLayoutUp(n.view);
                }
                p.x = out[i + 2];
                p.y = out[i + 3];
                p.width = out[i + 4];
                p.height = out[i + 5];
            }
            if (n.view instanceof NodeLayout.Scroll s) {
                s.content.contentWidth = out[i + 6];
                s.content.contentHeight = out[i + 7];
            }
        }
        for (LazyList l : lazyLists) {
            if (!within(l, r)) {
                // De otra ventana: tiene su propia pasada.
                continue;
            }
            // De una lista solo se ven los elementos colocados.
            for (int i = 0, k = l.getChildCount(); i < k; i++) {
                View child = l.getChildAt(i);
                int vis = placed != null && placed.contains(child) ? View.VISIBLE : View.GONE;
                if (child.getVisibility() != vis) {
                    child.setVisibility(vis);
                }
            }
            l.setInfo(NativeUi.listInfo(handle, l.nodeId));
        }
        r.measureChildrenExactly();
        // La colocación pudo descartar elementos que salieron de la vista. Ese
        // lote se lee después de esta pasada y no ahora: así todos los lotes
        // se aplican en el orden en que los produjo Rust (uno atrasado
        // reordenaría la lista con hijos que ya no son los suyos).
        if (!lazyLists.isEmpty() && !lazyTakePosted) {
            lazyTakePosted = true;
            r.post(takeLazy);
        }
        return pack(View.resolveSize(out[0] + ph, widthSpec), View.resolveSize(out[1] + pv, heightSpec));
    }

    private boolean lazyTakePosted;

    /** {@code v} cuelga de {@code ancestor} (misma ventana y misma pasada). */
    private static boolean within(View v, View ancestor) {
        for (ViewParent p = v.getParent(); p != null; p = p.getParent()) {
            if (p == ancestor) {
                return true;
            }
        }
        return false;
    }

    /** Aplica lo pendiente tras una colocación (descartes de las listas). */
    private final Runnable takeLazy = () -> {
        lazyTakePosted = false;
        if (handle != 0 && !measuring) {
            run(NativeUi.take(handle));
        }
    };

    /** Marca para medir y colocar de nuevo al padre de {@code v} y a sus antecesores. */
    private void forceLayoutUp(View v) {
        android.view.ViewParent p = v.getParent();
        while (p instanceof View pv && pv != root) {
            if (pv.isLayoutRequested()) {
                return;
            }
            pv.forceLayout();
            p = pv.getParent();
        }
    }

    /**
     * Desplaza una lista y la vuelve a medir y colocar en el acto, como el
     * {@code forceRemeasure} de {@code LazyListState.scrollBy}. Devuelve lo
     * consumido (positivo: hacia delante).
     */
    float scrollList(LazyList l, float px) {
        if (handle == 0 || measuring) {
            return 0f;
        }
        NativeUi.scroll(handle, l.nodeId, px);
        relayoutNow();
        return l.consumedInfo();
    }

    /** Mide y coloca la raíz ya, con la última medida pedida. */
    void relayoutNow() {
        if (root.lastWidthSpec == -1 || !root.isAttachedToWindow()) {
            root.requestLayout();
            return;
        }
        root.forceLayout();
        root.measure(root.lastWidthSpec, root.lastHeightSpec);
        root.layout(root.getLeft(), root.getTop(), root.getRight(), root.getBottom());
    }

    private static long pack(int w, int h) {
        return ((long) w << 32) | (h & 0xffffffffL);
    }

    /** MeasureSpec → restricciones de Compose (mín, máx) sin el relleno. */
    private static int[] constraints(int spec, int padding) {
        int size = Math.max(0, View.MeasureSpec.getSize(spec) - padding);
        return switch (View.MeasureSpec.getMode(spec)) {
            case View.MeasureSpec.EXACTLY -> new int[] {size, size};
            case View.MeasureSpec.AT_MOST -> new int[] {0, size};
            default -> new int[] {0, Integer.MAX_VALUE};
        };
    }

    /** De borde a borde: la raíz se aparta de barras, recorte y teclado. */
    private void installInsets() {
        // Sin modo declarado, el sistema elegiría desplazar la ventana
        // (adjustPan) y el hueco del teclado se contaría dos veces. Como pide
        // la guía de Compose para imePadding: adjustResize, que de borde a
        // borde solo entrega los márgenes del teclado.
        android.view.Window w = activity.getWindow();
        if ((w.getAttributes().softInputMode & WindowManager.LayoutParams.SOFT_INPUT_MASK_ADJUST)
                == WindowManager.LayoutParams.SOFT_INPUT_ADJUST_UNSPECIFIED) {
            w.setSoftInputMode((w.getAttributes().softInputMode & ~WindowManager.LayoutParams.SOFT_INPUT_MASK_ADJUST)
                    | WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE);
        }
        if (Build.VERSION.SDK_INT >= 30) {
            activity.getWindow().setDecorFitsSystemWindows(false);
            // El controlador de barras necesita la vista de decoración creada.
            activity.getWindow().getDecorView();
            applySystemBars();
            root.setOnApplyWindowInsetsListener((v, insets) -> {
                Insets i = insets.getInsets(WindowInsets.Type.systemBars()
                        | WindowInsets.Type.displayCutout()
                        | WindowInsets.Type.ime());
                v.setPadding(i.left, i.top, i.right, i.bottom);
                return WindowInsets.CONSUMED;
            });
        }
    }

    /** Iconos de las barras claros u oscuros según el tema vigente. */
    private void applySystemBars() {
        if (Build.VERSION.SDK_INT >= 30) {
            WindowInsetsController wic = activity.getWindow().getInsetsController();
            if (wic != null) {
                int light = WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS
                        | WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS;
                wic.setSystemBarsAppearance(theme.dark ? 0 : light, light);
            }
        }
    }

    // ------------------------------------------------------------------
    // Órdenes del núcleo.

    @Override
    public void appearance(int themeMode, float textScale, int direction) {
        boolean dark = themeMode == 2 || (themeMode == 0 && Theme.systemDark(activity));
        theme = new Theme(activity, dark, textScale);
        root.setLayoutDirection(direction == 1 ? View.LAYOUT_DIRECTION_LTR
                : direction == 2 ? View.LAYOUT_DIRECTION_RTL : View.LAYOUT_DIRECTION_LOCALE);
        this.direction = direction;
        for (Node d : dialogs) {
            d.dialog.setRtl(rtl());
            d.container.requestLayout();
        }
        activity.getWindow().setBackgroundDrawable(new android.graphics.drawable.ColorDrawable(theme.surface));
        applySystemBars();
        for (Node n : nodes.values()) {
            restyle(n);
        }
        root.requestLayout();
    }

    /** Dirección pedida por la app: 0 la del sistema, 1 LTR, 2 RTL. */
    private int direction;

    private boolean rtl() {
        if (direction != 0) {
            return direction == 2;
        }
        return activity.getResources().getConfiguration().getLayoutDirection() == View.LAYOUT_DIRECTION_RTL;
    }

    /** Aspecto de un botón según su estilo ({@code Button} o {@code TextButton}). */
    private void styleButton(Node n) {
        Button b = (Button) n.view;
        if (n.buttonStyle == Commands.Props.BUTTON_TEXT) {
            theme.textButton(b, background(n));
        } else {
            theme.filledButton(b, background(n));
        }
        Integer c = color(n);
        if (c != null) {
            b.setTextColor(c);
        }
    }

    /** Vuelve a aplicar el tema a un nodo ya creado. */
    private void restyle(Node n) {
        n.view.forceLayout();
        if (n.view instanceof TextFieldView tf) {
            // Sin setText: perdería la composición del teclado.
            tf.applyTheme(theme);
        } else if (n.view instanceof TextView tv) {
            theme.text(tv, n.style, n.monospace);
            tv.setText(theme.styled(tv, n.text, n.style));
            if (n.kind == Commands.KIND_BUTTON) {
                styleButton(n);
            } else {
                Integer c = color(n);
                tv.setTextColor(c != null ? c : theme.onSurface);
            }
            if (n.kind == Commands.KIND_SWITCH || n.kind == Commands.KIND_RADIO) {
                tv.setMinHeight(theme.dp(48));
            }
            if (tv instanceof android.widget.RadioButton r) {
                r.setButtonTintList(theme.radioTint());
                r.setBackground(theme.rowRipple());
            }
        } else if (background(n) != null) {
            applyBackground(n);
        }
    }

    private void run(byte[] cmds) {
        if (cmds == null) {
            return;
        }
        Trace.beginSection("unbound:apply");
        applying = true;
        try {
            Commands.read(cmds, this);
        } catch (Commands.FormatException e) {
            Log.e(TAG, "lote ilegible tras la versión " + lastVersion, e);
        } finally {
            applying = false;
            Trace.endSection();
        }
    }

    @Override
    public void batchEnd(long version) {
        lastVersion = version;
        // DisposableEffect(dialog) { dialog.show() }: tras aplicar la composición.
        for (Node d : dialogsToShow) {
            if (d.dialog != null && !activity.isFinishing() && !activity.isDestroyed()) {
                d.dialog.show();
            }
        }
        dialogsToShow.clear();
    }

    @Override
    public void create(long id, long parent, int kind, Commands.Props p) {
        View view;
        NodeLayout container = null;
        switch (kind) {
            case Commands.KIND_COLUMN, Commands.KIND_ROW, Commands.KIND_BOX, Commands.KIND_DIALOG_BUTTONS -> {
                container = new NodeLayout(activity, this, false);
                view = container;
            }
            case Commands.KIND_DIALOG -> {
                // El contenido va en su propia ventana y se mide en su propia
                // pasada; en el padre queda un marcador que no ocupa sitio ni
                // se anuncia (Dialog no emite nada en la composición del padre).
                container = new NodeLayout(activity, this, true);
                container.passRoot = id;
                view = new View(activity);
                view.setVisibility(View.GONE);
                view.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS);
            }
            case Commands.KIND_VERTICAL_SCROLL -> {
                NodeLayout.Scroll s = new NodeLayout.Scroll(activity, this);
                container = s.content;
                view = s;
            }
            case Commands.KIND_LAZY_COLUMN -> {
                LazyList l = new LazyList(activity, this);
                l.nodeId = id;
                lazyLists.add(l);
                container = l;
                view = l;
            }
            case Commands.KIND_TEXT -> {
                TextView tv = new TextView(activity);
                theme.text(tv, Theme.BODY);
                tv.setTextColor(theme.onSurface);
                view = tv;
            }
            case Commands.KIND_BUTTON -> {
                Button b = new Button(activity);
                theme.text(b, Theme.LABEL);
                theme.filledButton(b, null);
                view = b;
            }
            case Commands.KIND_SWITCH -> {
                Switch s = new Switch(activity);
                theme.text(s, Theme.BODY);
                s.setTextColor(theme.onSurface);
                s.setMinHeight(theme.dp(48));
                // La onda del tema es «patterned» y se anima cada vez que la
                // ventana gana o pierde el foco (al cerrar un diálogo, por
                // ejemplo): la de toda la fila, estable, como las demás.
                s.setBackground(theme.rowRipple());
                view = s;
            }
            case Commands.KIND_TEXT_FIELD -> view = new TextFieldView(activity, theme);
            case Commands.KIND_IMAGE -> {
                // ContentScale.Fit con Alignment.Center; clipToBounds.
                android.widget.ImageView iv = new android.widget.ImageView(activity);
                iv.setScaleType(android.widget.ImageView.ScaleType.FIT_CENTER);
                iv.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO);
                view = iv;
            }
            case Commands.KIND_RADIO -> {
                android.widget.RadioButton r = new android.widget.RadioButton(activity);
                theme.text(r, Theme.BODY);
                r.setTextColor(theme.onSurface);
                r.setButtonTintList(theme.radioTint());
                r.setMinHeight(theme.dp(48));
                r.setGravity(android.view.Gravity.CENTER_VERTICAL | android.view.Gravity.START);
                theme.radioRow(r);
                view = r;
            }
            default -> view = new View(activity);
        }
        view.setLayoutParams(new NodeLayout.Params());
        Node n = new Node(id, kind, view, container);
        n.style = kind == Commands.KIND_BUTTON ? Theme.LABEL : Theme.BODY;
        view.setTag(n);
        if (kind == Commands.KIND_DIALOG) {
            container.setTag(n);
            n.dialog = new UnboundDialog(activity, container, rtl(),
                    () -> event(n, NativeUi.EVENT_DISMISS_REQUEST, false));
            dialogs.add(n);
            dialogsToShow.add(n);
        }
        Node parentNode = nodes.get(parent);
        n.parentEnabled = parentNode == null || (parentNode.enabled && parentNode.parentEnabled);
        nodes.put(id, n);
        installListeners(n);
        apply(n, p);
        view.setEnabled(n.enabled && n.parentEnabled);
    }

    @Override
    public void update(long id, Commands.Props p) {
        Node n = nodes.get(id);
        if (n == null) {
            Log.w(TAG, "cambio para un nodo desconocido");
            return;
        }
        apply(n, p);
    }

    @Override
    public void remove(long id) {
        Node n = nodes.get(id);
        if (n == null) {
            return;
        }
        ViewParent parent = n.view.getParent();
        if (parent instanceof ViewGroup g) {
            g.removeView(n.view);
        }
        forget(n);
    }

    private void forget(Node n) {
        nodes.remove(n.id);
        if (n.dialog != null) {
            // onDispose: dismiss.
            n.dialog.dismiss();
            n.dialog = null;
            dialogs.remove(n);
            dialogsToShow.remove(n);
        }
        if (n.view instanceof LazyList l) {
            l.stopFling();
            lazyLists.remove(l);
        }
        if (n.container != null) {
            for (int i = 0, c = n.container.getChildCount(); i < c; i++) {
                Object tag = n.container.getChildAt(i).getTag();
                if (tag instanceof Node child) {
                    forget(child);
                }
            }
        }
    }

    @Override
    public void order(long parent, long[] children) {
        Node p = nodes.get(parent);
        if (p == null || p.container == null) {
            Log.w(TAG, "orden para un contenedor desconocido");
            return;
        }
        NodeLayout g = p.container;
        for (int i = 0; i < children.length; i++) {
            Node c = nodes.get(children[i]);
            if (c == null) {
                continue;
            }
            View v = c.view;
            if (i < g.getChildCount() && g.getChildAt(i) == v) {
                continue;
            }
            ViewParent vp = v.getParent();
            if (vp == g) {
                g.removeViewInLayout(v);
            } else if (vp instanceof ViewGroup other) {
                other.removeView(v);
            }
            g.addView(v, Math.min(i, g.getChildCount()));
        }
        while (g.getChildCount() > children.length) {
            View extra = g.getChildAt(children.length);
            g.removeViewAt(children.length);
            if (extra.getTag() instanceof Node orphan) {
                forget(orphan);
            }
        }
    }

    @Override
    public void layout() {
        root.requestLayout();
        for (Node d : dialogs) {
            d.container.requestLayout();
        }
    }

    @Override
    public void subscribe(long id, String source, byte[] args) {
        Subscription sub = new Subscription(source, args);
        subscriptions.put(id, sub);
        if (started) {
            open(id, sub);
        }
    }

    /**
     * Orden de una sola vez: se ejecuta en el acto, en el mismo turno del
     * hilo principal que el evento que la pidió (así una confirmación no se
     * pierde si la actividad se recrea justo después), y se responde una vez.
     * La respuesta siempre se entrega en un turno posterior, nunca dentro de
     * la lectura de órdenes; si la ventana ya se cerró, se descarta.
     */
    @Override
    public void call(long id, String target, byte[] args) {
        PlatformAction a = actions.get(target);
        java.util.concurrent.atomic.AtomicBoolean replied = new java.util.concurrent.atomic.AtomicBoolean();
        PlatformAction.Reply reply = new PlatformAction.Reply() {
            @Override
            public void ok(byte[] payload) {
                if (replied.compareAndSet(false, true)) {
                    byte[] p = payload == null ? new byte[0] : payload;
                    main.post(() -> answer(id, 1, p));
                }
            }

            @Override
            public void unavailable() {
                if (replied.compareAndSet(false, true)) {
                    main.post(() -> answer(id, 0, null));
                }
            }
        };
        if (a == null) {
            Log.w(TAG, "orden desconocida: " + target);
            reply.unavailable();
            return;
        }
        if (handle == 0) {
            return;
        }
        try {
            a.run(activity, args, reply);
        } catch (RuntimeException e) {
            Log.w(TAG, "la orden " + target + " falló", e);
            reply.unavailable();
        }
    }

    private void answer(long id, int ok, byte[] payload) {
        if (handle != 0) {
            run(NativeUi.callResult(handle, id, ok, payload));
        }
    }

    /** onStart: abre las fuentes (vuelve a leer lo que haya cambiado mientras tanto). */
    void start() {
        started = true;
        for (Map.Entry<Long, Subscription> e : subscriptions.entrySet()) {
            if (e.getValue().running == null) {
                open(e.getKey(), e.getValue());
            }
        }
    }

    /** onStop: cierra las fuentes; la app conserva su último estado. */
    void stop() {
        started = false;
        for (Subscription sub : subscriptions.values()) {
            closeRunning(sub);
        }
    }

    private void open(long id, Subscription sub) {
        int opening = ++sub.opening;
        PlatformSource.Emitter out = new PlatformSource.Emitter() {
            @Override
            public void data(byte[] payload) {
                main.post(() -> deliver(id, sub, opening, NativeUi.PLATFORM_DATA, payload));
            }

            @Override
            public void lost() {
                main.post(() -> deliver(id, sub, opening, NativeUi.PLATFORM_LOST, null));
            }
        };
        PlatformSource s = sources.get(sub.source);
        sub.running = () -> {};
        if (s == null) {
            Log.w(TAG, "fuente desconocida: " + sub.source);
            out.lost();
            return;
        }
        try {
            sub.running = s.start(activity, sub.args, out);
        } catch (RuntimeException e) {
            Log.e(TAG, "no se pudo suscribir a " + sub.source, e);
            out.lost();
        }
    }

    private void deliver(long id, Subscription sub, int opening, int kind, byte[] payload) {
        if (handle == 0 || subscriptions.get(id) != sub || sub.opening != opening || sub.running == null) {
            return;
        }
        run(NativeUi.platform(handle, id, kind, payload));
    }

    private static void closeRunning(Subscription sub) {
        AutoCloseable c = sub.running;
        sub.running = null;
        if (c != null) {
            closeQuietly(c);
        }
    }

    @Override
    public void unsubscribe(long id) {
        Subscription sub = subscriptions.remove(id);
        if (sub != null) {
            closeRunning(sub);
        }
    }

    @Override
    public void composeError(String message) {
        Log.e(TAG, "composición rechazada: " + message);
    }

    private static void closeQuietly(AutoCloseable c) {
        try {
            c.close();
        } catch (Exception e) {
            Log.w(TAG, "error al cerrar una suscripción", e);
        }
    }

    // ------------------------------------------------------------------
    // Propiedades y eventos.

    private void installListeners(Node n) {
        switch (n.kind) {
            case Commands.KIND_BUTTON -> n.view.setOnClickListener(v -> event(n, NativeUi.EVENT_CLICK, false));
            case Commands.KIND_RADIO -> n.view.setOnClickListener(v -> {
                // RadioButton se marca sola antes de avisar: se envía la pulsación
                // y lo mostrado vuelve a ser lo que decida la app (controlado).
                event(n, NativeUi.EVENT_CLICK, false);
                android.widget.CompoundButton cb = (android.widget.CompoundButton) v;
                if (cb.isChecked() != n.checked) {
                    applying = true;
                    try {
                        cb.setChecked(n.checked);
                    } finally {
                        applying = false;
                    }
                }
            });
            case Commands.KIND_SWITCH -> ((Switch) n.view).setOnCheckedChangeListener((b, on) -> {
                if (applying) {
                    return;
                }
                event(n, NativeUi.EVENT_TOGGLE, on);
                // Componente controlado: lo mostrado es lo que decida la app.
                if (b.isChecked() != n.checked) {
                    applying = true;
                    try {
                        b.setChecked(n.checked);
                    } finally {
                        applying = false;
                    }
                }
            });
            case Commands.KIND_TEXT_FIELD -> ((TextFieldView) n.view).setListener(new TextFieldView.Listener() {
                @Override
                public void textChanged(TextFieldView v, String text) {
                    fieldChanged(n, v, text);
                }

                @Override
                public boolean imeAction(TextFieldView v, int actionId) {
                    return fieldAction(n, v, actionId);
                }
            });
            default -> {}
        }
        n.view.setAccessibilityDelegate(new View.AccessibilityDelegate() {
            @Override
            public void onInitializeAccessibilityNodeInfo(View host, AccessibilityNodeInfo info) {
                super.onInitializeAccessibilityNodeInfo(host, info);
                if (n.testTag != null) {
                    // Como testTagsAsResourceId de Compose: By.res("tag") en UiAutomator.
                    info.setViewIdResourceName(n.testTag);
                }
                if (n.heading && Build.VERSION.SDK_INT >= 28) {
                    info.setHeading(true);
                }
                if (n.longClickable && n.longClickLabel != null) {
                    // onLongClickLabel: la acción lleva el nombre que da la app.
                    info.removeAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_LONG_CLICK);
                    info.addAction(new AccessibilityNodeInfo.AccessibilityAction(
                            AccessibilityNodeInfo.ACTION_LONG_CLICK, n.longClickLabel));
                }
                collectionInfo(n, info);
                if (n.kind == Commands.KIND_RADIO && n.checked) {
                    // Como AndroidComposeViewAccessibilityDelegateCompat: una
                    // opción (RadioButton o Tab) ya elegida no se anuncia como
                    // pulsable ni ofrece ACTION_CLICK.
                    info.setClickable(false);
                    info.removeAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_CLICK);
                }
            }
        });
    }

    // ------------------------------------------------------------------
    // Grupos de selección única: port de setCollectionInfo y
    // setCollectionItemInfo de Compose (ui/platform/accessibility/CollectionInfo.kt)
    // para SemanticsProperties.SelectableGroup.

    @SuppressWarnings("deprecation") // obtain(): API 21; el Builder es de API 33.
    private void collectionInfo(Node n, AccessibilityNodeInfo info) {
        if (n.selectableGroup) {
            java.util.List<Node> items = selectableChildren(n);
            if (!items.isEmpty()) {
                boolean horizontal = horizontallyStacked(items);
                // Compose pasa siempre SELECTION_MODE_NONE (obtain(filas, columnas, false, 0)).
                info.setCollectionInfo(AccessibilityNodeInfo.CollectionInfo.obtain(
                        horizontal ? 1 : items.size(),
                        horizontal ? items.size() : 1,
                        false,
                        AccessibilityNodeInfo.CollectionInfo.SELECTION_MODE_NONE));
            }
        }
        if (n.kind == Commands.KIND_RADIO) {
            Node group = parentNode(n);
            if (group != null && group.selectableGroup) {
                java.util.List<Node> items = selectableChildren(group);
                int index = items.indexOf(n);
                if (index >= 0) {
                    boolean horizontal = horizontallyStacked(items);
                    info.setCollectionItemInfo(AccessibilityNodeInfo.CollectionItemInfo.obtain(
                            horizontal ? 0 : index, 1, horizontal ? index : 0, 1, false, n.checked));
                }
            }
        }
    }

    /** Opciones hijas en orden de colocación. */
    private static java.util.List<Node> selectableChildren(Node group) {
        java.util.List<Node> out = new java.util.ArrayList<>();
        if (group.container == null) {
            return out;
        }
        for (int i = 0; i < group.container.getChildCount(); i++) {
            if (group.container.getChildAt(i).getTag() instanceof Node c && c.kind == Commands.KIND_RADIO) {
                out.add(c);
            }
        }
        return out;
    }

    private static Node parentNode(Node n) {
        ViewParent p = n.view.getParent();
        while (p instanceof View v) {
            if (v.getTag() instanceof Node pn && pn.container != null) {
                return pn;
            }
            p = v.getParent();
        }
        return null;
    }

    /** calculateIfHorizontallyStacked: compara los centros consecutivos. */
    private static boolean horizontallyStacked(java.util.List<Node> items) {
        if (items.size() < 2) {
            return true;
        }
        float dx = 0;
        float dy = 0;
        int[] a = new int[2];
        int[] b = new int[2];
        for (int i = 0; i + 1 < items.size(); i++) {
            View v1 = items.get(i).view;
            View v2 = items.get(i + 1).view;
            v1.getLocationOnScreen(a);
            v2.getLocationOnScreen(b);
            dx += Math.abs((a[0] + v1.getWidth() / 2f) - (b[0] + v2.getWidth() / 2f));
            dy += Math.abs((a[1] + v1.getHeight() / 2f) - (b[1] + v2.getHeight() / 2f));
        }
        return dy < dx;
    }

    private void event(Node n, int kind, boolean value) {
        if (handle == 0 || applying) {
            return;
        }
        Trace.beginSection("unbound:event");
        try {
            run(NativeUi.event(handle, n.id, kind, value));
        } finally {
            Trace.endSection();
        }
    }

    private void apply(Node n, Commands.Props p) {
        View v = n.view;
        if (p.has(Commands.Props.BUTTON_STYLE)) {
            n.buttonStyle = p.buttonStyle;
            if (n.kind == Commands.KIND_BUTTON) {
                styleButton(n);
            }
        }
        if (p.has(Commands.Props.PANE_TITLE) && Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            // Como paneTitle de Compose: TalkBack anuncia el panel al aparecer.
            v.setAccessibilityPaneTitle(switch (p.paneTitleKind) {
                case Commands.Props.PANE_TEXT -> p.paneTitle;
                case Commands.Props.PANE_DIALOG -> activity.getString(R.string.unbound_m3c_dialog);
                default -> null;
            });
        }
        if (v instanceof TextFieldView tf) {
            applyField(n, tf, p);
        }
        // Un campo no pasa por el texto con estilo de las etiquetas.
        TextView tv = v instanceof TextView t && !(v instanceof TextFieldView) ? t : null;
        boolean restyle = false;
        if (p.has(Commands.Props.TEXT)) {
            n.text = p.text;
            restyle = true;
        }
        if (p.has(Commands.Props.MONOSPACE)) {
            n.monospace = p.monospace;
        }
        if ((p.has(Commands.Props.STYLE) || p.has(Commands.Props.MONOSPACE)) && tv != null) {
            if (p.has(Commands.Props.STYLE)) {
                n.style = p.style;
            }
            theme.text(tv, n.style, n.monospace);
            restyle = true;
        }
        if (restyle && tv != null) {
            tv.setText(theme.styled(tv, n.text, n.style));
        }
        if ((restyle || p.has(Commands.Props.MAX_LINES)) && tv != null) {
            // Sus parámetros guardan el tamaño que asignó el motor: para TextView
            // el ancho es fijo y setText no pide medir si el alto no cambia.
            // Sin esto, View.measure devolvería la medida del texto anterior.
            tv.requestLayout();
        }
        if (p.has(Commands.Props.COLOR)) {
            n.color = p.color;
            n.colorRole = p.colorRole;
        }
        if (p.has(Commands.Props.COLOR) && tv != null) {
            if (n.kind == Commands.KIND_BUTTON) {
                styleButton(n);
            } else {
                Integer c = color(n);
                tv.setTextColor(c != null ? c : theme.onSurface);
            }
        }
        boolean decor = false;
        if (p.has(Commands.Props.BACKGROUND)) {
            n.background = p.background;
            n.backgroundRole = p.backgroundRole;
            decor = true;
        }
        if (p.has(Commands.Props.CORNER_RADIUS)) {
            n.cornerRadius = p.cornerRadius;
            decor = true;
        }
        if (decor) {
            applyBackground(n);
        }
        if (p.has(Commands.Props.MAX_LINES) && tv != null) {
            if (p.maxLines > 0) {
                tv.setMaxLines(p.maxLines);
                tv.setEllipsize(TextUtils.TruncateAt.END);
            } else {
                tv.setMaxLines(Integer.MAX_VALUE);
                tv.setEllipsize(null);
            }
        }
        if (p.has(Commands.Props.ENABLED)) {
            n.enabled = p.enabled;
            propagateEnabled(n);
        }
        if (p.has(Commands.Props.CHECKED)) {
            n.checked = p.checked;
            if (v instanceof android.widget.CompoundButton s && s.isChecked() != p.checked) {
                boolean was = applying;
                applying = true;
                try {
                    s.setChecked(p.checked);
                } finally {
                    applying = was;
                }
            }
        }
        if (p.has(Commands.Props.CLICKABLE)) {
            n.clickable = p.clickable;
            if (n.kind != Commands.KIND_BUTTON && n.kind != Commands.KIND_SWITCH
                    && n.kind != Commands.KIND_RADIO) {
                if (p.clickable) {
                    v.setOnClickListener(x -> event(n, NativeUi.EVENT_CLICK, false));
                } else {
                    v.setOnClickListener(null);
                    v.setClickable(false);
                }
            }
        }
        if (p.has(Commands.Props.DESCRIPTION)) {
            v.setContentDescription(p.description);
            if (n.kind == Commands.KIND_IMAGE) {
                // Image(contentDescription = null) no emite semántica.
                v.setImportantForAccessibility(p.description != null
                        ? View.IMPORTANT_FOR_ACCESSIBILITY_YES
                        : View.IMPORTANT_FOR_ACCESSIBILITY_NO);
            }
        }
        if (p.has(Commands.Props.IMAGE)) {
            setImage(n, p.image);
        }
        if (p.has(Commands.Props.LONG_CLICK_LABEL)) {
            n.longClickLabel = p.longClickLabel;
        }
        if (p.has(Commands.Props.LONG_CLICKABLE)) {
            n.longClickable = p.longClickable;
            if (p.longClickable) {
                // View hace la respuesta háptica de LONG_PRESS al devolver true,
                // como HapticFeedbackType.LongPress de combinedClickable.
                v.setOnLongClickListener(x -> {
                    event(n, NativeUi.EVENT_LONG_CLICK, false);
                    return true;
                });
            } else {
                v.setOnLongClickListener(null);
                v.setLongClickable(false);
            }
        }
        if (p.has(Commands.Props.HEADING)) {
            n.heading = p.heading;
            if (Build.VERSION.SDK_INT >= 28) {
                v.setAccessibilityHeading(p.heading);
            }
        }
        if (p.has(Commands.Props.LIVE_REGION)) {
            v.setAccessibilityLiveRegion(p.liveRegion
                    ? View.ACCESSIBILITY_LIVE_REGION_POLITE
                    : View.ACCESSIBILITY_LIVE_REGION_NONE);
        }
        if (p.has(Commands.Props.TEST_TAG)) {
            n.testTag = p.testTag;
        }
        if (p.has(Commands.Props.SELECTABLE_GROUP)) {
            n.selectableGroup = p.selectableGroup;
            // Como en Compose, el grupo es un nodo propio para TalkBack.
            v.setImportantForAccessibility(p.selectableGroup
                    ? View.IMPORTANT_FOR_ACCESSIBILITY_YES
                    : View.IMPORTANT_FOR_ACCESSIBILITY_AUTO);
        }
    }

    /**
     * Pide la imagen de {@code key} y la pone al llegar si el nodo sigue vivo
     * con esa misma clave. Con tamaño fijo no cambia la colocación; si no, se
     * vuelve a medir con el tamaño propio del dibujo.
     */
    private void setImage(Node n, String key) {
        android.widget.ImageView iv = (android.widget.ImageView) n.view;
        n.image = key;
        if (key == null) {
            iv.setImageDrawable(null);
            return;
        }
        Drawable hit = images.cached(key);
        if (hit != null) {
            iv.setImageDrawable(hit);
            return;
        }
        iv.setImageDrawable(null);
        images.load(key, d -> {
            if (handle == 0 || nodes.get(n.id) != n || !key.equals(n.image)) {
                return;
            }
            iv.setImageDrawable(d);
            iv.requestLayout();
        });
    }

    private void applyField(Node n, TextFieldView tf, Commands.Props p) {
        if (p.has(Commands.Props.TEXT)) {
            n.text = p.text;
            if (tf.isDispatching()) {
                // La app cambió lo escrito mientras se le avisaba: se pone en
                // el siguiente turno, como la recomposición de Compose.
                main.post(() -> reconcileField(n, tf));
            } else {
                tf.setValue(p.text);
            }
        }
        if (p.has(Commands.Props.HINT)) {
            tf.setPlaceholder(p.hint);
        }
        if (p.has(Commands.Props.KEYBOARD)) {
            tf.setKeyboard(p.keyboard);
        }
        if (p.has(Commands.Props.MAX_LINES)) {
            tf.setMaxLinesValue(p.maxLines);
        }
        if (p.has(Commands.Props.IME_HANDLER)) {
            n.imeHandler = p.imeHandler;
        }
    }

    /** Lo mostrado vuelve a ser el valor de la app (componente controlado). */
    private void reconcileField(Node n, TextFieldView tf) {
        if (nodes.get(n.id) == n) {
            tf.setValue(n.text);
        }
    }

    /** La persona escribió: la app decide el valor. */
    private void fieldChanged(Node n, TextFieldView tf, String text) {
        if (handle == 0 || applying || text.equals(n.text)) {
            return;
        }
        Trace.beginSection("unbound:text");
        try {
            run(NativeUi.textChanged(handle, n.id, TextFieldView.utf8(text)));
        } finally {
            Trace.endSection();
        }
        // Si la app no aceptó el cambio, no llega texto nuevo: se vuelve al suyo.
        if (!text.equals(n.text)) {
            main.post(() -> reconcileField(n, tf));
        }
    }

    /**
     * Tecla de acción, como {@code KeyboardActionRunner}: la de la app si es
     * la acción configurada y la atiende; si no, la de {@code TextView}
     * (Siguiente y Anterior mueven el foco, Hecho oculta el teclado), que es la
     * acción por defecto de Compose.
     */
    private boolean fieldAction(Node n, TextFieldView tf, int actionId) {
        int configured = Commands.Keyboard.imeAction(tf.keyboard());
        boolean appAction = configured != 0 && configured != 1 && TextFieldView.imeActionOf(actionId) == configured;
        if (!appAction || !n.imeHandler || handle == 0) {
            return false;
        }
        event(n, NativeUi.EVENT_IME_ACTION, false);
        return true;
    }

    private void applyBackground(Node n) {
        if (n.kind == Commands.KIND_BUTTON) {
            styleButton(n);
            return;
        }
        Integer bg = background(n);
        if (bg == null) {
            n.view.setBackground(null);
            return;
        }
        GradientDrawable d = new GradientDrawable();
        d.setColor(bg);
        d.setCornerRadius(n.cornerRadius * theme.density);
        n.view.setBackground(d);
        n.view.setClipToOutline(n.cornerRadius > 0);
    }

    /** Color de texto del nodo: su rol del tema, su ARGB o {@code null} (el del tema). */
    private Integer color(Node n) {
        return n.colorRole >= 0 ? Integer.valueOf(theme.role(n.colorRole)) : n.color;
    }

    /** Fondo del nodo: su rol del tema, su ARGB o {@code null}. */
    private Integer background(Node n) {
        return n.backgroundRole >= 0 ? Integer.valueOf(theme.role(n.backgroundRole)) : n.background;
    }

    /** Un nodo está habilitado si lo están él y todos sus antecesores. */
    private void propagateEnabled(Node n) {
        n.view.setEnabled(n.enabled && n.parentEnabled);
        if (n.container == null) {
            return;
        }
        boolean effective = n.enabled && n.parentEnabled;
        for (int i = 0, c = n.container.getChildCount(); i < c; i++) {
            if (n.container.getChildAt(i).getTag() instanceof Node child) {
                child.parentEnabled = effective;
                propagateEnabled(child);
            }
        }
    }
}
