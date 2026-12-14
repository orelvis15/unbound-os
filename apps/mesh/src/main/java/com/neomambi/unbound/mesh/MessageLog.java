// SPDX-License-Identifier: GPL-3.0-or-later
package com.neomambi.unbound.mesh;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.io.File;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.StandardCopyOption;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

/**
 * Historial local de conversaciones, un fichero JSON por contacto en el
 * almacenamiento cifrado por credenciales de la app (sin copia de seguridad).
 * Limitado a los últimos {@link #MAX_PER_CONTACT} mensajes por contacto.
 */
final class MessageLog {

    static final int MAX_PER_CONTACT = 500;

    static final class Entry {
        final String id;
        final boolean outgoing;
        final String text;
        final long at;
        int state;

        Entry(String id, boolean outgoing, String text, long at, int state) {
            this.id = id;
            this.outgoing = outgoing;
            this.text = text;
            this.at = at;
            this.state = state;
        }
    }

    private final File dir;
    private final Map<String, List<Entry>> cache = new HashMap<>();
    /** messageId → contacto, para aplicar cambios de estado. */
    private final Map<String, String> owner = new HashMap<>();
    private Runnable onChange;

    MessageLog(File dir) throws IOException {
        this.dir = dir;
        Files.createDirectories(dir.toPath());
        File[] files = dir.listFiles();
        if (files != null) {
            for (File f : files) {
                String name = f.getName();
                if (name.endsWith(".json")) {
                    String contact = name.substring(0, name.length() - 5);
                    for (Entry e : load(contact)) {
                        if (e.outgoing) {
                            owner.put(e.id, contact);
                        }
                    }
                }
            }
        }
    }

    synchronized void setOnChange(Runnable r) {
        onChange = r;
    }

    synchronized List<Entry> entries(String contactId) {
        return new ArrayList<>(load(contactId));
    }

    /** Historial de un contacto con el formato del fichero (IUnboundMesh.getConversationJson). */
    synchronized String json(String contactId) {
        try {
            return toJson(load(contactId)).toString();
        } catch (JSONException e) {
            return "[]";
        }
    }

    private static JSONArray toJson(List<Entry> list) throws JSONException {
        JSONArray a = new JSONArray();
        for (Entry e : list) {
            a.put(new JSONObject().put("id", e.id).put("out", e.outgoing).put("text", e.text)
                    .put("at", e.at).put("state", e.state));
        }
        return a;
    }

    void incoming(String contactId, String messageId, byte[] body, long sentAt) {
        add(contactId, new Entry(messageId, false, new String(body, StandardCharsets.UTF_8), sentAt, 0));
    }

    void outgoing(String contactId, String messageId, byte[] body, long at) {
        synchronized (this) {
            owner.put(messageId, contactId);
        }
        add(contactId, new Entry(messageId, true, new String(body, StandardCharsets.UTF_8), at, 1));
    }

    void state(String messageId, int state) {
        Runnable r;
        synchronized (this) {
            String contact = owner.get(messageId);
            if (contact == null) {
                return;
            }
            List<Entry> list = load(contact);
            for (Entry e : list) {
                if (e.id.equals(messageId)) {
                    e.state = state;
                }
            }
            save(contact, list);
            r = onChange;
        }
        if (r != null) {
            r.run();
        }
    }

    void forget(String contactId) {
        synchronized (this) {
            cache.remove(contactId);
            File f = file(contactId);
            if (f != null) {
                f.delete();
            }
        }
    }

    private void add(String contactId, Entry e) {
        Runnable r;
        synchronized (this) {
            List<Entry> list = load(contactId);
            for (Entry x : list) {
                if (x.id.equals(e.id)) {
                    return; // entregado una sola vez
                }
            }
            list.add(e);
            while (list.size() > MAX_PER_CONTACT) {
                Entry old = list.remove(0);
                owner.remove(old.id);
            }
            save(contactId, list);
            r = onChange;
        }
        if (r != null) {
            r.run();
        }
    }

    /** Solo identificadores hexadecimales como nombre de fichero. */
    private File file(String contactId) {
        if (contactId == null || contactId.isEmpty() || contactId.length() > 128
                || !contactId.matches("[0-9a-fA-F]+")) {
            return null;
        }
        return new File(dir, contactId + ".json");
    }

    private List<Entry> load(String contactId) {
        List<Entry> list = cache.get(contactId);
        if (list != null) {
            return list;
        }
        list = new ArrayList<>();
        File f = file(contactId);
        if (f != null && f.exists()) {
            try {
                JSONArray a = new JSONArray(new String(Files.readAllBytes(f.toPath()), StandardCharsets.UTF_8));
                for (int i = 0; i < a.length(); i++) {
                    JSONObject o = a.getJSONObject(i);
                    list.add(new Entry(o.getString("id"), o.getBoolean("out"), o.getString("text"),
                            o.getLong("at"), o.optInt("state")));
                }
            } catch (IOException | JSONException e) {
                list.clear();
            }
        }
        cache.put(contactId, list);
        return list;
    }

    private void save(String contactId, List<Entry> list) {
        File f = file(contactId);
        if (f == null) {
            return;
        }
        try {
            JSONArray a = toJson(list);
            File tmp = new File(dir, f.getName() + ".tmp");
            Files.write(tmp.toPath(), a.toString().getBytes(StandardCharsets.UTF_8));
            Files.move(tmp.toPath(), f.toPath(), StandardCopyOption.REPLACE_EXISTING,
                    StandardCopyOption.ATOMIC_MOVE);
        } catch (IOException | JSONException ignored) {
            // el historial es auxiliar: la cola de la malla es la fuente de verdad
        }
    }
}
