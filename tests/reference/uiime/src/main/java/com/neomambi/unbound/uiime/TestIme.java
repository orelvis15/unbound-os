package com.neomambi.unbound.uiime;

import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.graphics.Color;
import android.inputmethodservice.InputMethodService;
import android.os.Build;
import android.os.SystemClock;
import android.util.Base64;
import android.util.Log;
import android.view.KeyEvent;
import android.view.View;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.ExtractedText;
import android.view.inputmethod.ExtractedTextRequest;
import android.view.inputmethod.InputConnection;

import java.nio.charset.StandardCharsets;

/**
 * Teclado de pruebas manejado por difusiones:
 *
 * <pre>
 * am broadcast -a com.neomambi.unbound.uiime.CMD -p com.neomambi.unbound.uiime \
 *     --es op compose --es b64 &lt;texto en base64&gt; --ei pos 1
 * </pre>
 *
 * Cada orden llama a la {@link InputConnection} del campo enfocado como lo
 * haría un teclado, y la respuesta (datos del resultado de la difusión, JSON
 * en base64) lleva el estado del editor tras la orden: texto, selección y la
 * última composición que el editor informó con {@code onUpdateSelection}.
 * El texto escrito no se registra en logcat.
 */
public final class TestIme extends InputMethodService {

    static final String ACTION = "com.neomambi.unbound.uiime.CMD";
    private static final String TAG = "UnboundIme";

    private BroadcastReceiver receiver;
    private EditorInfo editor;
    private boolean inputStarted;
    private boolean viewStarted;
    private int selStart = -1;
    private int selEnd = -1;
    private int candStart = -1;
    private int candEnd = -1;
    private int selectionUpdates;
    /** Llamadas a onStartInput y, de ellas, reinicios (el editor empezó de nuevo). */
    private int starts;
    private int restarts;

    @Override
    public void onCreate() {
        super.onCreate();
        receiver = new BroadcastReceiver() {
            @Override
            public void onReceive(Context context, Intent intent) {
                String result;
                try {
                    result = handle(intent);
                } catch (RuntimeException e) {
                    result = "{\"error\":" + quote(e.toString()) + "}";
                }
                setResultData(Base64.encodeToString(result.getBytes(StandardCharsets.UTF_8), Base64.NO_WRAP));
            }
        };
        IntentFilter f = new IntentFilter(ACTION);
        if (Build.VERSION.SDK_INT >= 33) {
            registerReceiver(receiver, f, Context.RECEIVER_EXPORTED);
        } else {
            registerReceiver(receiver, f);
        }
    }

    @Override
    public void onDestroy() {
        unregisterReceiver(receiver);
        super.onDestroy();
    }

    /** Un teclado de 260 dp que ocupa el fondo de la pantalla, como uno real. */
    @Override
    public View onCreateInputView() {
        // Alto fijo, como un teclado real (Gboard ronda los 260 dp): una View
        // sin más se mide AT_MOST a toda la pantalla y taparía la app entera.
        int height = Math.round(260 * getResources().getDisplayMetrics().density);
        View v = new View(this) {
            @Override
            protected void onMeasure(int widthSpec, int heightSpec) {
                setMeasuredDimension(getDefaultSize(0, widthSpec), resolveSize(height, heightSpec));
            }
        };
        v.setBackgroundColor(Color.rgb(0x33, 0x33, 0x33));
        return v;
    }

    @Override
    public boolean onEvaluateFullscreenMode() {
        return false;
    }

    @Override
    public void onStartInput(EditorInfo attribute, boolean restarting) {
        super.onStartInput(attribute, restarting);
        editor = attribute;
        inputStarted = true;
        starts++;
        if (restarting) {
            restarts++;
        }
        selStart = attribute.initialSelStart;
        selEnd = attribute.initialSelEnd;
        candStart = -1;
        candEnd = -1;
        Log.i(TAG, "start restarting=" + restarting + " inputType=0x" + Integer.toHexString(attribute.inputType));
    }

    @Override
    public void onStartInputView(EditorInfo info, boolean restarting) {
        super.onStartInputView(info, restarting);
        viewStarted = true;
    }

    @Override
    public void onFinishInputView(boolean finishingInput) {
        viewStarted = false;
        super.onFinishInputView(finishingInput);
    }

    @Override
    public void onFinishInput() {
        inputStarted = false;
        super.onFinishInput();
    }

    @Override
    public void onUpdateSelection(int oldSelStart, int oldSelEnd, int newSelStart, int newSelEnd,
            int candidatesStart, int candidatesEnd) {
        super.onUpdateSelection(oldSelStart, oldSelEnd, newSelStart, newSelEnd, candidatesStart, candidatesEnd);
        selStart = newSelStart;
        selEnd = newSelEnd;
        candStart = candidatesStart;
        candEnd = candidatesEnd;
        selectionUpdates++;
    }

