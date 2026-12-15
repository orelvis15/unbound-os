package com.neomambi.unbound.tunnel;

import android.app.Notification;
import android.app.PendingIntent;
import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.content.ServiceConnection;
import android.content.pm.ServiceInfo;
import android.net.ConnectivityManager;
import android.net.Network;
import android.net.NetworkCapabilities;
import android.net.NetworkRequest;
import android.net.VpnService;
import android.os.Binder;
import android.os.Build;
import android.os.Handler;
import android.os.HandlerThread;
import android.os.IBinder;
import android.os.ParcelFileDescriptor;
import android.system.OsConstants;
import android.util.Log;

import com.neomambi.unbound.common.Unbound;
import com.neomambi.unbound.common.TunnelStatus;
import com.neomambi.unbound.tunnel.core.ConfigBundle;
import com.neomambi.unbound.tunnel.core.Core;
import com.neomambi.unbound.tunnel.core.EngineConfig;
import com.neomambi.unbound.tunnel.core.TunAddresses;
import com.neomambi.unbound.tunnel.core.TunnelControl;
import com.neomambi.unbound.tunnel.core.TunnelController;
import com.neomambi.unbound.tunnel.engine.EngineCallbacks;
import com.neomambi.unbound.tunnel.engine.NativeEngine;

import org.json.JSONObject;

import java.io.File;
import java.io.IOException;
import java.net.InetAddress;
import java.net.InetSocketAddress;
import java.security.SecureRandom;
import java.util.List;

/**
 * VpnService de Unbound (§5.1). Un único servicio integra los dos motores; no
 * se apilan aplicaciones VPN.
 *
 * <p>Hilos: toda la lógica de control corre en un único hilo ({@link #handler}).
 * Las llamadas desde el motor nativo solo encolan trabajo y regresan, para que
 * {@link NativeEngine#stop} nunca espere a un hilo bloqueado en este servicio.
 *
 * <p>Bloqueo: desde onCreate se instala una interfaz TUN con rutas 0.0.0.0/0 y
 * ::/0 que nadie reenvía. Sin motor listo y verificado no sale tráfico de
 * aplicaciones. El bloqueo del sistema (VPN permanente con bloqueo) mantiene
 * la denegación aunque este proceso muera o la interfaz desaparezca.
 */
public final class TunnelService extends VpnService {

    private static final String TAG = "UnboundTunnel";
    private static final int NOTIFICATION_ID = 1;

    private static volatile TunnelService instance;

    /**
     * Arrancado sin consentimiento VPN: se para sin crear nada. Pasa cuando
     * Android rearranca el servicio (START_STICKY) tras una muerte del proceso
     * y entre tanto otra app tomó la VPN o se retiró el permiso; el vigía ya no
     * lo rearranca en ese caso, pero el sistema sí.
     */
    private boolean withoutConsent;

    private final SecureRandom random = new SecureRandom();
    /**
     * Direcciones internas de la interfaz, al azar en cada proceso: si la VPN
     * cae de golpe, los SYN de DNS sobre TLS del sistema hacia ellas no dicen
     * ni que es Unbound OS ni qué teléfono es (ver {@link TunAddresses}).
     */
    private final TunAddresses addresses = Core.tunAddresses(random);

    private HandlerThread thread;
    private Handler handler;
    private TunnelControl controller;
    private PolicyStore policy;
    private TransportStore transports;
    private ConnectivityManager connectivity;

    private ParcelFileDescriptor tun;
    private volatile Network underlying;
    private boolean lockdown;
    private long stateSince = System.currentTimeMillis();

    private final Runnable retry = () -> controller.onRetry();

    static TunnelService instance() {
        return instance;
    }

    /** Arranca el servicio en primer plano si hay consentimiento VPN. */
    static void start(Context context) {
        Intent i = new Intent(context, TunnelService.class);
        try {
            context.startForegroundService(i);
        } catch (RuntimeException e) {
            Log.w(TAG, "no se pudo arrancar el servicio");
        }
    }

