// SPDX-License-Identifier: GPL-3.0-or-later
package com.neomambi.unbound.mesh;

import android.Manifest;
import android.app.Activity;
import android.app.AlertDialog;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Intent;
import android.graphics.Bitmap;
import android.graphics.ImageDecoder;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.text.format.DateFormat;
import android.text.format.Formatter;
import android.view.View;
import android.widget.Button;
import android.widget.EditText;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.Switch;
import android.widget.TextView;
import android.widget.Toast;

import com.neomambi.unbound.common.IUnboundMesh;
import com.neomambi.unbound.meshcore.MeshNode;
import com.neomambi.unbound.meshcore.MeshNodeApi;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.util.ArrayList;
import java.util.List;

/**
 * Pantalla principal de mensajes locales: tarjeta propia, contactos
 * verificados en persona, consentimiento de reenvío y cola (§6).
 */
public final class MeshActivity extends Activity {

    private static final int REQ_PERMISSIONS = 1;
    private static final int REQ_IMAGE = 2;
    private static final long RELAY_QUOTA = 2L * 1024 * 1024;
    private static final long RELAY_DURATION = 24L * 3600 * 1000;
    private static final long DISCOVERY_DURATION = 10L * 60 * 1000;

    private final Handler main = new Handler(Looper.getMainLooper());
    private TextView status;
    private TextView fingerprint;
    private LinearLayout contacts;
    /**
     * Lista de contactos ya mostrada: solo se rehace si cambia. Rehacerla en
     * cada lectura (cada 2 s) quitaba la fila bajo el dedo y cortaba la
     * pulsación larga de revocar.
     */
    private String shownContacts;
    private Switch relay;
    private TextView queue;
    private Button discovery;
    private boolean updating;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        setContentView(R.layout.activity_mesh);
        status = findViewById(R.id.status);
        fingerprint = findViewById(R.id.fingerprint);
        contacts = findViewById(R.id.contacts);
        relay = findViewById(R.id.relay);
        queue = findViewById(R.id.queue);
        discovery = findViewById(R.id.discovery);
        ((TextView) findViewById(R.id.relay_text)).setText(
                getString(R.string.relay_text, Formatter.formatShortFileSize(this, RELAY_QUOTA)));

        findViewById(R.id.show_qr).setOnClickListener(v -> showQr());
        findViewById(R.id.copy_card).setOnClickListener(v -> copyCard());
        findViewById(R.id.add_image).setOnClickListener(v -> pickImage());
        findViewById(R.id.add_text).setOnClickListener(v -> pasteCard());
        findViewById(R.id.purge).setOnClickListener(v -> confirmPurge());
        discovery.setOnClickListener(v -> {
            MeshService s = MeshService.instance();
            if (s != null && s.node() != null) {
                // El servicio recuerda el plazo: sobrevive a rotar la pantalla.
                s.discover(System.currentTimeMillis() + DISCOVERY_DURATION);
                refresh();
            }
        });
        relay.setOnCheckedChangeListener((b, checked) -> {
            MeshNodeApi n = node();
            if (n != null && !updating) {
                n.allowRelay(checked, RELAY_QUOTA, System.currentTimeMillis() + RELAY_DURATION);
                refresh();
            }
        });

