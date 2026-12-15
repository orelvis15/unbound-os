package com.neomambi.unbound.uidriver;

import android.accessibilityservice.AccessibilityServiceInfo;
import android.app.Activity;
import android.app.Instrumentation;
import android.app.UiAutomation;
import android.content.Context;
import android.graphics.Rect;
import android.os.Build;
import android.os.Bundle;
import android.view.accessibility.AccessibilityNodeInfo;
import java.util.ArrayList;
import java.util.List;

/**
 * Órdenes ({@code -e cmd ...}):
 *
 * <ul>
 *   <li>{@code dump}: árbol de accesibilidad de la ventana activa, un objeto JSON
 *       por nodo y por línea (clase, texto, descripción, id, estado, encabezado,
 *       región activa, límites).
 *   <li>{@code click -e res <id>}: {@code ACTION_CLICK} sobre el nodo con ese id
 *       (lo que hace TalkBack al tocar dos veces).
 *   <li>{@code windows}: ventanas de aplicación en pantalla, de arriba abajo
 *       (tipo, capa, foco, título del panel y límites), una por línea.
 *   <li>{@code events -e ms <n>}: escucha durante n milisegundos los eventos de
 *       accesibilidad que recibiría TalkBack y los devuelve, uno por línea (tipo,
 *       tipos de cambio de contenido, id, texto y región viva del origen). Se
 *       escribe {@code listening} en el registro al empezar a escuchar.
 * </ul>
 */
public final class Driver extends Instrumentation {

    private Bundle args;

    @Override
    public void onCreate(Bundle arguments) {
        args = arguments;
        start();
    }

