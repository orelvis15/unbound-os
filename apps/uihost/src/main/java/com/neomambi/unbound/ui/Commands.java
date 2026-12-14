package com.neomambi.unbound.ui;

import java.nio.charset.StandardCharsets;

/**
 * Decodifica las órdenes que devuelve el núcleo en Rust.
 *
 * <p>Formato (little endian), definido en {@code rust/ui/android/src/commands.rs} y
 * {@code rust/ui/core/src/patch.rs}:
 *
 * <pre>
 * órdenes = "UBC1" n:u32 orden*
 * orden   = 1 n:u32 lote[n]                     (aplicar parches)
 *         | 2 id:u64 fuente:cadena args:bytes    (suscribir)
 *         | 3 id:u64                             (retirar suscripción)
 *         | 4 mensaje:cadena                     (composición rechazada)
 * lote    = "UBP1" versión:u64 n:u32 op*
 * op      = 1 id:u64 padre:u64 clase:u8 n:u8 prop*   (alta)
 *         | 2 id:u64 n:u8 prop*                       (cambio)
 *         | 3 id:u64                                  (baja del subárbol)
 *         | 4 padre:u64 n:u32 id:u64*                 (orden exacto de hijos)
 *         | 5                                         (nueva medida)
 * cadena  = n:u32 utf8[n]      bytes = n:u32 [n]     opcional = 0 | 1 valor
 * </pre>
 *
 * <p>Java puro (sin Android) para probarlo en la JVM con los mismos bytes de
 * referencia que la prueba de Rust.
 */
public final class Commands {

    /** Clases de nodo ({@code Kind} en Rust). */
    public static final int KIND_COLUMN = 1;
    public static final int KIND_ROW = 2;
    public static final int KIND_BOX = 3;
    public static final int KIND_VERTICAL_SCROLL = 4;
    public static final int KIND_LAZY_COLUMN = 5;
    /** Diálogo: su contenido va en su propia ventana. */
    public static final int KIND_DIALOG = 6;
    /** Fila de botones de {@code AlertDialog}. */
    public static final int KIND_DIALOG_BUTTONS = 7;
    public static final int KIND_TEXT = 10;
    public static final int KIND_BUTTON = 11;
    public static final int KIND_SWITCH = 12;
    public static final int KIND_RADIO = 14;
    public static final int KIND_SPACER = 13;
    public static final int KIND_TEXT_FIELD = 15;
    /** Imagen que resuelve una {@link ImageSource} por su clave. */
    public static final int KIND_IMAGE = 16;

    /** Receptor de las órdenes decodificadas, en orden. */
    public interface Sink {
        void create(long id, long parent, int kind, Props props);

        void update(long id, Props props);

        void remove(long id);

        void order(long parent, long[] children);

        void layout();

        default void batchStart(long version) {}

        default void batchEnd(long version) {}

        void subscribe(long id, String source, byte[] args);

        void unsubscribe(long id);

        void composeError(String message);

        /**
         * Orden de una sola vez ({@code ctx.call}): ejecutarla exactamente una
         * vez y responder con {@code NativeUi.callResult} y el mismo id.
         */
        default void call(long id, String target, byte[] args) {}

        /**
         * Aspecto pedido por la app: tema (0 sistema, 1 claro, 2 oscuro),
         * escala de texto sobre la del sistema y dirección (0 sistema, 1 LTR,
         * 2 RTL). Llega antes del lote de la misma composición.
         */
        default void appearance(int theme, float textScale, int direction) {}

        /**
         * La app empieza o deja de atender «atrás» ({@code App::back}, como
         * {@code BackHandler}). Llega antes del lote de la misma composición.
         */
        default void backHandler(boolean enabled) {}

        /** La colocación cambió sin parches (la app desplazó una lista). */
        default void relayout() {}
    }

    /** Error de formato: el lote se descarta entero. */
    public static final class FormatException extends Exception {
        FormatException(String what) {
            super(what);
        }
    }

    private Commands() {}

