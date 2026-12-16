// SPDX-License-Identifier: GPL-3.0-or-later
package com.neomambi.unbound.mesh;

import android.app.Activity;
import android.content.Intent;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.util.Log;

import com.neomambi.unbound.meshcore.MeshException;
import com.neomambi.unbound.meshcore.MeshNodeApi;

import java.nio.charset.StandardCharsets;
import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

/**
 * Control de laboratorio (solo debug) para automatizar MESH-* sin interfaz:
 * <pre>
 * adb shell am start -n com.neomambi.unbound.mesh/.LabMeshActivity --es cmd identity
 * adb shell am start -n com.neomambi.unbound.mesh/.LabMeshActivity --es cmd add --es url 'neomambi://contact?...'
 * adb shell am start -n com.neomambi.unbound.mesh/.LabMeshActivity --es cmd contacts
 * adb shell am start -n com.neomambi.unbound.mesh/.LabMeshActivity --es cmd send --es contact ID --es text hola --el ttl 3600000
 * adb shell am start -n com.neomambi.unbound.mesh/.LabMeshActivity --es cmd relay --ez on true
 * adb shell am start -n com.neomambi.unbound.mesh/.LabMeshActivity --es cmd egress --ez on true --el quota 52428800
 * adb shell am start -n com.neomambi.unbound.mesh/.LabMeshActivity --es cmd egress_stats
 * adb shell am start -n com.neomambi.unbound.mesh/.LabMeshActivity --es cmd state --es id MSG
 * adb shell am start -n com.neomambi.unbound.mesh/.LabMeshActivity --es cmd queue
 * adb shell am start -n com.neomambi.unbound.mesh/.LabMeshActivity --es cmd inbox --es contact ID
 * adb shell am start -n com.neomambi.unbound.mesh/.LabMeshActivity --es cmd stop
 * adb logcat -s UnboundMeshLab
 * </pre>
 * Solo datos sintéticos de laboratorio: el registro incluye textos de prueba.
 */
public final class LabMeshActivity extends Activity {

    private static final String TAG = "UnboundMeshLab";

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        Intent intent = getIntent();
        if (MeshService.instance() == null) {
            MeshService.start(this);
        }
        Handler main = new Handler(Looper.getMainLooper());
        main.postDelayed(() -> {
            run(intent);
            finish();
        }, MeshService.instance() == null ? 1_500 : 0);
    }

    private void run(Intent intent) {
        MeshService svc = MeshService.instance();
        if (svc == null || svc.node() == null) {
            Log.i(TAG, "error servicio no disponible");
            return;
        }
        MeshNodeApi node = svc.node();
        String cmd = String.valueOf(intent.getStringExtra("cmd"));
        try {
            switch (cmd) {
                case "identity":
                    Log.i(TAG, "identity " + node.getIdentityUrl());
                    Log.i(TAG, "fingerprint " + node.fingerprint());
                    break;
                case "add":
                    Log.i(TAG, "add " + node.addContact(intent.getStringExtra("url")));
                    break;
                case "contacts":
                    Log.i(TAG, "contacts " + node.listContactsJson());
                    break;
                case "send": {
                    String contact = intent.getStringExtra("contact");
                    byte[] body = String.valueOf(intent.getStringExtra("text")).getBytes(StandardCharsets.UTF_8);
                    long ttl = intent.getLongExtra("ttl", 3_600_000L);
                    String id = node.sendLocal(contact, body, ttl);
                    svc.log().outgoing(contact, id, body, System.currentTimeMillis());
                    Log.i(TAG, "sent " + id);
                    break;
                }
                case "relay": {
                    boolean on = intent.getBooleanExtra("on", false);
                    long quota = intent.getLongExtra("quota", 2L * 1024 * 1024);
                    long until = System.currentTimeMillis() + intent.getLongExtra("for", 86_400_000L);
                    node.allowRelay(on, quota, until);
                    Log.i(TAG, "relay " + on);
                    break;
                }
                case "egress": {
                    // Compartir la conexión de Tor con los contactos (docs/SALIDA-MALLA.md).
                    if (svc.egress() == null) {
                        Log.i(TAG, "error egress sin protocolo en Rust");
                        break;
                    }
                    boolean on = intent.getBooleanExtra("on", false);
                    long quota = intent.getLongExtra("quota", 50L * 1024 * 1024);
                    long until = System.currentTimeMillis() + intent.getLongExtra("for", 86_400_000L);
                    svc.egress().setShare(on, quota, until);
                    Log.i(TAG, "egress " + on);
                    break;
                }
                case "egress_stats":
                    Log.i(TAG, "egress_stats " + (svc.egress() == null ? "{}" : svc.egress().statsJson()));
                    break;
                case "discovery": {
                    boolean on = intent.getBooleanExtra("on", true);
                    node.setDiscoveryEnabled(on, System.currentTimeMillis() + 600_000L);
                    Log.i(TAG, "discovery " + on);
                    break;
                }
                case "state":
                    Log.i(TAG, "state " + intent.getStringExtra("id") + " "
                            + node.getMessageState(intent.getStringExtra("id")));
                    break;
                case "queue":
                    Log.i(TAG, "queue " + node.queueStatsJson());
                    break;
                case "inbox":
                    // Del JSON común: el mismo con el historial en Java o en Rust.
                    try {
                        JSONArray a = new JSONArray(svc.log().json(intent.getStringExtra("contact")));
                        for (int i = 0; i < a.length(); i++) {
                            JSONObject e = a.getJSONObject(i);
                            Log.i(TAG, "msg " + (e.getBoolean("out") ? "out " : "in ") + e.getString("id") + " "
                                    + e.optInt("state") + " " + e.getString("text"));
                        }
                    } catch (JSONException e) {
                        Log.i(TAG, "error historial ilegible");
                    }
                    Log.i(TAG, "inbox end");
                    break;
                case "purge":
                    node.purgeQueue();
                    Log.i(TAG, "purge ok");
                    break;
                case "stop":
                    // Con enlaces abiertos: caen después de que el servicio termine.
                    Log.i(TAG, "stop " + stopService(new Intent(this, MeshService.class)));
                    break;
                default:
                    Log.i(TAG, "error orden desconocida " + cmd);
            }
        } catch (MeshException e) {
            Log.i(TAG, "error " + e.reason);
        } catch (RuntimeException e) {
            Log.i(TAG, "error " + e.getClass().getSimpleName());
        }
    }
}
