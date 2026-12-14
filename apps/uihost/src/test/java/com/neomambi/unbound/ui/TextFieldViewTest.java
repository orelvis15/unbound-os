package com.neomambi.unbound.ui;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;

import android.text.InputType;
import android.view.inputmethod.EditorInfo;
import java.nio.charset.StandardCharsets;
import org.junit.Test;

/**
 * {@code inputType} e {@code imeOptions} como {@code EditorInfo.update} de
 * foundation 1.13.0 (EditorInfo.android.kt), caso por caso.
 */
public class TextFieldViewTest {

    /** {@code KeyboardOptions::to_bits} de Rust. */
    private static int k(int cap, boolean autoCorrect, int type, int action, boolean single) {
        return cap | (autoCorrect ? 1 << 2 : 0) | type << 3 | action << 7 | (single ? 1 << 10 : 0);
    }

    @Test
    public void defaultsAreMultiLineTextWithoutEnterAction() {
        int d = Commands.Keyboard.DEFAULT;
        assertEquals(k(0, true, 1, 1, false), d);
        assertEquals(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_MULTI_LINE
                | InputType.TYPE_TEXT_FLAG_AUTO_CORRECT, TextFieldView.inputType(d));
        assertEquals(EditorInfo.IME_ACTION_UNSPECIFIED | EditorInfo.IME_FLAG_NO_ENTER_ACTION
                | EditorInfo.IME_FLAG_NO_FULLSCREEN, TextFieldView.imeOptions(d));
    }

    @Test
    public void singleLineDefaultIsDone() {
        int s = k(0, true, 1, 1, true);
        assertEquals(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_AUTO_CORRECT, TextFieldView.inputType(s));
        assertEquals(EditorInfo.IME_ACTION_DONE | EditorInfo.IME_FLAG_NO_FULLSCREEN, TextFieldView.imeOptions(s));
    }

    @Test
    public void chatComposerSendsWithSentenceCaps() {
        int c = k(3, true, 1, 4, false);
        assertEquals(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_MULTI_LINE
                | InputType.TYPE_TEXT_FLAG_CAP_SENTENCES | InputType.TYPE_TEXT_FLAG_AUTO_CORRECT,
                TextFieldView.inputType(c));
        // Con una acción explícita no se añade IME_FLAG_NO_ENTER_ACTION.
        assertEquals(EditorInfo.IME_ACTION_SEND | EditorInfo.IME_FLAG_NO_FULLSCREEN, TextFieldView.imeOptions(c));
    }

    @Test
    public void asciiForcesAsciiAndCapsApplyOnlyToText() {
        assertEquals(EditorInfo.IME_ACTION_GO | EditorInfo.IME_FLAG_FORCE_ASCII | EditorInfo.IME_FLAG_NO_FULLSCREEN,
                TextFieldView.imeOptions(k(1, false, 2, 2, true)));
        assertEquals(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_CAP_CHARACTERS,
                TextFieldView.inputType(k(1, false, 2, 2, true)));
        // Números: ni varias líneas, ni mayúsculas, ni autocorrección, ni
        // IME_FLAG_NO_ENTER_ACTION aunque el campo sea de varias líneas.
        assertEquals(InputType.TYPE_CLASS_NUMBER, TextFieldView.inputType(k(3, true, 3, 1, false)));
        assertEquals(EditorInfo.IME_ACTION_UNSPECIFIED | EditorInfo.IME_FLAG_NO_FULLSCREEN,
                TextFieldView.imeOptions(k(3, true, 3, 1, false)));
        assertEquals(InputType.TYPE_CLASS_NUMBER | InputType.TYPE_NUMBER_FLAG_DECIMAL,
                TextFieldView.inputType(k(0, true, 9, 7, true)));
        assertEquals(InputType.TYPE_CLASS_NUMBER | InputType.TYPE_NUMBER_VARIATION_PASSWORD,
                TextFieldView.inputType(k(0, true, 8, 7, true)));
        assertEquals(InputType.TYPE_CLASS_PHONE, TextFieldView.inputType(k(0, true, 4, 7, true)));
    }

    @Test
    public void textVariations() {
        assertEquals(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_URI,
                TextFieldView.inputType(k(0, false, 5, 1, true)));
        assertEquals(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_EMAIL_ADDRESS
                | InputType.TYPE_TEXT_FLAG_CAP_WORDS, TextFieldView.inputType(k(2, false, 6, 1, true)));
        assertEquals(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_PASSWORD
                | InputType.TYPE_TEXT_FLAG_AUTO_CORRECT, TextFieldView.inputType(k(0, true, 7, 1, true)));
    }

    @Test
    public void editorActionsMapBothWays() {
        for (int a = 2; a <= 7; a++) {
            assertEquals(a, TextFieldView.imeActionOf(TextFieldView.editorAction(a, false)));
        }
        assertEquals(EditorInfo.IME_ACTION_NONE, TextFieldView.editorAction(0, true));
        // Sin especificar (y cualquier otro código) es Default.
        assertEquals(1, TextFieldView.imeActionOf(EditorInfo.IME_ACTION_UNSPECIFIED));
        assertEquals(1, TextFieldView.imeActionOf(EditorInfo.IME_ACTION_NONE));
        assertEquals(1, TextFieldView.imeActionOf(99));
    }

    @Test
    public void utf8KeepsScriptsAndReplacesLoneSurrogates() {
        String s = "¿Qué? 👩‍👩‍👧 مرحبا";
        assertArrayEquals(s.getBytes(StandardCharsets.UTF_8), TextFieldView.utf8(s));
        assertArrayEquals(new byte[] {'a', (byte) 0xEF, (byte) 0xBF, (byte) 0xBD, 'b'},
                TextFieldView.utf8("a\uD83Db"));
        assertArrayEquals(new byte[] {(byte) 0xEF, (byte) 0xBF, (byte) 0xBD}, TextFieldView.utf8("\uDC69"));
        assertArrayEquals(new byte[0], TextFieldView.utf8(""));
    }
}
