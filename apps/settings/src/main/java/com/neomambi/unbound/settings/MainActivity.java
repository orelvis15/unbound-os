package com.neomambi.unbound.settings;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.ActivityNotFoundException;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Intent;
import android.net.Uri;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.os.RemoteException;
import android.provider.Settings;
import android.text.format.Formatter;
import android.view.View;
import android.widget.RadioButton;
import android.widget.RadioGroup;
import android.widget.TextView;
import android.widget.Toast;

import com.neomambi.unbound.common.IUnboundTunnel;
import com.neomambi.unbound.common.TunnelStatus;

import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;

/**
 * Estado verificado por perfil, selector de modo con consentimiento,
 * importación local de configuración firmada y consumo (§4, §5).
 */
public final class MainActivity extends Activity implements TunnelClient.Callback {

    private static final int REQ_IMPORT = 2;
    private static final int MAX_IMPORT = 64 * 1024;
    private static final long REFRESH_MS = 2_000;
    /** Lo que se espera al servicio con un paquete leído, como TunnelActions. */
    private static final long IMPORT_WAIT_MS = 10_000;

    private final Handler ui = new Handler(Looper.getMainLooper());
    private TunnelClient client;
    private MeshSection mesh;
    private boolean updatingRadios;
    /**
     * Paquete leído antes de que conecte el servicio: tras recrearse la
     * pantalla (rotación o muerte del proceso con el selector delante) el
     * resultado llega antes que la vinculación.
     */
    private byte[] pendingImport;
    private final Runnable importTimeout = () -> {
        if (pendingImport != null) {
            pendingImport = null;
            Toast.makeText(this, R.string.tunnel_missing, Toast.LENGTH_LONG).show();
        }
    };

    private TextView label;
    private TextView cause;
    private TextView counters;
    private TextView isolation;
    private TextView warning;
    private View openVpnSettings;
    private RadioGroup modes;
    private TextView deviceKey;

    private final Runnable refresh = new Runnable() {
        @Override
        public void run() {
            pollStatus();
            ui.postDelayed(this, REFRESH_MS);
        }
    };

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        if (!getSharedPreferences("ui", MODE_PRIVATE).getBoolean("setup_done", false)) {
            startActivity(new Intent(this, SetupActivity.class));
            finish();
            return;
        }
        setContentView(R.layout.activity_main);
        label = findViewById(R.id.status_label);
        cause = findViewById(R.id.status_cause);
        counters = findViewById(R.id.status_counters);
        isolation = findViewById(R.id.status_isolation);
        warning = findViewById(R.id.status_warning);
        openVpnSettings = findViewById(R.id.open_vpn_settings);
        modes = findViewById(R.id.modes);
        deviceKey = findViewById(R.id.device_key);

        openVpnSettings.setOnClickListener(v -> startActivity(new Intent(Settings.ACTION_VPN_SETTINGS)));
        findViewById(R.id.import_config).setOnClickListener(v -> pickConfig());
        deviceKey.setOnClickListener(v -> copyKey());
        modes.setOnCheckedChangeListener((group, id) -> {
            if (!updatingRadios) {
                confirmMode(modeFor(id), (RadioButton) findViewById(id));
            }
        });

