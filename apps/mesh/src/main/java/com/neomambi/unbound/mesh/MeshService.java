// SPDX-License-Identifier: GPL-3.0-or-later
package com.neomambi.unbound.mesh;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.Service;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.content.pm.PackageManager;
import android.content.pm.ServiceInfo;
import android.os.BatteryManager;
import android.os.Binder;
import android.os.Build;
import android.os.Handler;
import android.os.HandlerThread;
import android.os.IBinder;
import android.os.Looper;
import android.os.ParcelFileDescriptor;
import android.os.Process;
import android.os.RemoteCallbackList;
import android.os.RemoteException;
import android.util.Log;

import com.neomambi.unbound.common.IUnboundMesh;
import com.neomambi.unbound.common.IUnboundMeshListener;
import com.neomambi.unbound.common.IUnboundTunnel;
import com.neomambi.unbound.common.ServiceLink;
import com.neomambi.unbound.common.Unbound;
import com.neomambi.unbound.mesh.ui.MeshUiActivity;
import com.neomambi.unbound.meshcore.BleLinkTable;
import com.neomambi.unbound.meshcore.BleLinks;
import com.neomambi.unbound.meshcore.MeshConfig;
import com.neomambi.unbound.meshcore.MeshException;
import com.neomambi.unbound.meshcore.MeshListener;
import com.neomambi.unbound.meshcore.MeshNode;
import com.neomambi.unbound.meshcore.MeshNodeApi;
import com.neomambi.unbound.meshcore.MessageHistory;
import com.neomambi.unbound.meshcore.NativeBleLinks;
import com.neomambi.unbound.meshcore.NativeEgress;
import com.neomambi.unbound.meshcore.NativeMeshNode;
import com.neomambi.unbound.meshcore.NativeMessageLog;
import com.neomambi.unbound.meshcore.NativeServiceRules;
import com.neomambi.unbound.meshcore.ServiceRuleSet;
import com.neomambi.unbound.meshcore.ServiceRules;
import com.neomambi.unbound.meshcore.crypto.RandomSource;
import com.neomambi.unbound.meshcore.store.FileStore;
import com.neomambi.unbound.meshcore.transport.Link;
import com.neomambi.unbound.meshcore.transport.Transport;
import com.neomambi.unbound.meshcore.transport.TransportListener;
import com.neomambi.unbound.meshcore.util.Clock;

import org.json.JSONException;
import org.json.JSONObject;

import java.io.File;
import java.io.IOException;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.RejectedExecutionException;

/**
 * Servicio de malla local (§6). Una instancia por usuario o perfil: identidad,
 * contactos, cola e historial viven en el almacenamiento cifrado por
 * credenciales de ese usuario, sin copia de seguridad.
 *
 * Transportes: BLE compatible con Neo Mambí Mesh Chat y, solo en la variante
 * debug, el adaptador TCP de laboratorio (tests/lab/mesh_linksim.py).
 * Sin permiso INTERNET en la variante de distribución.
 */
public final class MeshService extends Service {

    static final String TAG = "UnboundMesh";
    private static final String CHANNEL = "mesh";
    private static final int NOTIFICATION_ID = 1;
    private static final long TICK_MS = 2_000L;

    private static volatile MeshService instance;