    @Override
    public void onCreate() {
        super.onCreate();
        // Sin consentimiento, startForeground con el tipo systemExempted lanza
        // SecurityException desde Android 14 y la app entra en un bucle de
        // cierres que arrastra al servicio de control (Ajustes se queda sin
        // estado). Sin la VPN preparada no hay nada que proteger aquí: el
        // estado lo da ControlService («sin consentimiento VPN»).
        if (prepare(this) != null) {
            withoutConsent = true;
            Log.w(TAG, "sin consentimiento VPN: el túnel no arranca");
            stopSelf();
            return;
        }
        instance = this;
        policy = new PolicyStore(this);
        transports = new TransportStore(this);
        connectivity = getSystemService(ConnectivityManager.class);
        thread = new HandlerThread("unbound-control");
        thread.start();
        handler = new Handler(thread.getLooper());
        // Java o Rust según Core.USE_NATIVE (mismo comportamiento).
        controller = Core.newController(env, random::nextDouble);
        Log.i(TAG, "lógica de control " + (Core.nativeActive() ? "rust" : "java"));
        startForegroundCompat();
        handler.post(() -> {
            lockdown = Lockdown.apply(this) || systemLockdown();
            controller.start(policy.mode(), underlying != null);
        });
        registerNetworkCallback();
        // Vigía en otro proceso: rearranca el túnel si este proceso muere
        // sin pararse (GuardService explica por qué hace falta).
        bindService(new Intent(this, GuardService.class), guardConnection, BIND_AUTO_CREATE);
    }

    /** Ficha cuya muerte vigila GuardService. */
    private final Binder guardToken = new Binder();
    private IBinder guard;
    private final ServiceConnection guardConnection = new ServiceConnection() {
        @Override
        public void onServiceConnected(ComponentName name, IBinder service) {
            guard = service;
            GuardService.watch(service, guardToken);
        }

        @Override
        public void onServiceDisconnected(ComponentName name) {
            // El vigía murió; Android lo vuelve a crear (BIND_AUTO_CREATE) y
            // onServiceConnected le pasa otra vez la ficha.
            guard = null;
        }
    };

    @Override
    public int onStartCommand(Intent intent, int flags, int startId) {
        if (withoutConsent) {
            stopSelf(startId);
            return START_NOT_STICKY;
        }
        startForegroundCompat();
        return START_STICKY;
    }

    @Override
    public void onRevoke() {
        handler.post(() -> {
            controller.onRevoked();
            closeTun();
            stopSelf();
        });
    }

    @Override
    public void onDestroy() {
        if (withoutConsent) {
            super.onDestroy();
            return;
        }
        instance = null;
        // Parada normal: que el vigía no la tome por una muerte.
        GuardService.release(guard);
        try {
            unbindService(guardConnection);
        } catch (IllegalArgumentException ignored) {
            // no vinculado
        }
        try {
            connectivity.unregisterNetworkCallback(networkCallback);
        } catch (IllegalArgumentException ignored) {
            // no registrado
        }
        handler.post(() -> {
            controller.onRevoked();
            closeTun();
            // Lo último que oyen los suscriptores: el servicio está parado.
            StatusListeners.broadcast(ControlService.stoppedStatus(this));
        });
        thread.quitSafely();
        super.onDestroy();
    }

    // ---------------------------------------------------------------- control

    /** Cambio de modo validado por ControlService. */
    void setMode(int mode) {
        handler.post(() -> {
            policy.setMode(mode);
            controller.setMode(mode);
        });
    }

