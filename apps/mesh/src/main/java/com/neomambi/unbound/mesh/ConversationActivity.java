// SPDX-License-Identifier: GPL-3.0-or-later
package com.neomambi.unbound.mesh;

import android.app.Activity;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.text.format.DateFormat;
import android.widget.ArrayAdapter;
import android.widget.EditText;
import android.widget.ListView;
import android.widget.Spinner;
import android.widget.Toast;

import com.neomambi.unbound.common.IUnboundMesh;
import com.neomambi.unbound.meshcore.MeshException;

import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;

/** Conversación con un contacto verificado. Muestra el estado real de cada mensaje. */
public final class ConversationActivity extends Activity {

    static final String EXTRA_CONTACT = "contact";
    static final String EXTRA_NICK = "nick";
    private static final long[] TTL = {3_600_000L, 6 * 3_600_000L, IUnboundMesh.MAX_TTL_MILLIS};

    private final Handler main = new Handler(Looper.getMainLooper());
    private String contact;
    private String nick;
    private ArrayAdapter<String> adapter;
    private EditText input;
    private Spinner ttl;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        contact = getIntent().getStringExtra(EXTRA_CONTACT);
        nick = getIntent().getStringExtra(EXTRA_NICK);
        if (contact == null) {
            finish();
            return;
        }
        setTitle(nick);
        setContentView(R.layout.activity_conversation);
        adapter = new ArrayAdapter<>(this, android.R.layout.simple_list_item_1, new ArrayList<>());
        ((ListView) findViewById(R.id.messages)).setAdapter(adapter);
        input = findViewById(R.id.input);
        ttl = findViewById(R.id.ttl);
        ArrayAdapter<String> ttls = new ArrayAdapter<>(this, android.R.layout.simple_spinner_item,
                new String[] {getString(R.string.ttl_1h), getString(R.string.ttl_6h), getString(R.string.ttl_24h)});
        ttls.setDropDownViewResource(android.R.layout.simple_spinner_dropdown_item);
        ttl.setAdapter(ttls);
        ttl.setSelection(2);
        findViewById(R.id.send).setOnClickListener(v -> send());
    }

    @Override
    protected void onResume() {
        super.onResume();
        MeshService s = MeshService.instance();
        if (s != null) {
            s.log().setOnChange(() -> main.post(this::refresh));
        }
        main.post(poll);
    }

    @Override
    protected void onPause() {
        main.removeCallbacks(poll);
        MeshService s = MeshService.instance();
        if (s != null) {
            s.log().setOnChange(null);
        }
        super.onPause();
    }

    private final Runnable poll = new Runnable() {
        @Override
        public void run() {
            refresh();
            main.postDelayed(this, 3_000);
        }
    };

    private void refresh() {
        MeshService s = MeshService.instance();
        if (s == null) {
            return;
        }
        List<String> rows = new ArrayList<>();
        for (MessageLog.Entry e : s.log().entries(contact)) {
            String time = DateFormat.getTimeFormat(this).format(e.at);
            if (e.outgoing) {
                rows.add(time + " · Tú: " + e.text + "\n    " + getString(stateLabel(e.state)));
            } else {
                rows.add(time + " · " + nick + ": " + e.text);
            }
        }
        adapter.clear();
        adapter.addAll(rows);
    }

    static int stateLabel(int state) {
        switch (state) {
            case IUnboundMesh.STATE_QUEUED:
                return R.string.state_queued;
            case IUnboundMesh.STATE_RELAY_ACCEPTED:
                return R.string.state_relay;
            case IUnboundMesh.STATE_DELIVERED:
                return R.string.state_delivered;
            case IUnboundMesh.STATE_EXPIRED:
                return R.string.state_expired;
            case IUnboundMesh.STATE_REJECTED:
                return R.string.state_rejected;
            default:
                return R.string.state_unknown;
        }
    }

    private void send() {
        String text = input.getText().toString().trim();
        if (text.isEmpty()) {
            return;
        }
        byte[] body = text.getBytes(StandardCharsets.UTF_8);
        if (body.length > IUnboundMesh.MAX_BODY_BYTES) {
            Toast.makeText(this, R.string.too_long, Toast.LENGTH_LONG).show();
            return;
        }
        MeshService s = MeshService.instance();
        if (s == null || s.node() == null) {
            Toast.makeText(this, R.string.service_unavailable, Toast.LENGTH_LONG).show();
            return;
        }
        try {
            String id = s.node().sendLocal(contact, body, TTL[ttl.getSelectedItemPosition()]);
            s.log().outgoing(contact, id, body, System.currentTimeMillis());
            s.log().state(id, s.node().getMessageState(id));
            input.setText("");
            refresh();
        } catch (MeshException e) {
            Toast.makeText(this, getString(R.string.send_error, e.reason.name()), Toast.LENGTH_LONG).show();
        }
    }
}