    private HandlerThread thread;
    private Handler handler;
    private MeshNodeApi node;
    private MessageHistory log;
    /** Reglas del servicio: en Rust con el protocolo en Rust (antes de enlazar). */
    private volatile ServiceRuleSet rules = ServiceRules.JAVA;
    private final List<Transport> transports = new ArrayList<>();
    private BleTransport ble;
    /** Solo en el hilo de la malla. */
    private boolean nodeClosed;
    private final RemoteCallbackList<IUnboundMeshListener> listeners = new RemoteCallbackList<>();
    private boolean foreground;
    /** Hasta cuándo se pidió ser visible (0 si nunca): lo muestran las pantallas. */
    private volatile long discoveryUntil;
    /**
     * Salida a Internet por la malla (docs/SALIDA-MALLA.md); solo con el protocolo
     * en Rust, que tiene la identidad y los contactos. null si no hay.
     */
    private volatile NativeEgress egress;
    /** Enlaces vivos, para las tramas de la salida. Solo en el hilo de la malla. */
    private final Map<String, Link> links = new HashMap<>();
    /** El túnel, para hacer de pasarela y avisarle de los enlaces. */
    private ServiceLink<IUnboundTunnel> tunnel;
    /** Avisos al túnel, en orden y fuera del hilo de la malla. */
    private final ExecutorService tunnelCalls = Executors.newSingleThreadExecutor();

    /**
     * Arranca el servicio. En primer plano solo si el sistema lo admitirá
     * (tipo connectedDevice exige permiso de dispositivos cercanos); si no,
     * startForegroundService acabaría cerrando la app.
     */
    static void start(Context c) {
        Intent i = new Intent(c, MeshService.class);
        if (BleTransport.hasPermissions(c)) {
            c.startForegroundService(i);
        } else {
            c.startService(i);
        }
    }

    static MeshService instance() {
        return instance;
    }

    MeshNodeApi node() {
        return node;
    }

    /** Salida por la malla, o null sin el protocolo en Rust; la usa LabMeshActivity. */
    NativeEgress egress() {
        return egress;
    }

    /** Historial (en Rust con el protocolo en Rust); lo usa LabMeshActivity. */
    MessageHistory log() {
        return log;
    }

    /** Descubrimiento hasta {@code until}: lo pide la pantalla y lo recuerda el servicio. */
    void discover(long until) {
        discoveryUntil = until;
        node.setDiscoveryEnabled(true, until);
    }

    long discoveryUntil() {
        return discoveryUntil;
    }

    /** Revoca el contacto y borra su historial. */
    void revoke(String contactId) {
        node.revokePeer(contactId);
        log.forget(contactId);
    }

    /** Tras pedir permisos (concedidos o no), como onRequestPermissionsResult. */
    void onPermissionsChanged() {
        restartTransports();
        if (BleTransport.hasPermissions(this)) {
            new Handler(Looper.getMainLooper()).post(this::goForeground);
        }
    }

    String statusJson() {
        try {
            return new JSONObject()
                    .put("permissions", BleTransport.hasPermissions(this))
                    .put("discoveryActive", node.isDiscoveryActive())
                    .put("discoveryUntil", discoveryUntil)
                    .toString();
        } catch (JSONException e) {
            return "{}";
        }
    }

    // ------------------------------------------------------------ ciclo de vida