    TunnelStatus status() {
        TunnelStatus s = new TunnelStatus();
        s.requestedMode = controller.requestedMode();
        s.state = controller.state();
        s.cause = controller.cause();
        s.lastFailure = controller.lastFailure();
        s.generation = controller.generation();
        s.sinceMillis = stateSince;
        s.lockdown = lockdown || systemLockdown();
        s.engineAvailable = NativeEngine.load();
        long h = controller.engineHandle();
        if (h > 0 && s.engineAvailable) {
            try {
                JSONObject st = new JSONObject(NativeEngine.stats(h));
                s.bytesIn = st.optLong("bytes_in");
                s.bytesOut = st.optLong("bytes_out");
                s.droppedPackets = st.optLong("dropped_by_policy") + st.optLong("dropped_udp")
                        + st.optLong("dropped_icmp") + st.optLong("dropped_overflow");
                s.perAppIsolation = st.optBoolean("per_app_isolation", false);
            } catch (Exception ignored) {
                // contadores no disponibles
            }
        }
        return s;
    }

    TransportStore transports() {
        return transports;
    }

    /**
     * Laboratorio (solo debug, NET-08): entrega un aviso del motor por el mismo
     * camino que los reales, como si llegara tarde de la generación indicada.
     */
    void labEngineState(long generation, int state, String cause) {
        if (BuildConfig.DEBUG) {
            callbacks.onState(generation, state, cause);
        }
    }

    /** Se volvió a importar el catálogo: reconectar con la configuración nueva. */
    void configChanged() {
        handler.post(() -> controller.setMode(controller.requestedMode()));
    }

    private boolean systemLockdown() {
        return Build.VERSION.SDK_INT >= 29 && isAlwaysOn() && isLockdownEnabled();
    }

    // ------------------------------------------------------------------ red