    private String handle(Intent in) {
        String op = in.getStringExtra("op");
        if (op == null) {
            op = "state";
        }
        InputConnection ic = getCurrentInputConnection();
        boolean ok = true;
        if (!"state".equals(op) && !"hide".equals(op)) {
            if (ic == null) {
                return state(null, false, op);
            }
        }
        switch (op) {
            case "commit" -> ok = ic.commitText(text(in), in.getIntExtra("pos", 1));
            case "compose" -> ok = ic.setComposingText(text(in), in.getIntExtra("pos", 1));
            case "region" -> ok = ic.setComposingRegion(in.getIntExtra("start", 0), in.getIntExtra("end", 0));
            case "finish" -> ok = ic.finishComposingText();
            case "delete" -> ok = ic.deleteSurroundingText(in.getIntExtra("before", 0), in.getIntExtra("after", 0));
            case "deleteCp" -> ok = ic.deleteSurroundingTextInCodePoints(in.getIntExtra("before", 0),
                    in.getIntExtra("after", 0));
            case "select" -> ok = ic.setSelection(in.getIntExtra("start", 0), in.getIntExtra("end", 0));
            case "key" -> {
                int code = in.getIntExtra("code", KeyEvent.KEYCODE_DEL);
                int meta = in.getIntExtra("meta", 0);
                long t = SystemClock.uptimeMillis();
                ok = ic.sendKeyEvent(new KeyEvent(t, t, KeyEvent.ACTION_DOWN, code, 0, meta))
                        & ic.sendKeyEvent(new KeyEvent(t, t, KeyEvent.ACTION_UP, code, 0, meta));
            }
            case "action" -> {
                int id = in.getIntExtra("id", -1);
                if (id < 0) {
                    id = editor == null ? EditorInfo.IME_ACTION_UNSPECIFIED
                            : editor.imeOptions & EditorInfo.IME_MASK_ACTION;
                }
                ok = ic.performEditorAction(id);
            }
            case "hide" -> requestHideSelf(0);
            case "state" -> { }
            default -> throw new IllegalArgumentException("orden desconocida: " + op);
        }
        return state(ic, ok, op);
    }

    private static String text(Intent in) {
        String b64 = in.getStringExtra("b64");
        return b64 == null ? "" : new String(Base64.decode(b64, Base64.DEFAULT), StandardCharsets.UTF_8);
    }

    /** Estado del editor según la InputConnection y según onUpdateSelection. */
    private String state(InputConnection ic, boolean ok, String op) {
        StringBuilder sb = new StringBuilder("{");
        sb.append("\"op\":").append(quote(op));
        sb.append(",\"ok\":").append(ok);
        sb.append(",\"started\":").append(inputStarted);
        sb.append(",\"shown\":").append(viewStarted && isInputViewShown());
        if (editor != null) {
            sb.append(",\"inputType\":").append(editor.inputType);
            sb.append(",\"imeOptions\":").append(editor.imeOptions);
            sb.append(",\"package\":").append(quote(editor.packageName));
            sb.append(",\"hint\":").append(quote(editor.hintText == null ? null : editor.hintText.toString()));
            sb.append(",\"initialSel\":[").append(editor.initialSelStart).append(',')
                    .append(editor.initialSelEnd).append(']');
        }
        sb.append(",\"sel\":[").append(selStart).append(',').append(selEnd).append(']');
        sb.append(",\"composing\":[").append(candStart).append(',').append(candEnd).append(']');
        sb.append(",\"updates\":").append(selectionUpdates);
        sb.append(",\"starts\":").append(starts);
        sb.append(",\"restarts\":").append(restarts);
        if (ic != null) {
            ExtractedText et = ic.getExtractedText(new ExtractedTextRequest(), 0);
            if (et != null && et.text != null) {
                sb.append(",\"text\":").append(quote(et.text.toString()));
                sb.append(",\"extractedSel\":[").append(et.startOffset + et.selectionStart).append(',')
                        .append(et.startOffset + et.selectionEnd).append(']');
            }
        }
        return sb.append('}').toString();
    }

    private static String quote(String s) {
        if (s == null) {
            return "null";
        }
        StringBuilder b = new StringBuilder("\"");
        for (int i = 0; i < s.length(); i++) {
            char c = s.charAt(i);
            switch (c) {
                case '"' -> b.append("\\\"");
                case '\\' -> b.append("\\\\");
                case '\n' -> b.append("\\n");
                case '\r' -> b.append("\\r");
                case '\t' -> b.append("\\t");
                default -> {
                    if (c < 0x20) {
                        b.append(String.format("\\u%04x", (int) c));
                    } else {
                        b.append(c);
                    }
                }
            }
        }
        return b.append('"').toString();
    }
}
