package com.neomambi.unbound.tunnel;

import android.app.Activity;
import android.os.Bundle;
import android.util.Log;

import com.neomambi.unbound.common.TunnelStatus;
import com.neomambi.unbound.tunnel.core.ConfigBundle;

import java.io.File;
import java.nio.file.Files;

/**
 * Control de laboratorio (solo debug):
 * <pre>
 * adb push lab.unbound /sdcard/Android/data/com.neomambi.unbound.tunnel/files/bundle.unbound
 * adb shell am start -n com.neomambi.unbound.tunnel/.LabControlActivity --ez import true
 * adb shell am start -n com.neomambi.unbound.tunnel/.LabControlActivity --ei mode 2
 * adb shell am start -n com.neomambi.unbound.tunnel/.LabControlActivity --ez clear true
 * adb logcat -s UnboundLab
 * </pre>
 * Modos: 0 bloqueo, 1 Tor, 2 VPN, 3 solo malla.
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
        TunnelService s = TunnelService.instance();
        if (s != null) {
            TunnelStatus st = s.status();
            Log.i(TAG, "status " + st.state + " " + st.cause + " aislamiento_por_app=" + st.perAppIsolation
                    + " bytes_in=" + st.bytesIn + " bytes_out=" + st.bytesOut);
        }
        finish();
    }
}