    @Override
    public void onStart() {
        Bundle out = new Bundle();
        int code = Activity.RESULT_OK;
        try {
            // Sin suspender los servicios de accesibilidad activos (el lector de
            // pruebas o TalkBack): UiAutomation los desactiva por defecto y
            // Compose dejaría de emitir eventos semánticos.
            UiAutomation ua = getUiAutomation(UiAutomation.FLAG_DONT_SUPPRESS_ACCESSIBILITY_SERVICES);
            String cmd = args.getString("cmd", "dump");
            if (cmd.equals("leak")) {
                // R-05: enlaza el control del túnel o el servicio de la malla
                // (target=mesh; este driver va firmado como Unbound) y pasa el
                // binder a la app intrusa, como una filtración. Mantiene el
                // enlace unos segundos para que lo use.
                boolean mesh = "mesh".equals(args.getString("target", "tunnel"));
                Context c = getContext();
                java.util.concurrent.atomic.AtomicReference<android.os.IBinder> got =
                        new java.util.concurrent.atomic.AtomicReference<>();
                java.util.concurrent.CountDownLatch connected = new java.util.concurrent.CountDownLatch(1);
                android.content.ServiceConnection conn = new android.content.ServiceConnection() {
                    @Override
                    public void onServiceConnected(android.content.ComponentName n, android.os.IBinder b) {
                        got.set(b);
                        connected.countDown();
                    }

                    @Override
                    public void onServiceDisconnected(android.content.ComponentName n) {}
                };
                android.content.Intent bind = mesh
                        ? new android.content.Intent("com.neomambi.unbound.action.BIND_MESH")
                                .setPackage("com.neomambi.unbound.mesh")
                        : new android.content.Intent("com.neomambi.unbound.action.BIND_TUNNEL")
                                .setPackage("com.neomambi.unbound.tunnel");
                String result;
                try {
                    if (!c.bindService(bind, conn, Context.BIND_AUTO_CREATE)) {
                        result = "not-bound";
                    } else if (!connected.await(8, java.util.concurrent.TimeUnit.SECONDS)) {
                        result = "no-connection";
                    } else {
                        // Con la malla, antes las llamadas del propio driver: misma
                        // firma desde otro paquete, y argumentos fuera de límites.
                        String own = mesh ? ";own:" + meshCalls(got.get()) : "";
                        Bundle extras = new Bundle();
                        extras.putBinder("binder", got.get());
                        c.sendBroadcast(new android.content.Intent("com.neomambi.unbound.ref.intruder.BINDER")
                                .setPackage(args.getString("to", "com.neomambi.unbound.ref.intruder"))
                                .putExtras(extras));
                        Thread.sleep(6000);
                        result = "sent" + own;
                    }
                } catch (InterruptedException e) {
                    Thread.currentThread().interrupt();
                    result = "interrupted";
                } finally {
                    try {
                        c.unbindService(conn);
                    } catch (IllegalArgumentException ignored) {
                        // no llegó a enlazar
                    }
                }
                out.putString("leak", result);
                finish(code, out);
                return;
            }
            if (cmd.equals("badged")) {
                // getUserBadgedLabel de una etiqueta para un perfil: lo que
                // Launcher3 pone como contentDescription (BaseIconCache).
                // -e user N -e b64 etiqueta
                int user = Integer.parseInt(args.getString("user", "-1"));
                String label = new String(android.util.Base64.decode(args.getString("b64", ""), 0),
                        java.nio.charset.StandardCharsets.UTF_8);
                android.os.UserManager um = getContext().getSystemService(android.os.UserManager.class);
                android.os.UserHandle h = null;
                for (android.os.UserHandle u : um.getUserProfiles()) {
                    if (u.hashCode() == user) {
                        h = u;
                    }
                }
                if (h == null) {
                    throw new IllegalArgumentException("no es un perfil de este usuario: " + user);
                }
                CharSequence badged = getContext().getPackageManager().getUserBadgedLabel(label, h);
                out.putString("badged", android.util.Base64.encodeToString(
                        badged.toString().getBytes(java.nio.charset.StandardCharsets.UTF_8), android.util.Base64.NO_WRAP));
                finish(code, out);
                return;
            }
            if (cmd.equals("quiet")) {
                // Pausar o reanudar un perfil de trabajo como el botón de
                // Launcher3 (R-04): con la identidad del shell, que tiene
                // MODIFY_QUIET_MODE. -e user N -e on true|false
                int user = Integer.parseInt(args.getString("user", "-1"));
                boolean on = Boolean.parseBoolean(args.getString("on", "true"));
                ua.adoptShellPermissionIdentity("android.permission.MODIFY_QUIET_MODE");
                try {
                    android.os.UserManager um = getContext().getSystemService(android.os.UserManager.class);
                    // UserHandle.of es API de sistema; hashCode() es el id del usuario.
                    android.os.UserHandle h = null;
                    for (android.os.UserHandle u : um.getUserProfiles()) {
                        if (u.hashCode() == user) {
                            h = u;
                        }
                    }
                    if (h == null) {
                        throw new IllegalArgumentException("no es un perfil de este usuario: " + user);
                    }
                    boolean changed = um.requestQuietModeEnabled(on, h);
                    out.putString("quiet", "changed=" + changed + " now=" + um.isQuietModeEnabled(h));
                } finally {
                    ua.dropShellPermissionIdentity();
                }
                finish(code, out);
                return;
            }
            AccessibilityServiceInfo info = ua.getServiceInfo();
            info.flags |= AccessibilityServiceInfo.FLAG_REPORT_VIEW_IDS
                    | AccessibilityServiceInfo.FLAG_INCLUDE_NOT_IMPORTANT_VIEWS;
            if (cmd.equals("windows")) {
                // Solo para listar ventanas: con este indicador el foco de
                // accesibilidad de otras pruebas (R-01) no se conserva.
                info.flags |= AccessibilityServiceInfo.FLAG_RETRIEVE_INTERACTIVE_WINDOWS;
            }
            ua.setServiceInfo(info);
            try {
                ua.waitForIdle(200, 5000);
            } catch (java.util.concurrent.TimeoutException e) {
                // Una animación continua no debe impedir el volcado.
            }
            AccessibilityNodeInfo root = rootWithRetry(ua);
            switch (cmd) {
                case "dump" -> {
                    List<String> lines = new ArrayList<>();
                    dump(root, 0, lines);
                    out.putString("nodes", String.join("\n", lines));
                }
                case "windows" -> {
                    List<String> lines = new ArrayList<>();
                    for (android.view.accessibility.AccessibilityWindowInfo w : ua.getWindows()) {
                        if (w.getType() != android.view.accessibility.AccessibilityWindowInfo.TYPE_APPLICATION) {
                            continue;
                        }
                        Rect b = new Rect();
                        w.getBoundsInScreen(b);
                        StringBuilder sb = new StringBuilder("{");
                        field(sb, "layer", w.getLayer());
                        field(sb, "focused", w.isFocused());
                        field(sb, "active", w.isActive());
                        field(sb, "title", Build.VERSION.SDK_INT >= 24 ? str(w.getTitle()) : null);
                        sb.append("\"bounds\":[").append(b.left).append(',').append(b.top).append(',')
                                .append(b.right).append(',').append(b.bottom).append("]}");
                        lines.add(sb.toString());
                    }
                    out.putString("windows", String.join("\n", lines));
                }
                case "click" -> {
                    String res = args.getString("res");
                    AccessibilityNodeInfo n = find(root, res);
                    if (n == null) {
                        code = Activity.RESULT_CANCELED;
                        out.putString("error", "no existe " + res);
                    } else {
                        boolean ok = n.performAction(AccessibilityNodeInfo.ACTION_CLICK);
                        out.putString("clicked", Boolean.toString(ok));
                        try {
                            ua.waitForIdle(200, 5000);
                        } catch (java.util.concurrent.TimeoutException e) {
                            // igual que arriba
                        }
                    }
                }
                case "action" -> {
                    // Acción de accesibilidad con nombre, como las de TalkBack.
                    String res = args.getString("res");
                    String name = args.getString("action", "");
                    int id = switch (name) {
                        case "click" -> AccessibilityNodeInfo.ACTION_CLICK;
                        case "longClick" -> AccessibilityNodeInfo.ACTION_LONG_CLICK;
                        case "focus" -> AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS;
                        case "clearFocus" -> AccessibilityNodeInfo.ACTION_CLEAR_ACCESSIBILITY_FOCUS;
                        case "scrollForward" -> AccessibilityNodeInfo.ACTION_SCROLL_FORWARD;
                        case "scrollBackward" -> AccessibilityNodeInfo.ACTION_SCROLL_BACKWARD;
                        case "setText" -> AccessibilityNodeInfo.ACTION_SET_TEXT;
                        case "imeEnter" -> Build.VERSION.SDK_INT >= 30
                                ? AccessibilityNodeInfo.AccessibilityAction.ACTION_IME_ENTER.getId() : 0;
                        default -> 0;
                    };
                    AccessibilityNodeInfo n = find(root, res);
                    if (n == null || id == 0) {
                        code = Activity.RESULT_CANCELED;
                        out.putString("error", n == null ? "no existe " + res : "acción desconocida " + name);
                    } else {
                        Bundle actionArgs = null;
                        if (id == AccessibilityNodeInfo.ACTION_SET_TEXT) {
                            // Texto en base64 para que sobreviva a la línea de órdenes.
                            actionArgs = new Bundle();
                            actionArgs.putCharSequence(AccessibilityNodeInfo.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE,
                                    new String(android.util.Base64.decode(args.getString("b64", ""),
                                            android.util.Base64.DEFAULT), java.nio.charset.StandardCharsets.UTF_8));
                        }
                        boolean ok = actionArgs == null ? n.performAction(id) : n.performAction(id, actionArgs);
                        out.putString("done", Boolean.toString(ok));
                        try {
                            ua.waitForIdle(200, 5000);
                        } catch (java.util.concurrent.TimeoutException e) {
                            // igual que arriba
                        }
                    }
                }
                case "events" -> {
                    long ms = Long.parseLong(args.getString("ms", "5000"));
                    List<String> lines = java.util.Collections.synchronizedList(new ArrayList<>());
                    ua.setOnAccessibilityEventListener(e -> lines.add(event(e)));
                    android.util.Log.i("UnboundDriver", "listening");
                    try {
                        Thread.sleep(ms);
                    } catch (InterruptedException e) {
                        Thread.currentThread().interrupt();
                    }
                    ua.setOnAccessibilityEventListener(null);
                    synchronized (lines) {
                        out.putString("events", String.join("\n", lines));
                    }
                }
                default -> {
                    code = Activity.RESULT_CANCELED;
                    out.putString("error", "orden desconocida " + cmd);
                }
            }
        } catch (RuntimeException e) {
            code = Activity.RESULT_CANCELED;
            out.putString("error", e.toString());
        }
        finish(code, out);
    }