    @Override
    public void onCreate() {
        super.onCreate();
        thread = new HandlerThread("unbound-mesh");
        thread.start();
        handler = new Handler(thread.getLooper());
        try {
            File dir = new File(getNoBackupFilesDir(), "mesh");
            MeshConfig cfg = new MeshConfig();
            String nick = LabTransports.nickname(this);
            if (nick != null) {
                cfg.nickname(nick);
            }
            // Protocolo en Rust (libunbound_mesh) o en Java, con la misma API y
            // los mismos ficheros: -Punbound.nativeMesh=true.
            FileStore store = new FileStore(dir.toPath());
            node = BuildConfig.NATIVE_MESH && NativeMeshNode.isAvailable()
                    ? new NativeMeshNode(cfg, store, Clock.SYSTEM, RandomSource.secure())
                    : new MeshNode(cfg, store, Clock.SYSTEM, RandomSource.secure());
            Log.i(TAG, "protocolo de malla " + (node instanceof NativeMeshNode ? "rust" : "java"));
            // Las reglas del servicio van con el protocolo, en la misma biblioteca.
            rules = node instanceof NativeMeshNode ? NativeServiceRules.RUST : ServiceRules.JAVA;
            Log.i(TAG, "reglas del servicio " + (rules == NativeServiceRules.RUST ? "rust" : "java"));
            // El historial va con el protocolo: en Rust si el nodo es el de
            // Rust. Los dos leen y escriben los mismos ficheros.
            File history = new File(getNoBackupFilesDir(), "history");
            log = node instanceof NativeMeshNode ? new NativeMessageLog(history) : new MessageLog(history);
            Log.i(TAG, "historial " + (log instanceof NativeMessageLog ? "rust" : "java"));
        } catch (IOException e) {
            Log.e(TAG, "no se pudo abrir el almacén de la malla");
            node = null;
            return;
        }
        node.addListener(bridge);
        if (node instanceof NativeMeshNode) {
            try {
                egress = new NativeEgress((NativeMeshNode) node, egressHost);
                tunnel = new ServiceLink<>(this, Unbound.ACTION_BIND_TUNNEL, Unbound.PKG_TUNNEL,
                        IUnboundTunnel.Stub::asInterface);
            } catch (RuntimeException e) {
                Log.w(TAG, "sin salida por la malla: " + e.getClass().getSimpleName());
            }
        }
        List<Transport> lab = LabTransports.create(this, handler);
        // En laboratorio el simulador impone la topología (nunca A–C): BLE
        // (netsim une a todos los emuladores) solo si lab.json lo pide.
        if (lab.isEmpty() || LabTransports.bleAllowed(this)) {
            BleLinks links = node instanceof NativeMeshNode ? new NativeBleLinks() : new BleLinkTable();
            Log.i(TAG, "transporte Bluetooth " + (links instanceof NativeBleLinks ? "rust" : "java"));
            ble = new BleTransport(this, handler, links);
            transports.add(ble);
        }
        transports.addAll(lab);
        for (Transport t : transports) {
            t.start(gate);
        }
        registerReceiver(battery, new IntentFilter(Intent.ACTION_BATTERY_CHANGED));
        handler.postDelayed(tick, TICK_MS);
        instance = this;
    }

    @Override
    public int onStartCommand(Intent intent, int flags, int startId) {
        if (BleTransport.hasPermissions(this)) {
            goForeground();
        }
        return START_STICKY;
    }

    @Override
    public IBinder onBind(Intent intent) {
        return binder;
    }

    @Override
    public void onDestroy() {
        instance = null;
        handler.removeCallbacks(tick);
        if (node != null) {
            try {
                unregisterReceiver(battery);
            } catch (IllegalArgumentException ignored) {
                // no registrado
            }
            node.shutdown();
            NativeEgress e = egress;
            egress = null;
            if (e != null) {
                e.close();
            }
            tunnelCalls.shutdownNow();
            if (tunnel != null) {
                tunnel.close();
            }
            for (Transport t : transports) {
                t.stop();
            }
            if (ble != null) {
                ble.release();
            }
            // Los enlaces caen en el hilo de la malla y avisan al nodo: se
            // cierra en ese hilo, cuando ya no quede ninguno.
            handler.post(() -> {
                nodeClosed = true;
                node.close();
                log.close();
            });
        }
        listeners.kill();
        thread.quitSafely();
        super.onDestroy();
    }

    /** Reinicia los transportes, p. ej. tras conceder permisos o encender Bluetooth. */
    void restartTransports() {
        handler.post(() -> {
            for (Transport t : transports) {
                t.stop();
                t.start(gate);
            }
        });
    }

    private void goForeground() {
        if (foreground || node == null) {
            return;
        }
        NotificationManager nm = getSystemService(NotificationManager.class);
        nm.createNotificationChannel(new NotificationChannel(CHANNEL, getString(R.string.notif_channel),
                NotificationManager.IMPORTANCE_LOW));
        try {
            if (Build.VERSION.SDK_INT >= 29) {
                startForeground(NOTIFICATION_ID, notification(),
                        ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE);
            } else {
                startForeground(NOTIFICATION_ID, notification());
            }
            foreground = true;
        } catch (RuntimeException e) {
            // Sin permisos de dispositivos cercanos el sistema no admite el tipo
            // connectedDevice: el servicio sigue mientras haya clientes enlazados.
            Log.w(TAG, "sin servicio en primer plano: " + e.getClass().getSimpleName());
        }
    }

