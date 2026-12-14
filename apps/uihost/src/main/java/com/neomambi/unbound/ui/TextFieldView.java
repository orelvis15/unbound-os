package com.neomambi.unbound.ui;

import android.annotation.SuppressLint;
import android.content.Context;
import android.content.res.ColorStateList;
import android.graphics.drawable.Drawable;
import android.graphics.drawable.GradientDrawable;
import android.graphics.drawable.StateListDrawable;
import android.os.Build;
import android.text.Editable;
import android.text.InputType;
import android.text.Spannable;
import android.text.Spanned;
import android.text.TextWatcher;
import android.view.Gravity;
import android.view.KeyEvent;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputConnection;
import android.widget.EditText;
import java.nio.ByteBuffer;
import java.nio.CharBuffer;
import java.nio.charset.CharacterCodingException;
import java.nio.charset.CharsetEncoder;
import java.nio.charset.CodingErrorAction;
import java.nio.charset.StandardCharsets;

/**
 * Campo de texto controlado con el aspecto de {@code OutlinedTextField} de
 * material3 1.4.0 ({@code OutlinedTextFieldTokens}, {@code TextFieldDefaults}):
 * 56 × 280 dp como mínimo, 16 dp de relleno, esquinas de 4 dp, borde de 1 dp
 * ({@code Outline}) y de 2 dp con foco ({@code Primary}), texto
 * {@code bodyLarge} y cursor de 2 dp.
 *
 * <p>El teclado recibe lo mismo que en Compose: {@code inputType} e
 * {@code imeOptions} se calculan como {@code EditorInfo.update} de foundation
 * 1.13.0 y sustituyen a los de {@code TextView}.
 *
 * <p>Lo que se escribe no se registra nunca.
 */
@SuppressLint("ViewConstructor")
final class TextFieldView extends EditText {

    /** Eventos hacia el anfitrión. */
    interface Listener {
        /** Texto nuevo escrito por la persona (no por {@link #setValue}). */
        void textChanged(TextFieldView v, String text);

        /** Tecla de acción; {@code true} si la atendió la app. */
        boolean imeAction(TextFieldView v, int actionId);
    }

    private Theme theme;
    private int keyboard = Commands.Keyboard.DEFAULT;
    private int maxLines;
    private String placeholder;
    private Listener listener;
    /** Cambio de texto hecho por el anfitrión, no por la persona. */
    private boolean applying;
    /** Dentro del aviso de cambio de texto a la app. */
    private boolean dispatching;
    private LineHeightStyleSpan span;

    TextFieldView(Context ctx, Theme theme) {
        super(ctx);
        // Sin restaurar texto propio: el valor es el de la app.
        setSaveEnabled(false);
        setGravity(Gravity.TOP | Gravity.START);
        applyTheme(theme);
        applyKeyboard();
        addTextChangedListener(new TextWatcher() {
            @Override
            public void beforeTextChanged(CharSequence s, int start, int count, int after) {}

            @Override
            public void onTextChanged(CharSequence s, int start, int before, int count) {}

            @Override
            public void afterTextChanged(Editable s) {
                restyleText(s);
                if (!applying && listener != null) {
                    dispatching = true;
                    try {
                        listener.textChanged(TextFieldView.this, s.toString());
                    } finally {
                        dispatching = false;
                    }
                }
            }
        });
        setOnEditorActionListener((v, actionId, event) -> {
            if (actionId == EditorInfo.IME_NULL && event != null) {
                // Intro de un teclado físico (TextFieldKeyInput, KeyCommand.NEW_LINE):
                // en varias líneas es un salto de línea, que inserta TextView;
                // en una línea, Compose ejecuta la acción configurada.
                if (!Commands.Keyboard.singleLine(keyboard)) {
                    return false;
                }
                if (event.getAction() != KeyEvent.ACTION_DOWN) {
                    return true;
                }
                actionId = editorAction(Commands.Keyboard.imeAction(keyboard), true);
            }
            return listener != null && listener.imeAction(this, actionId);
        });
    }