        requestNeeded();
        MeshService.start(this);
    }

    @Override
    protected void onResume() {
        super.onResume();
        main.post(poll);
    }

    @Override
    protected void onPause() {
        main.removeCallbacks(poll);
        super.onPause();
    }

    private final Runnable poll = new Runnable() {
        @Override
        public void run() {
            refresh();
            main.postDelayed(this, 2_000);
        }
    };

    private MeshNodeApi node() {
        MeshService s = MeshService.instance();
        return s == null ? null : s.node();
    }

    // ------------------------------------------------------------ permisos

    private void requestNeeded() {
        List<String> perms = new ArrayList<>();
        if (Build.VERSION.SDK_INT >= 31) {
            perms.add(Manifest.permission.BLUETOOTH_SCAN);
            perms.add(Manifest.permission.BLUETOOTH_CONNECT);
            perms.add(Manifest.permission.BLUETOOTH_ADVERTISE);
        } else {
            perms.add(Manifest.permission.ACCESS_FINE_LOCATION);
        }
        if (Build.VERSION.SDK_INT >= 33) {
            perms.add(Manifest.permission.POST_NOTIFICATIONS);
        }
        List<String> missing = new ArrayList<>();
        for (String p : perms) {
            if (checkSelfPermission(p) != android.content.pm.PackageManager.PERMISSION_GRANTED) {
                missing.add(p);
            }
        }
        if (!missing.isEmpty()) {
            requestPermissions(missing.toArray(new String[0]), REQ_PERMISSIONS);
        }
    }

    @Override
    public void onRequestPermissionsResult(int requestCode, String[] permissions, int[] grantResults) {
        MeshService s = MeshService.instance();
        if (s != null) {
            s.restartTransports();
        }
        MeshService.start(this); // pasa a primer plano si ya hay permisos
        refresh();
    }

    // ------------------------------------------------------------ estado

    private void refresh() {
        MeshNodeApi n = node();
        if (n == null) {
            status.setText(R.string.service_unavailable);
            return;
        }
        status.setText(BleTransport.hasPermissions(this) ? "" : getString(R.string.permissions_needed));
        status.setVisibility(status.getText().length() == 0 ? View.GONE : View.VISIBLE);
        fingerprint.setText(getString(R.string.fingerprint, group(n.fingerprint())));

        MeshNode.QueueStats q = n.queueStats();
        updating = true;
        relay.setChecked(q.relaying);
        updating = false;
        queue.setText(getString(R.string.queue, q.ownItems, q.relayItems,
                Formatter.formatShortFileSize(this, q.totalBytes)));
        long until = MeshService.instance() == null ? 0 : MeshService.instance().discoveryUntil();
        if (n.isDiscoveryActive() && until > System.currentTimeMillis()) {
            discovery.setText(getString(R.string.discovery_active,
                    DateFormat.getTimeFormat(this).format(until)));
        } else {
            discovery.setText(R.string.discovery);
        }
        renderContacts(n.listContactsJson());
    }

    /** Huella en grupos de 4 para compararla en voz alta. */
    static String group(String hex) {
        StringBuilder b = new StringBuilder();
        for (int i = 0; i < hex.length(); i += 4) {
            if (i > 0) {
                b.append(i % 32 == 0 ? '\n' : ' ');
            }
            b.append(hex, i, Math.min(hex.length(), i + 4));
        }
        return b.toString();
    }

    private void renderContacts(String json) {
        if (json != null && json.equals(shownContacts)) {
            return;
        }
        shownContacts = json;
        contacts.removeAllViews();
        JSONArray a;
        try {
            a = new JSONArray(json);
        } catch (JSONException e) {
            return;
        }
        if (a.length() == 0) {
            TextView t = new TextView(this);
            t.setText(R.string.no_contacts);
            contacts.addView(t);
            return;
        }
        for (int i = 0; i < a.length(); i++) {
            JSONObject c = a.optJSONObject(i);
            if (c == null) {
                continue;
            }
            String id = c.optString("id");
            String nick = c.optString("nickname");
            boolean changed = "IDENTITY_CHANGED".equals(c.optString("status"));
            TextView t = new TextView(this);
            t.setPadding(0, 24, 0, 24);
            t.setTextAppearance(android.R.style.TextAppearance_Medium);
            t.setText(changed ? getString(R.string.contact_line, nick, getString(R.string.identity_changed))
                    : getString(R.string.contact_line, nick,
                    getString(c.optBoolean("present") ? R.string.present : R.string.absent)));
            t.setOnClickListener(v -> {
                if (changed) {
                    confirmIdentity(id, nick, c.optString("pendingFingerprint"));
                } else {
                    startActivity(new Intent(this, ConversationActivity.class)
                            .putExtra(ConversationActivity.EXTRA_CONTACT, id)
                            .putExtra(ConversationActivity.EXTRA_NICK, nick));
                }
            });
            t.setOnLongClickListener(v -> {
                confirmRevoke(id, nick);
                return true;
            });
            contacts.addView(t);
        }
    }

    // ------------------------------------------------------------ tarjetas

    private void showQr() {
        MeshNodeApi n = node();
        if (n == null) {
            return;
        }
        Bitmap qr = Qr.encode(n.getIdentityUrl(), 720);
        ImageView iv = new ImageView(this);
        iv.setImageBitmap(qr);
        iv.setAdjustViewBounds(true);
        iv.setPadding(32, 32, 32, 32);
        new AlertDialog.Builder(this)
                .setTitle(R.string.my_card)
                .setMessage(getString(R.string.fingerprint, group(n.fingerprint())))
                .setView(iv)
                .setPositiveButton(R.string.ok, null)
                .show();
    }

    private void copyCard() {
        MeshNodeApi n = node();
        if (n == null) {
            return;
        }
        ClipData clip = ClipData.newPlainText(getString(R.string.my_card), n.getIdentityUrl());
        if (Build.VERSION.SDK_INT >= 33) {
            android.os.PersistableBundle extras = new android.os.PersistableBundle();
            extras.putBoolean("android.content.extra.IS_SENSITIVE", false);
            clip.getDescription().setExtras(extras);
        }
        getSystemService(ClipboardManager.class).setPrimaryClip(clip);
    }

    private void pickImage() {
        Intent i = new Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType("image/*");
        startActivityForResult(i, REQ_IMAGE);
    }

    @Override
    protected void onActivityResult(int requestCode, int resultCode, Intent data) {
        if (requestCode != REQ_IMAGE || resultCode != RESULT_OK || data == null || data.getData() == null) {
            return;
        }
        Uri uri = data.getData();
        // Decodificar fuera del hilo principal: en un teléfono de 2 GB una foto
        // grande tarda lo bastante como para congelar la interfaz.
        new Thread(() -> {
            String text = decodeQr(uri);
            runOnUiThread(() -> {
                if (isFinishing() || isDestroyed()) {
                    return;
                }
                if (text == null) {
                    Toast.makeText(this, R.string.no_qr, Toast.LENGTH_LONG).show();
                } else {
                    add(text, false);
                }
            });
        }, "unbound-qr").start();
    }

    private String decodeQr(Uri uri) {
        try {
            return Qr.decode(decodeImage(uri));
        } catch (Exception ignored) {
            return null; // imagen ilegible
        }
    }

    /** Imagen reducida a ≤ 2000 px para no agotar memoria en teléfonos de 2 GB. */
    private Bitmap decodeImage(Uri uri) throws java.io.IOException {
        if (Build.VERSION.SDK_INT >= 28) {
            return ImageDecoder.decodeBitmap(ImageDecoder.createSource(getContentResolver(), uri),
                    (decoder, info, src) -> {
                        decoder.setAllocator(ImageDecoder.ALLOCATOR_SOFTWARE);
                        int max = Math.max(info.getSize().getWidth(), info.getSize().getHeight());
                        if (max > 2000) {
                            decoder.setTargetSampleSize(max / 2000 + 1);
                        }
                    });
        }
        android.graphics.BitmapFactory.Options o = new android.graphics.BitmapFactory.Options();
        o.inJustDecodeBounds = true;
        try (java.io.InputStream in = getContentResolver().openInputStream(uri)) {
            android.graphics.BitmapFactory.decodeStream(in, null, o);
        }
        int max = Math.max(o.outWidth, o.outHeight);
        o = new android.graphics.BitmapFactory.Options();
        o.inSampleSize = max > 2000 ? max / 2000 + 1 : 1;
        try (java.io.InputStream in = getContentResolver().openInputStream(uri)) {
            return android.graphics.BitmapFactory.decodeStream(in, null, o);
        }
    }

    private void pasteCard() {
        EditText e = new EditText(this);
        e.setHint(R.string.paste_hint);
        e.setSingleLine(false);
        ClipboardManager cm = getSystemService(ClipboardManager.class);
        if (cm.hasPrimaryClip() && cm.getPrimaryClip().getItemCount() > 0) {
            CharSequence t = cm.getPrimaryClip().getItemAt(0).getText();
            if (t != null && t.toString().startsWith("neomambi://contact")) {
                e.setText(t);
            }
        }
        new AlertDialog.Builder(this)
                .setTitle(R.string.add_from_text)
                .setView(e)
                .setPositiveButton(R.string.ok, (d, w) -> add(e.getText().toString().trim(), false))
                .setNegativeButton(R.string.cancel, null)
                .show();
    }

    private void add(String url, boolean asNew) {
        MeshNodeApi n = node();
        if (n == null) {
            return;
        }
        int before = contactCount(n);
        int r = asNew ? n.addContactAsNew(url) : n.addContact(url);
        int msg;
        switch (r) {
            case IUnboundMesh.ADD_OK:
                msg = R.string.added;
                break;
            case IUnboundMesh.ADD_ALREADY_KNOWN:
                msg = R.string.add_known;
                break;
            case IUnboundMesh.ADD_KEY_CHANGED:
                // Puede ser la misma persona con claves nuevas u otra con el
                // mismo nombre: se pregunta antes de tocar el contacto existente.
                new AlertDialog.Builder(this)
                        .setMessage(getString(R.string.add_key_changed) + "\n\n" + getString(R.string.add_same_name))
                        .setPositiveButton(R.string.add_as_new, (d, w) -> add(url, true))
                        .setNegativeButton(R.string.cancel, null)
                        .show();
                refresh();
                return;
            case IUnboundMesh.ADD_SELF:
                msg = R.string.add_self;
                break;
            default:
                msg = R.string.add_invalid;
        }
        Toast.makeText(this, msg, Toast.LENGTH_LONG).show();
        if (contactCount(n) != before) {
            refresh();
        }
    }

    private static int contactCount(MeshNodeApi n) {
        try {
            return new JSONArray(n.listContactsJson()).length();
        } catch (JSONException e) {
            return 0;
        }
    }

    // ------------------------------------------------------------ confirmaciones

    private void confirmIdentity(String id, String nick, String newFingerprint) {
        new AlertDialog.Builder(this)
                .setTitle(R.string.confirm_identity)
                .setMessage(getString(R.string.confirm_identity_text, nick, group(newFingerprint)))
                .setPositiveButton(R.string.confirm_identity, (d, w) -> {
                    MeshNodeApi n = node();
                    if (n != null) {
                        n.confirmIdentityChange(id);
                        refresh();
                    }
                })
                .setNegativeButton(R.string.cancel, null)
                .show();
    }

    private void confirmRevoke(String id, String nick) {
        new AlertDialog.Builder(this)
                .setMessage(getString(R.string.revoke_confirm, nick))
                .setPositiveButton(R.string.revoke, (d, w) -> {
                    MeshService s = MeshService.instance();
                    if (s != null && s.node() != null) {
                        s.revoke(id);
                        refresh();
                    }
                })
                .setNegativeButton(R.string.cancel, null)
                .show();
    }

    private void confirmPurge() {
        new AlertDialog.Builder(this)
                .setMessage(R.string.purge_confirm)
                .setPositiveButton(R.string.yes, (d, w) -> {
                    MeshNodeApi n = node();
                    if (n != null) {
                        n.purgeQueue();
                        refresh();
                    }
                })
                .setNegativeButton(R.string.cancel, null)
                .show();
    }
}
