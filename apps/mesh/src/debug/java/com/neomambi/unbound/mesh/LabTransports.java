// SPDX-License-Identifier: GPL-3.0-or-later
package com.neomambi.unbound.mesh;

import android.content.Context;
import android.os.Handler;
import android.util.Log;

import com.neomambi.unbound.meshcore.transport.Transport;

import org.json.JSONObject;

import java.io.File;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.util.List;

/**
 * Solo debug. Si existe files/lab.json en el almacenamiento externo de la app
 * ({"node":"A","port":7701}), añade el adaptador TCP de laboratorio, que habla
 * con tests/lab/mesh_linksim.py por "adb reverse" (bucle local del teléfono,
 * nunca la red).
 */
final class LabTransports {
    private LabTransports() {}

    /** Apodo del nodo de laboratorio ("A", "B", "C"), o null sin lab.json. */
    static String nickname(Context context) {
        JSONObject o = config(context);
        return o == null ? null : o.optString("node", null);
    }

    /** BLE junto al adaptador de laboratorio solo con "ble": true. */
    static boolean bleAllowed(Context context) {
        JSONObject o = config(context);
        return o != null && o.optBoolean("ble", false);
    }

    /** Con "advertise": false el nodo no se anuncia, como un teléfono sin modo periférico. */
    static boolean canAdvertise(Context context) {
        JSONObject o = config(context);
        return o == null || o.optBoolean("advertise", true);
    }

    private static JSONObject config(Context context) {
        File f = new File(context.getExternalFilesDir(null), "lab.json");
        if (!f.exists()) {
            return null;
        }
        try {
            return new JSONObject(new String(Files.readAllBytes(f.toPath()), StandardCharsets.UTF_8));
        } catch (Exception e) {
            return null;
        }
    }

    static List<Transport> create(Context context, Handler handler) {
        File f = new File(context.getExternalFilesDir(null), "lab.json");
        if (!f.exists()) {
            return List.of();
        }
        try {
            JSONObject o = new JSONObject(new String(Files.readAllBytes(f.toPath()), StandardCharsets.UTF_8));
            if (!o.has("node")) {
                return List.of(); // solo ajustes de BLE
            }
            String node = o.getString("node");
            int port = o.optInt("port", 7701);
            Log.i(MeshService.TAG, "adaptador de laboratorio: nodo " + node + " puerto " + port);
            return List.of(new LabTcpTransport(node, port, handler));
        } catch (Exception e) {
            Log.w(MeshService.TAG, "lab.json no válido");
            return List.of();
        }
    }
}
