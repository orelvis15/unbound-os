package com.neomambi.unbound.settings;

import android.app.Activity;
import android.content.ActivityNotFoundException;
import android.content.Intent;
import android.os.Bundle;
import android.os.RemoteException;
import android.widget.RadioGroup;
import android.widget.Toast;

import com.neomambi.unbound.common.IUnboundTunnel;
import com.neomambi.unbound.common.TunnelStatus;

/**
 * Asistente de primera ejecución (§5). Tor viene preseleccionado; VPN es
 * una elección explícita. El teléfono permanece bloqueado hasta terminar.
 */
public final class SetupActivity extends Activity implements TunnelClient.Callback {

    private static final int REQ_CONSENT = 1;

    private TunnelClient client;
    private int chosenMode = IUnboundTunnel.MODE_TOR;
    private boolean pendingApply;
    /**
     * El consentimiento está abierto: un segundo toque en «Continuar» antes de
     * que se muestre abriría otra petición (y otro aviso al rechazarlas).
     */
    private boolean consenting;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        setContentView(R.layout.activity_setup);
        client = new TunnelClient(this, this);
        client.bind();
        RadioGroup modes = findViewById(R.id.setup_modes);
        findViewById(R.id.setup_continue).setOnClickListener(v -> {
            if (consenting) {
                return;
            }
            int id = modes.getCheckedRadioButtonId();
            if (id == R.id.setup_vpn) {
                chosenMode = IUnboundTunnel.MODE_VPN;
            } else if (id == R.id.setup_local) {
                chosenMode = IUnboundTunnel.MODE_LOCAL;
            } else {
                chosenMode = IUnboundTunnel.MODE_TOR;
            }
            try {
                consenting = true;
                startActivityForResult(TunnelClient.consentIntent(), REQ_CONSENT);
            } catch (ActivityNotFoundException | SecurityException e) {
                consenting = false;
                Toast.makeText(this, R.string.tunnel_missing, Toast.LENGTH_LONG).show();
            }
        });
    }

    @Override
    protected void onActivityResult(int requestCode, int resultCode, Intent data) {
        if (requestCode != REQ_CONSENT) {
            return;
        }
        consenting = false;
        if (resultCode != RESULT_OK) {
            Toast.makeText(this, R.string.needs_consent, Toast.LENGTH_LONG).show();
            return;
        }
        pendingApply = true;
        apply();
    }

    private void apply() {
        if (!pendingApply || client.service() == null) {
            return;
        }
        pendingApply = false;
        try {
            int r = client.setMode(chosenMode);
            if (r == IUnboundTunnel.RESULT_NOT_CONFIGURED) {
                Toast.makeText(this, R.string.not_configured, Toast.LENGTH_LONG).show();
            } else if (r == IUnboundTunnel.RESULT_NEEDS_CONSENT) {
                Toast.makeText(this, R.string.needs_consent, Toast.LENGTH_LONG).show();
                return;
            }
        } catch (RemoteException e) {
            Toast.makeText(this, R.string.tunnel_missing, Toast.LENGTH_LONG).show();
            return;
        }
        getSharedPreferences("ui", MODE_PRIVATE).edit().putBoolean("setup_done", true).apply();
        startActivity(new Intent(this, MainActivity.class));
        finish();
    }

    @Override
    public void onConnected() {
        runOnUiThread(this::apply);
    }

    @Override
    public void onStatus(TunnelStatus status) {
        // El asistente no muestra estado.
    }

    @Override
    protected void onDestroy() {
        client.unbind();
        super.onDestroy();
    }
}