    private Notification notification() {
        MeshNode.QueueStats q = node.queueStats();
        PendingIntent open = PendingIntent.getActivity(this, 0, new Intent(this, MeshUiActivity.class),
                PendingIntent.FLAG_IMMUTABLE);
        return new Notification.Builder(this, CHANNEL)
                .setSmallIcon(R.drawable.ic_mesh)
                .setContentTitle(getString(R.string.notif_title))
                .setContentText(getString(R.string.notif_text, q.ownItems, q.relayItems,
                        getString(q.relaying ? R.string.on : R.string.off)))
                .setContentIntent(open)
                .setOngoing(true)
                .setShowWhen(false)
                .build();
    }

    /**
     * Lo que los transportes entregan al nodo, en el hilo de la malla. Al
     * terminar el servicio aún pueden avisar de una caída; el nodo cerrado
     * lanzaría IllegalStateException.
     */
    private final TransportListener gate = new TransportListener() {
        @Override
        public void onLinkUp(Link link) {
            if (!nodeClosed) {
                links.put(link.id(), link);
                NativeEgress e = egress;
                if (e != null && e.linkUp(link.id(), link.maxFrameSize())) {
                    tellTunnel();
                }
                node.onLinkUp(link);
            }
        }

        @Override
        public void onLinkDown(String linkId) {
            if (!nodeClosed) {
                links.remove(linkId);
                NativeEgress e = egress;
                if (e != null) {
                    e.linkDown(linkId);
                    tellTunnel();
                }
                node.onLinkDown(linkId);
            }
        }

        @Override
        public void onFrame(String linkId, byte[] frame) {
            if (!nodeClosed) {
                // Las tramas de la salida (0xE6) no son del protocolo de la malla.
                NativeEgress e = egress;
                if (e != null && e.onFrame(linkId, frame)) {
                    return;
                }
                node.onFrame(linkId, frame);
            }
        }
    };

    /**
     * Los enlaces de la salida cambiaron: el túnel los vuelve a contar si sale
     * por la malla (sin ninguno, deja de contarla como red).
     */
    private void tellTunnel() {
        ServiceLink<IUnboundTunnel> link = tunnel;
        if (link == null) {
            return;
        }
        try {
            tunnelCalls.execute(() -> {
                try {
                    IUnboundTunnel t = link.get(5000);
                    if (t != null && t.getApiVersion() >= 4) {
                        t.meshEgressChanged();
                    }
                } catch (RemoteException | RuntimeException ignored) {
                    // sin túnel: los cuenta al arrancar
                }
            });
        } catch (RejectedExecutionException ignored) {
            // el servicio se detiene
        }
    }

    /** Lo que pide la salida por la malla, desde sus hilos. */
    private final NativeEgress.Host egressHost = new NativeEgress.Host() {
        @Override
        public void send(String linkId, byte[] frame) {
            // Los enlaces se usan en el hilo de la malla; la cola conserva el orden.
            handler.post(() -> {
                Link l = links.get(linkId);
                if (l != null) {
                    l.send(frame);
                }
            });
        }

        @Override
        public int relay(int fd, String ip, int port) {
            try (ParcelFileDescriptor pfd = ParcelFileDescriptor.adoptFd(fd)) {
                ServiceLink<IUnboundTunnel> link = tunnel;
                IUnboundTunnel t = link == null ? null : link.get(5000);
                if (t == null || t.getApiVersion() < 3) {
                    return NativeEgress.NO_TOR;
                }
                int r = t.relayEgress(pfd, ip, port);
                Log.i(TAG, "salida por la malla: un contacto pidió un relé, resultado " + r);
                return r;
            } catch (RemoteException | RuntimeException | IOException e) {
                return NativeEgress.UNREACHABLE;
            }
        }
    };