    /**
     * Lo que publica Compose 1.13 para un campo (AndroidComposeViewAccessibility
     * DelegateCompat): clase EditText, el texto editable y las acciones de
     * edición, sin tipo de entrada ni marca de varias líneas, que TextView sí
     * pondría. La pista se queda: TalkBack la anuncia igual que el texto del
     * placeholder que Compose deja en un nodo hijo.
     */
    @Override
    public void onInitializeAccessibilityNodeInfo(android.view.accessibility.AccessibilityNodeInfo info) {
        super.onInitializeAccessibilityNodeInfo(info);
        info.setMultiLine(false);
        info.setInputType(InputType.TYPE_NULL);
        // Compose publica onImeAction siempre que el campo está habilitado;
        // TextView, solo con el foco.
        if (Build.VERSION.SDK_INT >= 30 && isEnabled()) {
            info.addAction(android.view.accessibility.AccessibilityNodeInfo.AccessibilityAction.ACTION_IME_ENTER);
        }
    }

    /**
     * ACTION_IME_ENTER como Compose (CoreTextField: onImeAction): la acción
     * configurada, con o sin foco, por el mismo camino que la tecla del
     * teclado (el manejador de la app o, si no lo hay, la acción por defecto).
     */
    @Override
    public boolean performAccessibilityAction(int action, android.os.Bundle args) {
        if (Build.VERSION.SDK_INT >= 30 && isEnabled()
                && action == android.view.accessibility.AccessibilityNodeInfo.AccessibilityAction.ACTION_IME_ENTER.getId()) {
            onEditorAction(editorAction(Commands.Keyboard.imeAction(keyboard), Commands.Keyboard.singleLine(keyboard)));
            return true;
        }
        return super.performAccessibilityAction(action, args);
    }

    /**
     * Compose (BasicTextField: TextFieldValue) no mueve la selección al ganar
     * el foco; TextView la lleva al final (ArrowKeyMovementMethod.onTakeFocus).
     * Al pulsar, el toque coloca después el cursor donde cae, en los dos.
     */
    @Override
    protected void onFocusChanged(boolean focused, int direction, android.graphics.Rect previous) {
        int start = getSelectionStart();
        int end = getSelectionEnd();
        super.onFocusChanged(focused, direction, previous);
        if (focused && start >= 0 && end >= 0 && (getSelectionStart() != start || getSelectionEnd() != end)) {
            setSelection(start, end);
        }
    }

    void setListener(Listener l) {
        listener = l;
    }

    boolean isDispatching() {
        return dispatching;
    }

    /**
     * Pone el valor de la app. Como {@code TextFieldValue.copy(text = value)}
     * de {@code BasicTextField(String)}: la selección se conserva recortada al
     * texto nuevo, y el teclado vuelve a empezar sobre él.
     */
    void setValue(String value) {
        if (getText().toString().equals(value)) {
            return;
        }
        int start = Math.min(getSelectionStart(), value.length());
        int end = Math.min(getSelectionEnd(), value.length());
        applying = true;
        try {
            setText(value);
            if (start >= 0 && end >= 0) {
                setSelection(start, end);
            }
        } finally {
            applying = false;
        }
    }

    void applyTheme(Theme t) {
        theme = t;
        t.text(this, Theme.BODY);
        setTextColor(new ColorStateList(
                new int[][] {{-android.R.attr.state_enabled}, {}},
                new int[] {Theme.withAlpha(t.onSurface, 0.38f), t.onSurface}));
        setHintTextColor(new ColorStateList(
                new int[][] {{-android.R.attr.state_enabled}, {}},
                new int[] {Theme.withAlpha(t.onSurface, 0.38f), t.onSurfaceVariant}));
        setHighlightColor(Theme.withAlpha(t.primary, 0.4f));
        if (Build.VERSION.SDK_INT >= 29) {
            GradientDrawable cursor = new GradientDrawable();
            cursor.setColor(t.primary);
            cursor.setSize(t.dp(2), 0);
            setTextCursorDrawable(cursor);
            tint(getTextSelectHandle(), t.primary);
            tint(getTextSelectHandleLeft(), t.primary);
            tint(getTextSelectHandleRight(), t.primary);
        }
        setBackground(border(t));
        int pad = t.dp(16);
        setPaddingRelative(pad, pad, pad, pad);
        setMinWidth(t.dp(280));
        // defaultMinSize(56 dp) y, por dentro, una línea de bodyLarge.
        setMinHeight(Math.max(t.dp(56), 2 * pad + (int) Math.ceil(t.lineHeightPx(Theme.BODY))));
        setHint(placeholder == null ? null : t.styled(this, placeholder, Theme.BODY));
        restyleText(getText());
    }