        // Vinculado solo mientras la pantalla está iniciada (guía de servicios
        // vinculados): al volver se lee de nuevo el estado aunque el servicio
        // haya desaparecido y vuelto mientras tanto.
        client = new TunnelClient(this, this);
        mesh = new MeshSection(this, findViewById(R.id.mesh_container));
        mesh.bind();
    }

    @Override
    protected void onStart() {
        super.onStart();
        if (client != null) {
            client.bind();
        }
    }

    @Override
    protected void onStop() {
        if (client != null) {
            client.unbind();
        }
        super.onStop();
    }

    @Override
    protected void onResume() {
        super.onResume();
        if (client != null) {
            ui.post(refresh);
        }
    }

    @Override
    protected void onPause() {
        ui.removeCallbacks(refresh);
        super.onPause();
    }

    @Override
    protected void onDestroy() {
        if (mesh != null) {
            mesh.unbind();
        }
        super.onDestroy();
    }

    // ------------------------------------------------------------- túnel

    @Override
    public void onConnected() {
        ui.post(() -> {
            pollStatus();
            loadDeviceKey();
            if (pendingImport != null) {
                byte[] raw = pendingImport;
                pendingImport = null;
                ui.removeCallbacks(importTimeout);
                doImport(raw);
            }
        });
    }

    @Override
    public void onStatus(TunnelStatus status) {
        // TunnelClient ya entrega en el hilo principal y descarta lo atrasado.
        render(status);
    }

    @Override
    public void onLost() {
        showUnverified();
        ui.post(importTimeout);
    }

    /** Sin servicio: nada de lo mostrado está comprobado (Parte II §25). */
    private void showUnverified() {
        label.setText(R.string.status_unverified);
        cause.setText(R.string.tunnel_missing);
        counters.setVisibility(View.GONE);
        isolation.setVisibility(View.GONE);
        warning.setVisibility(View.GONE);
        openVpnSettings.setVisibility(View.GONE);
        updatingRadios = true;
        modes.clearCheck();
        updatingRadios = false;
    }

    private void pollStatus() {
        IUnboundTunnel s = client.service();
        if (s == null) {
            return;
        }
        try {
            render(s.getStatus());
        } catch (RemoteException e) {
            showUnverified();
        }
    }

    private void render(TunnelStatus st) {
        if (st == null) {
            showUnverified();
            return;
        }
        label.setText(TunnelStatus.label(st.state));
        counters.setVisibility(View.VISIBLE);
        cause.setText(TunnelStatus.describeWithLastFailure(st.state, st.cause, st.lastFailure));
        counters.setText(getString(R.string.status_counters,
                Formatter.formatShortFileSize(this, st.bytesIn),
                Formatter.formatShortFileSize(this, st.bytesOut),
                st.droppedPackets));
        isolation.setVisibility(st.state == TunnelStatus.STATE_READY_TOR ? View.VISIBLE : View.GONE);
        isolation.setText(st.perAppIsolation ? R.string.status_isolation_yes : R.string.status_isolation_no);
        if (!st.engineAvailable) {
            warning.setVisibility(View.VISIBLE);
            warning.setText(R.string.no_engine);
            openVpnSettings.setVisibility(View.GONE);
        } else if (!st.lockdown) {
            warning.setVisibility(View.VISIBLE);
            warning.setText(R.string.no_lockdown);
            openVpnSettings.setVisibility(View.VISIBLE);
        } else {
            warning.setVisibility(View.GONE);
            openVpnSettings.setVisibility(View.GONE);
        }
        updatingRadios = true;
        modes.check(radioFor(st.requestedMode));
        updatingRadios = false;
    }

    private void confirmMode(int mode, RadioButton button) {
        String name = button == null ? "" : button.getText().toString();
        // Una confirmación, un cambio: AlertDialog se cierra en un mensaje
        // posterior al clic, y un segundo toque rápido llegaría antes.
        boolean[] confirmed = {false};
        new AlertDialog.Builder(this)
                .setTitle(getString(R.string.confirm_mode_title, name))
                .setMessage(R.string.confirm_mode_msg)
                .setPositiveButton(R.string.confirm, (d, w) -> {
                    if (!confirmed[0]) {
                        confirmed[0] = true;
                        applyMode(mode);
                    }
                })
                .setNegativeButton(R.string.cancel, (d, w) -> pollStatus())
                .setOnCancelListener(d -> pollStatus())
                .show();
    }

    private void applyMode(int mode) {
        try {
            int r = client.setMode(mode);
            if (r == IUnboundTunnel.RESULT_NOT_CONFIGURED) {
                Toast.makeText(this, R.string.not_configured, Toast.LENGTH_LONG).show();
            } else if (r == IUnboundTunnel.RESULT_NEEDS_CONSENT) {
                startActivity(TunnelClient.consentIntent());
            }
        } catch (RemoteException e) {
            Toast.makeText(this, R.string.tunnel_missing, Toast.LENGTH_LONG).show();
        }
        pollStatus();
    }

    private static int modeFor(int radioId) {
        if (radioId == R.id.mode_tor) {
            return IUnboundTunnel.MODE_TOR;
        } else if (radioId == R.id.mode_vpn) {
            return IUnboundTunnel.MODE_VPN;
        } else if (radioId == R.id.mode_local) {
            return IUnboundTunnel.MODE_LOCAL;
        }
        return IUnboundTunnel.MODE_BLOCK;
    }

    private static int radioFor(int mode) {
        switch (mode) {
            case IUnboundTunnel.MODE_TOR: return R.id.mode_tor;
            case IUnboundTunnel.MODE_VPN: return R.id.mode_vpn;
            case IUnboundTunnel.MODE_LOCAL: return R.id.mode_local;
            default: return R.id.mode_block;
        }
    }

    // ------------------------------------------------------ configuración

    private void pickConfig() {
        Intent i = new Intent(Intent.ACTION_OPEN_DOCUMENT)
                .addCategory(Intent.CATEGORY_OPENABLE)
                .setType("*/*");
        try {
            startActivityForResult(i, REQ_IMPORT);
        } catch (ActivityNotFoundException e) {
            Toast.makeText(this, R.string.import_invalid, Toast.LENGTH_LONG).show();
        }
    }

    @Override
    protected void onActivityResult(int requestCode, int resultCode, Intent data) {
        if (requestCode == REQ_IMPORT && resultCode == RESULT_OK && data != null && data.getData() != null) {
            importFrom(data.getData());
        }
    }

    private void importFrom(Uri uri) {
        byte[] raw;
        try (InputStream in = getContentResolver().openInputStream(uri)) {
            raw = readLimited(in);
        } catch (IOException | SecurityException e) {
            raw = null;
        }
        if (raw == null) {
            Toast.makeText(this, R.string.import_invalid, Toast.LENGTH_LONG).show();
            return;
        }
        if (client.service() == null && client.isBound()) {
            // Se importa al conectar; sin servicio, se avisa de eso y no de
            // un archivo no válido.
            pendingImport = raw;
            ui.removeCallbacks(importTimeout);
            ui.postDelayed(importTimeout, IMPORT_WAIT_MS);
            return;
        }
        doImport(raw);
    }

    private void doImport(byte[] raw) {
        IUnboundTunnel s = client.service();
        int msg;
        try {
            if (s == null) {
                throw new RemoteException("sin servicio");
            }
            switch (s.importConfig(raw)) {
                case IUnboundTunnel.RESULT_OK: msg = R.string.import_ok; break;
                case IUnboundTunnel.RESULT_BAD_SIGNATURE: msg = R.string.import_bad_signature; break;
                case IUnboundTunnel.RESULT_EXPIRED: msg = R.string.import_expired; break;
                default: msg = R.string.import_invalid; break;
            }
        } catch (RemoteException e) {
            msg = R.string.tunnel_missing;
        }
        Toast.makeText(this, msg, Toast.LENGTH_LONG).show();
        pollStatus();
    }

    /** Lee como máximo MAX_IMPORT bytes; null si el archivo es mayor. */
    static byte[] readLimited(InputStream in) throws IOException {
        if (in == null) {
            return null;
        }
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        byte[] buf = new byte[8192];
        int n;
        while ((n = in.read(buf)) > 0) {
            if (out.size() + n > MAX_IMPORT) {
                return null;
            }
            out.write(buf, 0, n);
        }
        return out.toByteArray();
    }

    private void loadDeviceKey() {
        try {
            String key = client.service() == null ? null : client.service().getDevicePublicKey();
            deviceKey.setText(key == null ? "—" : key);
        } catch (RemoteException e) {
            deviceKey.setText("—");
        }
    }

    private void copyKey() {
        CharSequence key = deviceKey.getText();
        if (key.length() > 2) {
            getSystemService(ClipboardManager.class).setPrimaryClip(ClipData.newPlainText("wg", key));
            Toast.makeText(this, R.string.device_key_copied, Toast.LENGTH_SHORT).show();
        }
    }
}