    /** Decodifica y entrega todas las órdenes; {@code null} no hace nada. */
    public static void read(byte[] bytes, Sink sink) throws FormatException {
        if (bytes == null) {
            return;
        }
        Reader r = new Reader(bytes, 0, bytes.length);
        r.magic('U', 'B', 'C', '1');
        int n = r.u32();
        for (int i = 0; i < n; i++) {
            int tag = r.u8();
            switch (tag) {
                case 1 -> {
                    int len = r.u32();
                    int start = r.pos;
                    r.skip(len);
                    readBatch(bytes, start, len, sink);
                }
                case 2 -> {
                    long id = r.u64();
                    String source = r.string();
                    byte[] args = r.bytes();
                    sink.subscribe(id, source, args);
                }
                case 3 -> sink.unsubscribe(r.u64());
                case 6 -> {
                    long id = r.u64();
                    String target = r.string();
                    byte[] args = r.bytes();
                    sink.call(id, target, args);
                }
                case 4 -> sink.composeError(r.string());
                case 5 -> {
                    int theme = r.u8();
                    float scale = Float.intBitsToFloat(r.u32());
                    int direction = r.u8();
                    if (theme > 2 || direction > 2 || !(scale > 0f) || scale > 8f) {
                        throw new FormatException("aspecto no válido");
                    }
                    sink.appearance(theme, scale, direction);
                }
                case 7 -> sink.backHandler(r.bool());
                case 8 -> sink.relayout();
                default -> throw new FormatException("orden " + tag);
            }
        }
        r.end();
    }

    /** Decodifica un lote de parches suelto. */
    public static void readBatch(byte[] bytes, int off, int len, Sink sink) throws FormatException {
        Reader r = new Reader(bytes, off, off + len);
        r.magic('U', 'B', 'P', '1');
        long version = r.u64();
        int n = r.u32();
        sink.batchStart(version);
        for (int i = 0; i < n; i++) {
            int tag = r.u8();
            switch (tag) {
                case 1 -> {
                    long id = r.u64();
                    long parent = r.u64();
                    int kind = r.u8();
                    sink.create(id, parent, kind, r.props());
                }
                case 2 -> {
                    long id = r.u64();
                    sink.update(id, r.props());
                }
                case 3 -> sink.remove(r.u64());
                case 4 -> {
                    long parent = r.u64();
                    int k = r.u32();
                    if (k > (r.limit - r.pos) / 8) {
                        throw new FormatException("orden demasiado largo");
                    }
                    long[] children = new long[k];
                    for (int j = 0; j < k; j++) {
                        children[j] = r.u64();
                    }
                    sink.order(parent, children);
                }
                case 5 -> sink.layout();
                default -> throw new FormatException("op " + tag);
            }
        }
        r.end();
        sink.batchEnd(version);
    }

    /** Propiedades presentes en un alta o un cambio. */
    public static final class Props {
        public static final int TEXT = 1;
        public static final int STYLE = 2;
        public static final int COLOR = 3;
        public static final int BACKGROUND = 4;
        public static final int CORNER_RADIUS = 5;
        public static final int MAX_LINES = 6;
        public static final int ENABLED = 7;
        public static final int CHECKED = 8;
        public static final int CLICKABLE = 9;
        public static final int DESCRIPTION = 10;
        public static final int HEADING = 11;
        public static final int LIVE_REGION = 12;
        public static final int TEST_TAG = 13;
        public static final int SELECTABLE_GROUP = 14;
        public static final int HINT = 15;
        public static final int KEYBOARD = 16;
        public static final int IME_HANDLER = 17;
        public static final int BUTTON_STYLE = 18;
        public static final int PANE_TITLE = 19;
        public static final int IMAGE = 20;
        public static final int LONG_CLICKABLE = 21;
        public static final int LONG_CLICK_LABEL = 22;
        public static final int MONOSPACE = 23;

        /** {@code ButtonStyle}: {@code Button} relleno. */
        public static final int BUTTON_FILLED = 0;
        /** {@code ButtonStyle}: {@code TextButton}. */
        public static final int BUTTON_TEXT = 1;

        /** Título de panel: ninguno, texto de la app o el de diálogo de Material 3. */
        public static final int PANE_NONE = 0;
        public static final int PANE_TEXT = 1;
        public static final int PANE_DIALOG = 2;