    private static void tint(Drawable d, int color) {
        if (d != null) {
            d.mutate().setTint(color);
        }
    }

    /** Borde de {@code OutlinedTextFieldDefaults}: con foco, sin foco y deshabilitado. */
    private static Drawable border(Theme t) {
        StateListDrawable s = new StateListDrawable();
        s.addState(new int[] {-android.R.attr.state_enabled},
                outline(t, 1, Theme.withAlpha(t.onSurface, 0.12f)));
        s.addState(new int[] {android.R.attr.state_focused}, outline(t, 2, t.primary));
        s.addState(new int[] {}, outline(t, 1, t.outline));
        return s;
    }

    private static GradientDrawable outline(Theme t, float widthDp, int color) {
        GradientDrawable d = new GradientDrawable();
        d.setColor(0);
        d.setCornerRadius(t.dp(4));
        d.setStroke(t.dp(widthDp), color);
        return d;
    }

    /** Interlineado de {@code bodyLarge} sobre todo el texto, con un span nuevo. */
    private void restyleText(Editable s) {
        if (s == null || theme == null) {
            return;
        }
        if (span != null) {
            s.removeSpan(span);
        }
        span = LineHeightStyleSpan.editable(theme.lineHeightPx(Theme.BODY));
        s.setSpan(span, 0, s.length(), Spanned.SPAN_INCLUSIVE_INCLUSIVE);
    }

    void setPlaceholder(String text) {
        placeholder = text;
        setHint(text == null ? null : theme.styled(this, text, Theme.BODY));
    }

    void setKeyboard(int k) {
        keyboard = k;
        applyKeyboard();
    }

    int keyboard() {
        return keyboard;
    }

    /** {@code maxLines} del campo (0: sin límite); una línea si así lo pide el teclado. */
    void setMaxLinesValue(int n) {
        maxLines = n;
        applyKeyboard();
    }

    private void applyKeyboard() {
        boolean single = Commands.Keyboard.singleLine(keyboard);
        // setInputType decide además si el TextView es de una línea.
        setInputType(inputType(keyboard));
        setImeOptions(imeOptions(keyboard));
        setHorizontallyScrolling(single);
        setMaxLines(single ? 1 : maxLines > 0 ? maxLines : Integer.MAX_VALUE);
    }

    @Override
    public InputConnection onCreateInputConnection(EditorInfo out) {
        InputConnection ic = super.onCreateInputConnection(out);
        // Lo que pone Compose, sin las banderas de navegación ni la pista que
        // añade TextView.
        out.inputType = inputType(keyboard);
        out.imeOptions = imeOptions(keyboard);
        out.hintText = null;
        return ic;
    }

    /** {@code ImeAction} de unbound-ui al código de {@link EditorInfo}. */
    static int editorAction(int imeAction, boolean singleLine) {
        return switch (imeAction) {
            case 0 -> EditorInfo.IME_ACTION_NONE;
            case 2 -> EditorInfo.IME_ACTION_GO;
            case 3 -> EditorInfo.IME_ACTION_SEARCH;
            case 4 -> EditorInfo.IME_ACTION_SEND;
            case 5 -> EditorInfo.IME_ACTION_PREVIOUS;
            case 6 -> EditorInfo.IME_ACTION_NEXT;
            case 7 -> EditorInfo.IME_ACTION_DONE;
            // Default: Hecho en una línea, sin especificar en varias.
            default -> singleLine ? EditorInfo.IME_ACTION_DONE : EditorInfo.IME_ACTION_UNSPECIFIED;
        };
    }