    private void registerNetworkCallback() {
        NetworkRequest request = new NetworkRequest.Builder()
                .addCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)
                .addCapability(NetworkCapabilities.NET_CAPABILITY_NOT_VPN)
                .build();
        if (Build.VERSION.SDK_INT >= 31) {
            connectivity.registerBestMatchingNetworkCallback(request, networkCallback, handler);
        } else {
            connectivity.registerNetworkCallback(request, networkCallback, handler);
        }
    }

    private final ConnectivityManager.NetworkCallback networkCallback = new ConnectivityManager.NetworkCallback() {
        @Override
        public void onAvailable(Network network) {
            Network previous = underlying;
            underlying = network;
            setUnderlyingNetworks(new Network[] {network});
            if (previous == null) {
                controller.onNetworkAvailable();
            } else if (!previous.equals(network)) {
                controller.onNetworkChanged();
            }
        }

        @Override
        public void onLost(Network network) {
            if (network.equals(underlying)) {
                underlying = null;
                setUnderlyingNetworks(null);
                controller.onNetworkLost();
            }
        }
    };

    // --------------------------------------------------------------- entorno

    private final TunnelController.Env env = new TunnelController.Env() {
        @Override
        public boolean establishTun(int mode) {
            return establish(mode);
        }

        @Override
        public String engineConfig(int mode, long generation) {
            return buildEngineConfig(mode, generation);
        }

        @Override
        public long startEngine(String configJson, long generation) {
            if (tun == null || !NativeEngine.load()) {
                return 0;
            }
            return NativeEngine.start(tun.getFd(), configJson, callbacks);
        }

        @Override
        public void stopEngine(long handle) {
            if (NativeEngine.isLoaded()) {
                NativeEngine.stop(handle);
            }
        }

        @Override
        public void scheduleRetry(long delayMillis) {
            handler.removeCallbacks(retry);
            handler.postDelayed(retry, delayMillis);
        }

        @Override
        public void cancelRetry() {
            handler.removeCallbacks(retry);
        }

        @Override
        public void onStateChanged(int state, String cause, long generation) {
            stateSince = System.currentTimeMillis();
            // Sin identificadores: solo estado, causa genérica y generación.
            Log.i(TAG, "estado " + TunnelStatus.stateName(state) + " gen=" + generation + " causa=" + cause);
            updateNotification();
            broadcastStatus();
        }
    };

    /**
     * Instala la interfaz. Todos los modos comparten las mismas direcciones
     * internas y el mismo MTU: el motor traduce entre ellas y las direcciones
     * WireGuard del proveedor (net/engine/README.md), así que cambiar de modo
     * nunca reinstala la interfaz ni abre un hueco sin bloqueo. Se reinstala
     * solo si no existe o si cambia la red subyacente declarada.
     */
    private boolean establish(int mode) {
        if (mode == TunnelController.MODE_VPN) {
            ConfigBundle bundle = transports.current();
            if (bundle == null || bundle.wireguard.isEmpty()) {
                return false;
            }
        }
        if (tun != null) {
            return true;
        }
        Builder b = new Builder();
        b.setSession(getString(R.string.session_name));
        b.setConfigureIntent(settingsIntent());
        if (Build.VERSION.SDK_INT >= 29) {
            b.setMetered(false);
        }
        try {
            b.addAddress(addresses.ipv4, 32);
            b.addAddress(addresses.ipv6, 128);
            b.addDnsServer(addresses.dnsV4);
            b.addDnsServer(addresses.dnsV6);
            b.setMtu(EngineConfig.TUN_MTU);
            // Rutas completas para ambas familias: si la familia no tiene
            // salida, el motor la descarta (§5.1 punto 3). Sin bypass ni
            // aplicaciones excluidas.
            b.addRoute("0.0.0.0", 0);
            b.addRoute("::", 0);
            if (underlying != null) {
                b.setUnderlyingNetworks(new Network[] {underlying});
            }
            ParcelFileDescriptor fresh = b.establish();
            if (fresh == null) {
                return false;
            }
            tun = fresh;
            return true;
        } catch (RuntimeException e) {
            Log.w(TAG, "no se pudo instalar la interfaz");
            return false;
        }
    }

    private void closeTun() {
        if (tun != null) {
            try {
                tun.close();
            } catch (IOException ignored) {
                // ya cerrado
            }
            tun = null;
        }
    }

    private String buildEngineConfig(int mode, long generation) {
        Context dp = createDeviceProtectedStorageContext();
        File torState = new File(dp.getNoBackupFilesDir(), "tor-state");
        File torCache = new File(dp.getCacheDir(), "tor-cache");
        File vpnState = new File(dp.getNoBackupFilesDir(), "vpn-state");
        if (mode == TunnelController.MODE_TOR) {
            ConfigBundle bundle = transports.current();
            List<String> bridges = bundle == null ? List.of() : bundle.torBridges;
            boolean useBridges = bundle != null && bundle.torUseBridges;
            boolean lowMemory = DeviceProfile.lowMemory(this);
            Log.i(TAG, "perfil " + (lowMemory ? "lite" : "normal") + " gen=" + generation);
            return Core.torConfig(generation, torState.getAbsolutePath(), torCache.getAbsolutePath(),
                    bridges, useBridges, lowMemory, addresses);
        }
        if (mode == TunnelController.MODE_VPN) {
            ConfigBundle bundle = transports.current();
            if (bundle == null || bundle.wireguard.isEmpty()) {
                return null;
            }
            ConfigBundle.WireGuardProvider p = bundle.wireguard.get(0);
            return Core.vpnConfig(generation, p, transports.privateKeyFor(p),
                    vpnState.getAbsolutePath(), torCache.getAbsolutePath(), addresses);
        }
        return null;
    }

    // ------------------------------------------------------- llamadas nativas

    private final EngineCallbacks callbacks = new EngineCallbacks() {
        @Override
        public boolean protect(int fd) {
            if (!TunnelService.this.protect(fd)) {
                return false;
            }
            Network net = underlying;
            if (net == null) {
                return false;
            }
            try (ParcelFileDescriptor dup = ParcelFileDescriptor.fromFd(fd)) {
                net.bindSocket(dup.getFileDescriptor());
                return true;
            } catch (IOException | RuntimeException e) {
                return false;
            }
        }

        @Override
        public int ownerUid(int ipProtocol, String srcAddr, int srcPort, String dstAddr, int dstPort) {
            try {
                // Literales IP: no hay resolución de nombres.
                InetAddress src = InetAddress.getByName(srcAddr);
                InetAddress dst = InetAddress.getByName(dstAddr);
                if (Build.VERSION.SDK_INT >= 29) {
                    int proto = ipProtocol == 6 ? OsConstants.IPPROTO_TCP : OsConstants.IPPROTO_UDP;
                    return connectivity.getConnectionOwnerUid(proto,
                            new InetSocketAddress(src, srcPort), new InetSocketAddress(dst, dstPort));
                }
                // Android 8–9 no tiene getConnectionOwnerUid, pero sí deja leer
                // /proc/net. Si tampoco así se atribuye, el motor usa un grupo
                // de circuitos compartido y lo informa (per_app_isolation=false).
                int uid = Core.procNetLookup(ipProtocol, src, srcPort, dst, dstPort);
                if (BuildConfig.DEBUG) {
                    // Solo laboratorio: comprobar la atribución en Android 8–9.
                    Log.i(TAG, uid < 0
                            ? "sin atribuir proto=" + ipProtocol + " " + srcAddr + ":" + srcPort
                                    + " -> " + dstAddr + ":" + dstPort
                            : "atribuido proto=" + ipProtocol + " uid=" + uid);
                }
                return uid;
            } catch (Exception e) {
                if (BuildConfig.DEBUG) {
                    Log.i(TAG, "sin atribuir: " + e.getClass().getSimpleName());
                }
                return -1;
            }
        }

        @Override
        public void onState(long generation, int state, String cause) {
            handler.post(() -> {
                long late = controller.lateEvents();
                controller.onEngineState(generation, state, cause);
                if (controller.lateEvents() != late) {
                    // NET-08: solo la generación vigente cambia el estado.
                    Log.i(TAG, "aviso descartado " + TunnelStatus.stateName(state) + " gen=" + generation
                            + " vigente=" + controller.generation());
                }
            });
        }
    };

    // ------------------------------------------------------ notificación/UI

    private PendingIntent settingsIntent() {
        Intent i = new Intent(Unbound.ACTION_OPEN_SETTINGS).setPackage(Unbound.PKG_SETTINGS)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
        return PendingIntent.getActivity(this, 0, i, PendingIntent.FLAG_IMMUTABLE);
    }

    private Notification buildNotification() {
        int state = controller == null ? TunnelStatus.STATE_BLOCKED : controller.state();
        String cause = controller == null ? "" : controller.cause();
        String text = lockdown || systemLockdown()
                ? Core.describeWithLastFailure(state, cause,
                        controller == null ? "" : controller.lastFailure())
                : getString(R.string.no_lockdown);
        Notification.Builder nb = new Notification.Builder(this, TunnelApp.CHANNEL_STATUS)
                .setSmallIcon(R.drawable.ic_shield)
                .setContentTitle(getString(R.string.notif_title, TunnelStatus.label(state)))
                .setContentText(text)
                .setStyle(new Notification.BigTextStyle().bigText(text))
                .setOngoing(true)
                .setOnlyAlertOnce(true)
                .setShowWhen(false)
                .setCategory(Notification.CATEGORY_SERVICE)
                .setContentIntent(settingsIntent());
        return nb.build();
    }

    private void startForegroundCompat() {
        Notification n = buildNotification();
        if (Build.VERSION.SDK_INT >= 34) {
            startForeground(NOTIFICATION_ID, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_SYSTEM_EXEMPTED);
        } else {
            startForeground(NOTIFICATION_ID, n);
        }
    }

    private void updateNotification() {
        getSystemService(android.app.NotificationManager.class).notify(NOTIFICATION_ID, buildNotification());
    }

    private void broadcastStatus() {
        StatusListeners.broadcast(status());
    }
}