    private final Runnable tick = new Runnable() {
        @Override
        public void run() {
            node.tick();
            if (foreground) {
                getSystemService(NotificationManager.class).notify(NOTIFICATION_ID, notification());
            }
            handler.postDelayed(this, TICK_MS);
        }
    };

    private final BroadcastReceiver battery = new BroadcastReceiver() {
        @Override
        public void onReceive(Context context, Intent intent) {
            int[] b = rules.battery(intent.getIntExtra(BatteryManager.EXTRA_LEVEL, -1),
                    intent.getIntExtra(BatteryManager.EXTRA_SCALE, 100),
                    intent.getIntExtra(BatteryManager.EXTRA_STATUS, -1));
            if (b != null) {
                node.setBatteryLevel(b[0], b[1] != 0);
            }
        }
    };

    // ------------------------------------------------------------ avisos

    private final MeshListener bridge = new MeshListener() {
        @Override
        public void onMessage(String contactId, String messageId, byte[] body, long sentAtMillis) {
            log.incoming(contactId, messageId, body, sentAtMillis);
            broadcast(l -> l.onMessage(contactId, messageId, body, sentAtMillis));
        }

        @Override
        public void onMessageState(String messageId, int state) {
            log.state(messageId, state);
            broadcast(l -> l.onMessageState(messageId, state));
        }

        @Override
        public void onIdentityChanged(String contactId) {
            broadcast(l -> l.onIdentityChanged(contactId));
        }

        @Override
        public void onPublicMessage(String senderPeerIdHex, String nickname, String text) {
            broadcast(l -> l.onPublicMessage(senderPeerIdHex, nickname, text));
        }
    };

    private interface Call {
        void on(IUnboundMeshListener l) throws RemoteException;
    }

    private void broadcast(Call call) {
        synchronized (listeners) {
            int n = listeners.beginBroadcast();
            try {
                for (int i = 0; i < n; i++) {
                    try {
                        call.on(listeners.getBroadcastItem(i));
                    } catch (RemoteException ignored) {
                        // cliente desaparecido
                    }
                }
            } finally {
                listeners.finishBroadcast();
            }
        }
    }

    // ------------------------------------------------------------ binder

    /** Mismo usuario y misma firma: Ajustes y esta misma app (§4). */
    private void enforceCaller() {
        int uid = Binder.getCallingUid();
        int me = Process.myUid();
        int verdict = rules.callerVerdict(uid, me,
                () -> getPackageManager().checkSignatures(uid, me) == PackageManager.SIGNATURE_MATCH);
        if (verdict == ServiceRuleSet.CALLER_OTHER_USER) {
            throw new SecurityException("otro usuario");
        }
        if (verdict != ServiceRuleSet.CALLER_OK) {
            throw new SecurityException("firma distinta");
        }
    }

    private MeshNodeApi requireNode() {
        if (node == null) {
            throw new IllegalStateException("STORAGE: almacén no disponible");
        }
        return node;
    }

