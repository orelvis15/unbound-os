package com.neomambi.unbound.tunnel;

import android.app.Activity;
import android.content.Intent;
import android.net.VpnService;
import android.os.Bundle;

/**
 * Pide el consentimiento VPN del sistema para este paquete. La lanza
 * UnboundSettings; el resultado se devuelve con setResult.
 */
public final class ConsentActivity extends Activity {

    private static final int REQ = 1;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        Intent prepare = VpnService.prepare(this);
        if (prepare == null) {
            done(true);
        } else {
            startActivityForResult(prepare, REQ);
        }
    }

    @Override
    protected void onActivityResult(int requestCode, int resultCode, Intent data) {
        if (requestCode == REQ) {
            done(resultCode == RESULT_OK);
        }
    }

    private void done(boolean granted) {
        if (granted) {
            Lockdown.apply(this);
            TunnelService.start(this);
        }
        setResult(granted ? RESULT_OK : RESULT_CANCELED);
        finish();
    }
}