        private int mask;
        public String text;
        public int style;
        /** {@code null} (y sin rol): color por defecto del tema. */
        public Integer color;
        /** Rol de Material 3 del texto ({@code ColorRole}) o -1. */
        public int colorRole = -1;
        public Integer background;
        /** Rol de Material 3 del fondo o -1. */
        public int backgroundRole = -1;
        public float cornerRadius;
        public int maxLines;
        public boolean enabled;
        public boolean checked;
        public boolean clickable;
        public String description;
        public boolean heading;
        public boolean liveRegion;
        public String testTag;
        public boolean selectableGroup;
        /** Texto de ayuda de un campo vacío ({@code placeholder}). */
        public String hint;
        /** Opciones del teclado; ver {@link Keyboard}. */
        public int keyboard;
        /** La app atiende la tecla de acción. */
        public boolean imeHandler;
        public int buttonStyle;
        /** {@link #PANE_NONE}, {@link #PANE_TEXT} o {@link #PANE_DIALOG}. */
        public int paneTitleKind;
        /** Con {@link #PANE_TEXT}. */
        public String paneTitle;
        /** Clave de la imagen ({@code esquema:resto}) o {@code null}. */
        public String image;
        public boolean longClickable;
        /** Nombre de la acción de pulsación larga ({@code onLongClickLabel}). */
        public String longClickLabel;
        /** Fuente monoespaciada ({@code FontFamily.Monospace}). */
        public boolean monospace;

        public boolean has(int tag) {
            return (mask & (1 << tag)) != 0;
        }

        public boolean isEmpty() {
            return mask == 0;
        }

        void set(int tag) {
            mask |= 1 << tag;
        }
    }

    /**
     * Opciones del teclado empaquetadas como {@code KeyboardOptions::to_bits}:
     * mayúsculas (bits 0-1, {@code KeyboardCapitalization}), autocorrección
     * (bit 2), tipo de teclado (bits 3-6, códigos de {@code KeyboardType}),
     * acción (bits 7-9, códigos de {@code ImeAction}) y una línea (bit 10).
     */
    public static final class Keyboard {
        /** Lo de Compose por defecto: autocorrección, texto, acción por defecto. */
        public static final int DEFAULT = 1 << 2 | 1 << 3 | 1 << 7;

        private Keyboard() {}

        public static int capitalization(int k) {
            return k & 3;
        }

        public static boolean autoCorrect(int k) {
            return (k & (1 << 2)) != 0;
        }

        public static int type(int k) {
            return (k >>> 3) & 0xf;
        }

        public static int imeAction(int k) {
            return (k >>> 7) & 7;
        }

        public static boolean singleLine(int k) {
            return (k & (1 << 10)) != 0;
        }
    }

    private static final class Reader {
        final byte[] b;
        int pos;
        final int limit;

        Reader(byte[] b, int pos, int limit) {
            this.b = b;
            this.pos = pos;
            this.limit = limit;
        }

        void need(int n) throws FormatException {
            if (n < 0 || limit - pos < n) {
                throw new FormatException("fin inesperado");
            }
        }

        void skip(int n) throws FormatException {
            need(n);
            pos += n;
        }

        void end() throws FormatException {
            if (pos != limit) {
                throw new FormatException("datos de más");
            }
        }

        void magic(char a, char c, char d, char e) throws FormatException {
            need(4);
            if (b[pos] != a || b[pos + 1] != c || b[pos + 2] != d || b[pos + 3] != e) {
                throw new FormatException("cabecera");
            }
            pos += 4;
        }

        int u8() throws FormatException {
            need(1);
            return b[pos++] & 0xff;
        }

        int u16() throws FormatException {
            need(2);
            int v = (b[pos] & 0xff) | (b[pos + 1] & 0xff) << 8;
            pos += 2;
            return v;
        }

        int u32() throws FormatException {
            need(4);
            int v = (b[pos] & 0xff)
                    | (b[pos + 1] & 0xff) << 8
                    | (b[pos + 2] & 0xff) << 16
                    | (b[pos + 3] & 0xff) << 24;
            pos += 4;
            if (v < 0) {
                throw new FormatException("longitud");
            }
            return v;
        }