    private static String event(android.view.accessibility.AccessibilityEvent e) {
        AccessibilityNodeInfo src = e.getSource();
        StringBuilder sb = new StringBuilder("{");
        field(sb, "t", android.os.SystemClock.uptimeMillis());
        field(sb, "type", e.getEventType());
        field(sb, "changes", e.getContentChangeTypes());
        field(sb, "pkg", str(e.getPackageName()));
        field(sb, "res", src == null ? null : src.getViewIdResourceName());
        field(sb, "live", src == null ? 0 : src.getLiveRegion());
        field(sb, "srcText", src == null ? null : str(src.getText()));
        field(sb, "text", String.valueOf(e.getText()));
        sb.setLength(sb.length() - 1);
        sb.append('}');
        return sb.toString();
    }

    private static AccessibilityNodeInfo rootWithRetry(UiAutomation ua) {
        for (int i = 0; i < 50; i++) {
            AccessibilityNodeInfo r = ua.getRootInActiveWindow();
            if (r != null) {
                return r;
            }
            try {
                Thread.sleep(100);
            } catch (InterruptedException e) {
                Thread.currentThread().interrupt();
                break;
            }
        }
        throw new IllegalStateException("sin ventana activa");
    }

    private static AccessibilityNodeInfo find(AccessibilityNodeInfo n, String res) {
        if (n == null) {
            return null;
        }
        String id = n.getViewIdResourceName();
        if (id != null && (id.equals(res) || id.endsWith(":id/" + res))) {
            return n;
        }
        for (int i = 0; i < n.getChildCount(); i++) {
            AccessibilityNodeInfo r = find(n.getChild(i), res);
            if (r != null) {
                return r;
            }
        }
        return null;
    }

