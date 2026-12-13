package com.neomambi.unbound.settings;

import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.content.ServiceConnection;
import android.os.Handler;
import android.os.IBinder;
import android.os.Looper;
import android.os.RemoteException;
import android.text.format.Formatter;
import android.view.ViewGroup;
import android.widget.Button;
import android.widget.TextView;

import com.neomambi.unbound.common.IUnboundMesh;
import com.neomambi.unbound.common.Unbound;

import org.json.JSONArray;
import org.json.JSONObject;

/**
 * Sección de malla local en Ajustes: estado de la cola, reenvío y contactos,
 * leído del servicio UnboundMesh por su contrato AIDL versionado. La gestión
 * (contactos, mensajes, consentimiento) se hace en la app de mensajes locales.
 */
final class MeshSection {

    private final Context context;
    private final ViewGroup container;
    private final Handler main = new Handler(Looper.getMainLooper());
    private final TextView summary;
    private final Button open;
    private IUnboundMesh mesh;
    private boolean bound;

    MeshSection(Context context, ViewGroup container) {
        this.context = context;
        this.container = container;
        summary = new TextView(context);
        open = new Button(context);
        open.setText(R.string.mesh_open);
        open.setOnClickListener(v -> {
            Intent i = context.getPackageManager().getLaunchIntentForPackage(Unbound.PKG_MESH);
            if (i != null) {
                context.startActivity(i);
            }
        });
    }

    void bind() {
        container.removeAllViews();
        container.addView(summary);
        container.addView(open);
        summary.setText(R.string.mesh_unavailable);
        open.setEnabled(context.getPackageManager().getLaunchIntentForPackage(Unbound.PKG_MESH) != null);
        Intent i = new Intent(Unbound.ACTION_BIND_MESH).setPackage(Unbound.PKG_MESH);
        try {
            bound = context.bindService(i, connection, Context.BIND_AUTO_CREATE);
        } catch (SecurityException e) {
            bound = false;
        }
        main.post(poll);
    }

    void unbind() {
        main.removeCallbacks(poll);
        if (bound) {
            context.unbindService(connection);
            bound = false;
        }
        mesh = null;
        container.removeAllViews();
    }

    private final ServiceConnection connection = new ServiceConnection() {
        @Override
        public void onServiceConnected(ComponentName name, IBinder service) {
            mesh = IUnboundMesh.Stub.asInterface(service);
            refresh();
        }

        @Override
        public void onServiceDisconnected(ComponentName name) {
            mesh = null;
            summary.setText(R.string.mesh_unavailable);
        }
    };

    private final Runnable poll = new Runnable() {
        @Override
        public void run() {
            refresh();
            main.postDelayed(this, 3_000);
        }
    };

    private void refresh() {
        IUnboundMesh m = mesh;
        if (m == null) {
            return;
        }
        try {
            if (m.getApiVersion() < 1) {
                summary.setText(R.string.mesh_unavailable);
                return;
            }
            JSONObject q = new JSONObject(m.getQueueStatsJson());
            int contacts = new JSONArray(m.listContactsJson()).length();
            summary.setText(context.getString(R.string.mesh_summary, contacts,
                    q.optInt("ownItems"), q.optInt("relayItems"),
                    Formatter.formatShortFileSize(context, q.optLong("totalBytes")),
                    context.getString(q.optBoolean("relaying") ? R.string.mesh_relay_on : R.string.mesh_relay_off)));
        } catch (RemoteException | RuntimeException | org.json.JSONException e) {
            summary.setText(R.string.mesh_unavailable);
        }
    }
}