    private final IUnboundMesh.Stub binder = new IUnboundMesh.Stub() {
        @Override
        public int getApiVersion() {
            return VERSION;
        }

        @Override
        public String sendLocal(String contactId, byte[] body, long ttlMillis) {
            enforceCaller();
            if (!rules.sendArgsValid(contactId != null, body == null ? -1 : body.length, ttlMillis)) {
                throw new IllegalArgumentException("argumentos");
            }
            try {
                String id = requireNode().sendLocal(contactId, body, ttlMillis);
                log.outgoing(contactId, id, body, System.currentTimeMillis());
                log.state(id, node.getMessageState(id));
                return id;
            } catch (MeshException e) {
                if (e.reason == MeshException.Reason.INVALID_ARGUMENT) {
                    throw new IllegalArgumentException(e.getMessage());
                }
                throw new IllegalStateException(e.reason.name() + ": " + e.getMessage());
            }
        }

        @Override
        public int getMessageState(String messageId) {
            enforceCaller();
            return requireNode().getMessageState(messageId);
        }

        @Override
        public void allowRelay(boolean enabled, long quotaBytes, long expiresAtMillis) {
            enforceCaller();
            requireNode().allowRelay(enabled, quotaBytes, expiresAtMillis);
        }

        @Override
        public void revokePeer(String contactId) {
            enforceCaller();
            requireNode();
            revoke(contactId);
        }

        @Override
        public void setDiscoveryEnabled(boolean enabled, long untilMillis) {
            enforceCaller();
            requireNode();
            if (enabled) {
                discover(untilMillis);
            } else {
                discoveryUntil = 0;
                node.setDiscoveryEnabled(false, untilMillis);
            }
        }

        @Override
        public String getIdentityUrl() {
            enforceCaller();
            return requireNode().getIdentityUrl();
        }

        @Override
        public String getFingerprint() {
            enforceCaller();
            return requireNode().fingerprint();
        }

        @Override
        public int addContact(String contactUrl) {
            enforceCaller();
            return requireNode().addContact(contactUrl);
        }

        @Override
        public int addContactAsNew(String contactUrl) {
            enforceCaller();
            return requireNode().addContactAsNew(contactUrl);
        }

        @Override
        public boolean confirmIdentityChange(String contactId) {
            enforceCaller();
            return requireNode().confirmIdentityChange(contactId);
        }

        @Override
        public String listContactsJson() {
            enforceCaller();
            return requireNode().listContactsJson();
        }

        @Override
        public String getQueueStatsJson() {
            enforceCaller();
            return requireNode().queueStatsJson();
        }

        @Override
        public void purgeQueue() {
            enforceCaller();
            requireNode().purgeQueue();
        }

        @Override
        public void registerListener(IUnboundMeshListener listener) {
            enforceCaller();
            if (listener != null) {
                listeners.register(listener);
            }
        }

        @Override
        public void unregisterListener(IUnboundMeshListener listener) {
            enforceCaller();
            if (listener != null) {
                listeners.unregister(listener);
            }
        }

        @Override
        public String getConversationJson(String contactId) {
            enforceCaller();
            requireNode();
            return log.json(contactId);
        }

        @Override
        public String getStatusJson() {
            enforceCaller();
            requireNode();
            return statusJson();
        }

        @Override
        public void permissionsChanged() {
            enforceCaller();
            requireNode();
            onPermissionsChanged();
        }

        @Override
        public ParcelFileDescriptor openEgress(String ip, int port) {
            enforceCaller();
            NativeEgress e = egress;
            if (e == null) {
                return null;
            }
            int fd = e.connect(ip, port);
            if (fd < 0) {
                Log.i(TAG, "salida por la malla: sin pasarela, motivo " + -fd);
                return null;
            }
            return ParcelFileDescriptor.adoptFd(fd);
        }

        @Override
        public void allowEgress(boolean enabled, long quotaBytes, long expiresAtMillis) {
            enforceCaller();
            NativeEgress e = egress;
            if (e == null) {
                throw new IllegalStateException("UNSUPPORTED: salida por la malla solo con el protocolo en Rust");
            }
            if (quotaBytes < 0) {
                throw new IllegalArgumentException("cuota");
            }
            e.setShare(enabled, quotaBytes, expiresAtMillis);
            Log.i(TAG, "salida por la malla: compartir " + enabled + " uid=" + Binder.getCallingUid());
        }

        @Override
        public String getEgressJson() {
            enforceCaller();
            NativeEgress e = egress;
            try {
                JSONObject o = e == null ? new JSONObject() : new JSONObject(e.statsJson());
                return o.put("available", e != null).toString();
            } catch (JSONException | IllegalStateException x) {
                return "{\"available\":false}";
            }
        }
    };
}