    /** Código de {@link EditorInfo} al {@code ImeAction} de unbound-ui (como {@code performEditorAction}). */
    static int imeActionOf(int editorAction) {
        return switch (editorAction) {
            case EditorInfo.IME_ACTION_DONE -> 7;
            case EditorInfo.IME_ACTION_SEND -> 4;
            case EditorInfo.IME_ACTION_SEARCH -> 3;
            case EditorInfo.IME_ACTION_PREVIOUS -> 5;
            case EditorInfo.IME_ACTION_NEXT -> 6;
            case EditorInfo.IME_ACTION_GO -> 2;
            default -> 1;
        };
    }

    /** {@code EditorInfo.update} (foundation 1.13.0): {@code imeOptions}. */
    static int imeOptions(int k) {
        int action = Commands.Keyboard.imeAction(k);
        boolean single = Commands.Keyboard.singleLine(k);
        int o = editorAction(action, single);
        int type = Commands.Keyboard.type(k);
        if (type == 2) {
            o |= EditorInfo.IME_FLAG_FORCE_ASCII;
        }
        if (!single && (inputType(k) & InputType.TYPE_MASK_CLASS) == InputType.TYPE_CLASS_TEXT && action == 1) {
            o |= EditorInfo.IME_FLAG_NO_ENTER_ACTION;
        }
        return o | EditorInfo.IME_FLAG_NO_FULLSCREEN;
    }

    /** {@code EditorInfo.update} (foundation 1.13.0): {@code inputType}. */
    static int inputType(int k) {
        int t = switch (Commands.Keyboard.type(k)) {
            case 3 -> InputType.TYPE_CLASS_NUMBER;
            case 4 -> InputType.TYPE_CLASS_PHONE;
            case 5 -> InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_URI;
            case 6 -> InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_EMAIL_ADDRESS;
            case 7 -> InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_PASSWORD;
            case 8 -> InputType.TYPE_CLASS_NUMBER | InputType.TYPE_NUMBER_VARIATION_PASSWORD;
            case 9 -> InputType.TYPE_CLASS_NUMBER | InputType.TYPE_NUMBER_FLAG_DECIMAL;
            // Text y Ascii.
            default -> InputType.TYPE_CLASS_TEXT;
        };
        if ((t & InputType.TYPE_MASK_CLASS) != InputType.TYPE_CLASS_TEXT) {
            return t;
        }
        if (!Commands.Keyboard.singleLine(k)) {
            t |= InputType.TYPE_TEXT_FLAG_MULTI_LINE;
        }
        t |= switch (Commands.Keyboard.capitalization(k)) {
            case 1 -> InputType.TYPE_TEXT_FLAG_CAP_CHARACTERS;
            case 2 -> InputType.TYPE_TEXT_FLAG_CAP_WORDS;
            case 3 -> InputType.TYPE_TEXT_FLAG_CAP_SENTENCES;
            default -> 0;
        };
        if (Commands.Keyboard.autoCorrect(k)) {
            t |= InputType.TYPE_TEXT_FLAG_AUTO_CORRECT;
        }
        return t;
    }

    /**
     * UTF-16 a UTF-8 para Rust. Un sustituto suelto (que un teclado puede
     * dejar a medias) pasa como U+FFFD, no como «?» de {@code getBytes}.
     */
    static byte[] utf8(CharSequence s) {
        CharsetEncoder enc = StandardCharsets.UTF_8.newEncoder()
                .onMalformedInput(CodingErrorAction.REPLACE)
                .onUnmappableCharacter(CodingErrorAction.REPLACE)
                .replaceWith(new byte[] {(byte) 0xEF, (byte) 0xBF, (byte) 0xBD});
        try {
            ByteBuffer b = enc.encode(CharBuffer.wrap(s));
            byte[] out = new byte[b.remaining()];
            b.get(out);
            return out;
        } catch (CharacterCodingException e) {
            throw new IllegalStateException(e);
        }
    }

    /** Texto con el span de interlineado ya puesto (para pruebas). */
    Spannable editable() {
        return getText();
    }
}
