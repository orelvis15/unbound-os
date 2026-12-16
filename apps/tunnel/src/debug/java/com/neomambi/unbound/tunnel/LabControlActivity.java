package com.neomambi.unbound.tunnel;

import android.app.Activity;
import android.content.Intent;
import android.os.Bundle;
import android.util.Log;

import com.neomambi.unbound.common.TunnelStatus;
import com.neomambi.unbound.tunnel.core.BridgeList;
import com.neomambi.unbound.tunnel.core.ConfigBundle;
import com.neomambi.unbound.tunnel.core.Core;

import java.io.File;
import java.nio.file.Files;

/**
 * Control de laboratorio (solo debug):
 * <pre>
 * adb push lab.unbound /sdcard/Android/data/com.neomambi.unbound.tunnel/files/bundle.unbound
 * adb shell am start -n com.neomambi.unbound.tunnel/.LabControlActivity --ez import true
 * adb shell am start -n com.neomambi.unbound.tunnel/.LabControlActivity --ei mode 2
 * adb shell am start -n com.neomambi.unbound.tunnel/.LabControlActivity --ez clear true
 * adb shell am start -n com.neomambi.unbound.tunnel/.LabControlActivity --es own_bridges "'obfs4 …'"
 * adb shell am start -n com.neomambi.unbound.tunnel/.LabControlActivity --el late_gen 3 --ei late_state 4
 * adb shell am start -n com.neomambi.unbound.tunnel/.LabControlActivity --ez plain_start true
 * adb shell am start -n com.neomambi.unbound.tunnel/.LabControlActivity --ez mesh_egress true
 * adb logcat -s UnboundLab
 * </pre>
 * Modos: 0 bloqueo, 1 Tor, 2 VPN, 3 solo malla. {@code late_gen} entrega al
 * túnel un aviso del motor de esa generación con el estado {@code late_state}
 * (NET-08: uno de una generación anterior debe descartarse).
 * {@code plain_start} arranca el servicio como lo rearranca Android tras una muerte
 * (tests/ui/e2e_tunnel_consent.py).
 * {@code mesh_egress}: sin red propia y en modo Tor, salir por un contacto de la
 * malla (docs/SALIDA-MALLA.md); lo mismo que hará Ajustes.
 */
public final class LabControlActivity extends Activity {

    private static final String TAG = "UnboundLab";

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        if (getIntent().getBooleanExtra("import", false)) {
            File f = new File(getExternalFilesDir(null), "bundle.unbound");
            try {
                byte[] raw = Files.readAllBytes(f.toPath());
                ConfigBundle.Error err = new TransportStore(this).importBundle(raw);
                Log.i(TAG, "import " + (err == null ? "OK" : err.name()));
                if (err == null) {
                    TunnelService s = TunnelService.instance();
                    if (s != null) {
                        s.configChanged();
                    }
                }
            } catch (Exception e) {
                Log.i(TAG, "import ERROR " + e.getClass().getSimpleName());
            }
        }
        if (getIntent().getBooleanExtra("clear", false)) {
            new TransportStore(this).clear();
            TunnelService s = TunnelService.instance();
            if (s != null) {
                s.configChanged();
            }
            Log.i(TAG, "clear OK");
        }
        String own = getIntent().getStringExtra("own_bridges");
        if (own != null) {
            BridgeList list = Core.rules().parseBridges(own);
            boolean saved = list.ok() && new TransportStore(this).setOwnBridges(list.lines);
            TunnelService s = TunnelService.instance();
            if (saved && s != null) {
                s.configChanged();
            }
            Log.i(TAG, "puentes " + list + " guardados=" + saved);
        }
        int mode = getIntent().getIntExtra("mode", -1);
        if (mode >= 0) {
            TunnelService s = TunnelService.instance();
            if (s == null) {
                new PolicyStore(this).setMode(mode);
                TunnelService.start(this);
            } else {
                s.setMode(mode);
            }
            Log.i(TAG, "mode " + mode);
        }
        if (getIntent().getBooleanExtra("plain_start", false)) {
            // Como el rearranque de Android tras una muerte (START_STICKY): un
            // startService normal, sin exigir primer plano ni comprobar el
            // consentimiento. Sin consentimiento, el servicio debe pararse solo.
            startService(new Intent(this, TunnelService.class));
            Log.i(TAG, "plain_start");
        }
        if (getIntent().hasExtra("mesh_egress")) {
            boolean on = getIntent().getBooleanExtra("mesh_egress", false);
            new PolicyStore(this).setMeshEgress(on);
            TunnelService s = TunnelService.instance();
            if (s != null) {
                s.setMeshEgress(on);
            }
            Log.i(TAG, "mesh_egress " + on);
        }
        if (getIntent().hasExtra("late_gen")) {
            TunnelService s = TunnelService.instance();
            long gen = getIntent().getLongExtra("late_gen", -1);
            int state = getIntent().getIntExtra("late_state", -1);
            if (s != null) {
                s.labEngineState(gen, state, "");
            }
            Log.i(TAG, "late gen=" + gen + " state=" + state + (s == null ? " sin servicio" : ""));
        }
        TunnelService s = TunnelService.instance();
        if (s != null) {
            TunnelStatus st = s.status();
            Log.i(TAG, "status " + st.state + " " + st.cause + " gen=" + st.generation
                    + " modo=" + st.requestedMode
                    + " salida_malla=" + new PolicyStore(this).meshEgress()
                    + " enlaces_malla=" + s.meshLinks()
                    + " aislamiento_por_app=" + st.perAppIsolation
                    + " bytes_in=" + st.bytesIn + " bytes_out=" + st.bytesOut);
        } else {
            Log.i(TAG, "status sin servicio salida_malla=" + new PolicyStore(this).meshEgress());
        }
        finish();
    }
}