    private static void dump(AccessibilityNodeInfo n, int depth, List<String> out) {
        if (n == null) {
            return;
        }
        Rect b = new Rect();
        n.getBoundsInScreen(b);
        StringBuilder sb = new StringBuilder("{");
        field(sb, "depth", depth);
        field(sb, "class", str(n.getClassName()));
        field(sb, "text", str(n.getText()));
        field(sb, "desc", str(n.getContentDescription()));
        field(sb, "res", n.getViewIdResourceName());
        field(sb, "clickable", n.isClickable());
        field(sb, "enabled", n.isEnabled());
        field(sb, "checkable", n.isCheckable());
        field(sb, "checked", n.isChecked());
        field(sb, "focusable", n.isFocusable());
        field(sb, "visible", n.isVisibleToUser());
        field(sb, "heading", Build.VERSION.SDK_INT >= 28 && n.isHeading());
        field(sb, "live", n.getLiveRegion());
        if (Build.VERSION.SDK_INT >= 28 && n.getPaneTitle() != null) {
            field(sb, "paneTitle", str(n.getPaneTitle()));
        }
        AccessibilityNodeInfo.CollectionInfo ci = n.getCollectionInfo();
        if (ci != null) {
            field(sb, "coll", ci.getRowCount() + "x" + ci.getColumnCount() + " mode " + ci.getSelectionMode());
        }
        AccessibilityNodeInfo.CollectionItemInfo ii = n.getCollectionItemInfo();
        if (ii != null) {
            field(sb, "item", ii.getRowIndex() + "," + ii.getColumnIndex() + (ii.isSelected() ? " selected" : ""));
        }
        boolean click = false;
        boolean longClick = false;
        String longClickLabel = null;
        boolean forward = false;
        boolean backward = false;
        boolean setText = false;
        boolean setSelection = false;
        boolean imeEnter = false;
        for (AccessibilityNodeInfo.AccessibilityAction a : n.getActionList()) {
            int id = a.getId();
            if (id == AccessibilityNodeInfo.ACTION_CLICK) {
                click = true;
            } else if (id == AccessibilityNodeInfo.ACTION_LONG_CLICK) {
                // Lo que TalkBack dice tras «toca dos veces y mantén para…».
                longClick = true;
                longClickLabel = str(a.getLabel());
            } else if (id == AccessibilityNodeInfo.ACTION_SCROLL_FORWARD) {
                forward = true;
            } else if (id == AccessibilityNodeInfo.ACTION_SCROLL_BACKWARD) {
                backward = true;
            } else if (id == AccessibilityNodeInfo.ACTION_SET_TEXT) {
                setText = true;
            } else if (id == AccessibilityNodeInfo.ACTION_SET_SELECTION) {
                setSelection = true;
            } else if (Build.VERSION.SDK_INT >= 30
                    && id == AccessibilityNodeInfo.AccessibilityAction.ACTION_IME_ENTER.getId()) {
                imeEnter = true;
            }
        }
        if (n.isEditable()) {
            // Lo propio de un campo de texto, como lo lee TalkBack.
            field(sb, "editable", true);
            field(sb, "hint", Build.VERSION.SDK_INT >= 26 ? str(n.getHintText()) : null);
            field(sb, "showingHint", Build.VERSION.SDK_INT >= 26 && n.isShowingHintText());
            field(sb, "multiLine", n.isMultiLine());
            field(sb, "inputType", n.getInputType());
            field(sb, "maxTextLength", n.getMaxTextLength());
            field(sb, "sel", n.getTextSelectionStart() + "," + n.getTextSelectionEnd());
            field(sb, "focused", n.isFocused());
            field(sb, "stateDesc", Build.VERSION.SDK_INT >= 30 ? str(n.getStateDescription()) : null);
            field(sb, "setText", setText);
            field(sb, "setSelection", setSelection);
            field(sb, "imeEnter", imeEnter);
        }
        field(sb, "actionClick", click);
        field(sb, "actionLongClick", longClick);
        field(sb, "longClickLabel", longClickLabel);
        field(sb, "scrollable", n.isScrollable());
        field(sb, "scrollForward", forward);
        field(sb, "scrollBackward", backward);
        field(sb, "a11yFocused", n.isAccessibilityFocused());
        sb.append("\"bounds\":[").append(b.left).append(',').append(b.top).append(',')
                .append(b.right).append(',').append(b.bottom).append("]}");
        out.add(sb.toString());
        for (int i = 0; i < n.getChildCount(); i++) {
            dump(n.getChild(i), depth + 1, out);
        }
    }