        int i32() throws FormatException {
            need(4);
            int v = (b[pos] & 0xff)
                    | (b[pos + 1] & 0xff) << 8
                    | (b[pos + 2] & 0xff) << 16
                    | (b[pos + 3] & 0xff) << 24;
            pos += 4;
            return v;
        }

        long u64() throws FormatException {
            need(8);
            long v = 0;
            for (int i = 7; i >= 0; i--) {
                v = (v << 8) | (b[pos + i] & 0xff);
            }
            pos += 8;
            return v;
        }

        boolean bool() throws FormatException {
            int v = u8();
            if (v > 1) {
                throw new FormatException("booleano");
            }
            return v == 1;
        }

        String string() throws FormatException {
            int n = u32();
            need(n);
            String s = new String(b, pos, n, StandardCharsets.UTF_8);
            pos += n;
            return s;
        }

        byte[] bytes() throws FormatException {
            int n = u32();
            need(n);
            byte[] out = new byte[n];
            System.arraycopy(b, pos, out, 0, n);
            pos += n;
            return out;
        }

        String optString() throws FormatException {
            return bool() ? string() : null;
        }

        /** Color: 0 = ninguno, 1 = ARGB, 2 = rol de Material 3. */
        static void checkPaint(int kind) throws FormatException {
            if (kind > 2) {
                throw new FormatException("color");
            }
        }

        int role() throws FormatException {
            int r = u8();
            if (r > 7) {
                throw new FormatException("rol de color");
            }
            return r;
        }

        Props props() throws FormatException {
            Props p = new Props();
            int n = u8();
            for (int i = 0; i < n; i++) {
                int tag = u8();
                switch (tag) {
                    case Props.TEXT -> p.text = string();
                    case Props.STYLE -> p.style = u8();
                    case Props.COLOR -> {
                        int k = u8();
                        p.color = k == 1 ? Integer.valueOf(i32()) : null;
                        p.colorRole = k == 2 ? role() : -1;
                        checkPaint(k);
                    }
                    case Props.BACKGROUND -> {
                        int k = u8();
                        p.background = k == 1 ? Integer.valueOf(i32()) : null;
                        p.backgroundRole = k == 2 ? role() : -1;
                        checkPaint(k);
                    }
                    case Props.CORNER_RADIUS -> p.cornerRadius = Float.intBitsToFloat(i32());
                    case Props.MAX_LINES -> p.maxLines = u16();
                    case Props.ENABLED -> p.enabled = bool();
                    case Props.CHECKED -> p.checked = bool();
                    case Props.CLICKABLE -> p.clickable = bool();
                    case Props.DESCRIPTION -> p.description = optString();
                    case Props.HEADING -> p.heading = bool();
                    case Props.LIVE_REGION -> p.liveRegion = bool();
                    case Props.TEST_TAG -> p.testTag = optString();
                    case Props.SELECTABLE_GROUP -> p.selectableGroup = bool();
                    case Props.HINT -> p.hint = optString();
                    case Props.IME_HANDLER -> p.imeHandler = bool();
                    case Props.BUTTON_STYLE -> {
                        p.buttonStyle = u8();
                        if (p.buttonStyle > Props.BUTTON_TEXT) {
                            throw new FormatException("estilo de botón");
                        }
                    }
                    case Props.PANE_TITLE -> {
                        p.paneTitleKind = u8();
                        switch (p.paneTitleKind) {
                            case Props.PANE_NONE, Props.PANE_DIALOG -> p.paneTitle = null;
                            case Props.PANE_TEXT -> p.paneTitle = string();
                            default -> throw new FormatException("título de panel");
                        }
                    }
                    case Props.IMAGE -> p.image = optString();
                    case Props.LONG_CLICKABLE -> p.longClickable = bool();
                    case Props.LONG_CLICK_LABEL -> p.longClickLabel = optString();
                    case Props.MONOSPACE -> p.monospace = bool();
                    case Props.KEYBOARD -> {
                        p.keyboard = i32();
                        if ((p.keyboard >>> 11) != 0 || Keyboard.type(p.keyboard) < 1 || Keyboard.type(p.keyboard) > 9) {
                            throw new FormatException("teclado " + p.keyboard);
                        }
                    }
                    default -> throw new FormatException("propiedad " + tag);
                }
                p.set(tag);
            }
            return p;
        }
    }
}