    private static String str(CharSequence s) {
        return s == null ? null : s.toString();
    }

    private static void field(StringBuilder sb, String k, Object v) {
        sb.append('"').append(k).append("\":");
        if (v == null) {
            sb.append("null");
        } else if (v instanceof String s) {
            sb.append('"');
            for (char c : s.toCharArray()) {
                switch (c) {
                    case '"' -> sb.append("\\\"");
                    case '\\' -> sb.append("\\\\");
                    case '\n' -> sb.append("\\n");
                    default -> {
                        if (c < 0x20) {
                            sb.append(String.format("\\u%04x", (int) c));
                        } else {
                            sb.append(c);
                        }
                    }
                }
            }
            sb.append('"');
        } else {
            sb.append(v);
        }
        sb.append(',');
    }

    /**
     * R-05 con la malla, desde el driver (firmado como Unbound): getFingerprint
     * debe responder y sendLocal con el cuerpo vacío o la vida por encima de
     * 24 h debe lanzar IllegalArgumentException (reglas del servicio).
     */
    private static String meshCalls(android.os.IBinder b) {
        String desc = "com.neomambi.unbound.common.IUnboundMesh";
        int first = android.os.IBinder.FIRST_CALL_TRANSACTION;
        StringBuilder sb = new StringBuilder();
        String[] names = {"fp", "empty", "ttl"};
        for (int i = 0; i < names.length; i++) {
            android.os.Parcel data = android.os.Parcel.obtain();
            android.os.Parcel reply = android.os.Parcel.obtain();
            try {
                data.writeInterfaceToken(desc);
                int code = first + 7; // getFingerprint
                if (i > 0) {
                    code = first + 1; // sendLocal(contactId, body, ttlMillis)
                    data.writeString("00");
                    data.writeByteArray(i == 1 ? new byte[0] : new byte[] {1});
                    data.writeLong(i == 1 ? 1_000L : 86_400_001L);
                }
                b.transact(code, data, reply, 0);
                reply.readException();
                sb.append(names[i]).append("=ok,");
            } catch (android.os.RemoteException | RuntimeException e) {
                sb.append(names[i]).append('=').append(e.getClass().getSimpleName()).append(',');
            } finally {
                data.recycle();
                reply.recycle();
            }
        }
        return sb.toString();
    }
}
