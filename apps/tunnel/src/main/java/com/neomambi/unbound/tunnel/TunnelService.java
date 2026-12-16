package com.neomambi.unbound.tunnel;

import android.app.Notification;
import android.app.PendingIntent;
import android.content.BroadcastReceiver;
import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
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

import com.neomambi.unbound.common.IUnboundMesh;
import com.neomambi.unbound.common.IUnboundTunnel;
import com.neomambi.unbound.common.ServiceLink;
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

import org.json.JSONException;
import org.json.JSONObject;

import java.io.File;
import java.io.IOException;
import java.net.InetAddress;
import java.net.InetSocketAddress;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.security.SecureRandom;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.RejectedExecutionException;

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
    /**
     * Pedida la salida por la malla: sin red propia y en modo Tor, Tor sale por
     * un contacto que comparte su conexión (docs/SALIDA-MALLA.md).
     */
    private volatile boolean meshEgress;
    /** El control cree que hay red porque la da la malla. Solo en el hilo de control. */
    private boolean meshAsNetwork;
    /**
     * Enlaces de la malla que pueden llevar la salida, según el servicio de malla;
     * -1 mientras no contesta. Se escribe en el hilo de control.
     */
    private volatile int meshLinks = -1;
    /** El servicio de malla, para abrir las conexiones de Tor por ella. */
    private ServiceLink<IUnboundMesh> mesh;
    /** Preguntas al servicio de malla, en orden y fuera del hilo de control. */
    private final ExecutorService meshQueries = Executors.newSingleThreadExecutor();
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
        meshEgress = policy.meshEgress();
        mesh = new ServiceLink<>(this, Unbound.ACTION_BIND_MESH, Unbound.PKG_MESH, IUnboundMesh.Stub::asInterface);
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
            meshAsNetwork = underlying == null && meshUsable(policy.mode());
            controller.start(policy.mode(), underlying != null || meshAsNetwork);
            refreshMeshLinks();
        });
        registerNetworkCallback();
        // Lo cifrado (paquete y puentes) no se lee hasta el primer desbloqueo,
        // y su vigencia depende del reloj: sin esto, un túnel bloqueado por
        // eso no se enteraría de que ya puede conectar.
        IntentFilter changes = new IntentFilter(Intent.ACTION_USER_UNLOCKED);
        changes.addAction(Intent.ACTION_TIME_CHANGED);
        registerReceiver(configReadable, changes, null, handler);
        // Vigía en otro proceso: rearranca el túnel si este proceso muere
        // sin pararse (GuardService explica por qué hace falta).
        bindService(new Intent(this, GuardService.class), guardConnection, BIND_AUTO_CREATE);
    }

    /** Difusiones protegidas: solo las manda el sistema. */
    private final BroadcastReceiver configReadable = new BroadcastReceiver() {
        @Override
        public void onReceive(Context context, Intent intent) {
            Log.i(TAG, "se vuelve a leer la configuración: " + intent.getAction());
            controller.onRetry();
        }
    };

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
        unregisterReceiver(configReadable);
        try {
            connectivity.unregisterNetworkCallback(networkCallback);
        } catch (IllegalArgumentException ignored) {
            // no registrado
        }
        meshQueries.shutdownNow();
        if (mesh != null) {
            mesh.close();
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
            if (underlying == null && meshAsNetwork != meshUsable(mode)) {
                // Sin red propia la malla solo sirve a Tor.
                meshAsNetwork = !meshAsNetwork;
                if (meshAsNetwork) {
                    controller.onNetworkAvailable();
                } else {
                    controller.onNetworkLost();
                }
            }
            controller.setMode(mode);
        });
    }

    /**
     * La malla puede hacer de red: pedida, en modo Tor (solo Tor sale por ella) y
     * con algún enlace. Sin enlaces el túnel queda «sin red», como sin la propia,
     * en vez de seguir «listo» hasta que Tor note que no sale nada.
     */
    private boolean meshUsable(int mode) {
        return meshEgress && mode == TunnelController.MODE_TOR && meshLinks > 0;
    }

    /** Si la malla cuenta como red cambió, el control lo sabe. Hilo de control. */
    private void reconsiderMesh() {
        boolean usable = underlying == null && meshUsable(controller.requestedMode());
        if (usable == meshAsNetwork) {
            return;
        }
        meshAsNetwork = usable;
        if (usable) {
            controller.onNetworkAvailable();
        } else {
            controller.onNetworkLost();
        }
    }

    /** Salida por la malla pedida o retirada (ControlService ya la guardó). */
    void setMeshEgress(boolean enabled) {
        handler.post(() -> {
            meshEgress = enabled;
            reconsiderMesh();
            refreshMeshLinks();
        });
    }

    /**
     * Vuelve a contar los enlaces de la malla, si la salida por ella está pedida.
     * Al arrancar, al pedirla y cuando el servicio de malla avisa de un cambio.
     */
    void refreshMeshLinks() {
        if (!meshEgress) {
            return;
        }
        try {
            meshQueries.execute(() -> {
                int n = queryMeshLinks();
                handler.post(() -> {
                    if (n != meshLinks) {
                        Log.i(TAG, "salida por la malla: " + n + " enlaces");
                    }
                    meshLinks = n;
                    reconsiderMesh();
                });
            });
        } catch (RejectedExecutionException ignored) {
            // el servicio se detiene
        }
    }

    /** Enlaces que pueden llevar la salida; 0 si la malla no tiene salida o no contesta. */
    private int queryMeshLinks() {
        ServiceLink<IUnboundMesh> m = mesh;
        try {
            IUnboundMesh s = m == null ? null : m.get(5000);
            if (s == null || s.getApiVersion() < 3) {
                return 0;
            }
            JSONObject j = new JSONObject(s.getEgressJson());
            return j.optBoolean("available") ? Math.max(0, j.optInt("links", 0)) : 0;
        } catch (android.os.RemoteException | RuntimeException | JSONException e) {
            return 0;
        }
    }

    /** Laboratorio: los enlaces que cuenta el túnel (-1 si no lo sabe). */
    int meshLinks() {
        return meshLinks;
    }

    /**
     * Pasarela de la salida por la malla: el servicio de malla trae la conexión de
     * un contacto y el motor la une con un relé de Tor. {@code fd} pasa al motor.
     */
    int relayEgress(ParcelFileDescriptor fd, String ip, int port) {
        long h = controller.engineHandle();
        if (h <= 0 || !NativeEngine.isLoaded()) {
            try {
                fd.close();
            } catch (IOException ignored) {
                // ya cerrado
            }
            return IUnboundTunnel.EGRESS_NO_TOR;
        }
        return NativeEngine.relayEgress(h, fd.detachFd(), ip, port);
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

    /** Cambió el catálogo o los puentes: reconectar con la configuración nueva. */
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
            if (previous == null && meshAsNetwork) {
                // De la malla a la red propia: el motor vuelve a salir por ella.
                meshAsNetwork = false;
                controller.onNetworkChanged();
            } else if (previous == null) {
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
                if (meshUsable(controller.requestedMode())) {
                    // Sin red propia: Tor sigue por un contacto de la malla.
                    meshAsNetwork = true;
                    controller.onNetworkChanged();
                } else {
                    controller.onNetworkLost();
                }
            }
        }
    };

    // --------------------------------------------------------------- entorno

    /** Por qué {@link #buildEngineConfig} devolvió null; solo en el hilo de control. */
    private String noConfigCause = TunnelController.NO_CONFIG;

    private final TunnelController.Env env = new TunnelController.Env() {
        @Override
        public boolean establishTun(int mode) {
            return establish(mode);
        }

        @Override
        public String engineConfig(int mode, long generation) {
            noConfigCause = TunnelController.NO_CONFIG;
            return buildEngineConfig(mode, generation);
        }

        @Override
        public String noConfigCause() {
            return noConfigCause;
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

    /**
     * Las versiones anteriores dejaban el estado de Tor con puentes en el
     * almacenamiento que se lee sin desbloquear. La huella que escribe el motor
     * (net/engine/src/tor/guards.rs) dice si fue así; si no, ese estado es el de
     * Tor directo y se conserva, para no cambiar de guardias sin motivo.
     */
    private static void dropPlainBridgeState(Context dp) {
        File state = new File(dp.getNoBackupFilesDir(), "tor-state");
        try {
            byte[] set = Files.readAllBytes(new File(state, "unbound-bridge-set").toPath());
            if (new String(set, StandardCharsets.US_ASCII).trim().equals("none")) {
                return;
            }
        } catch (IOException e) {
            return;  // nunca arrancó Tor aquí
        }
        deleteTree(state);
        deleteTree(new File(dp.getCacheDir(), "tor-cache"));
    }

    private static void deleteTree(File f) {
        File[] children = f.listFiles();
        if (children != null) {
            for (File c : children) {
                deleteTree(c);
            }
        }
        f.delete();
    }

    private String buildEngineConfig(int mode, long generation) {
        Context dp = createDeviceProtectedStorageContext();
        File torCache = new File(dp.getCacheDir(), "tor-cache");
        File vpnState = new File(dp.getNoBackupFilesDir(), "vpn-state");
        if (mode == TunnelController.MODE_TOR) {
            TransportStore.TorBridges bridges = transports.torBridges();
            noConfigCause = Core.rules().bridgePlanCause(bridges.plan);
            if (noConfigCause != null) {
                // Usaba puentes y ahora no los hay: antes bloqueado que sin ellos.
                return null;
            }
            boolean direct = bridges.lines.isEmpty();
            // Tor escribe en su estado y en su caché las direcciones de los
            // puentes. Con ellos, los dos van al almacenamiento cifrado con el
            // PIN (el túnel ya espera al desbloqueo); sin ellos, al que se lee
            // antes, para conectar desde el arranque (NET-01).
            Context store = direct ? dp : this;
            File torState = new File(store.getNoBackupFilesDir(), "tor-state");
            torCache = new File(store.getCacheDir(), "tor-cache");
            if (direct && transports.secretsAvailable()) {
                // El motor anterior ya está parado: nada usa estas carpetas.
                deleteTree(new File(getNoBackupFilesDir(), "tor-state"));
                deleteTree(new File(getCacheDir(), "tor-cache"));
            } else if (!direct) {
                dropPlainBridgeState(dp);
            }
            boolean lowMemory = DeviceProfile.lowMemory(this);
            Log.i(TAG, "perfil " + (lowMemory ? "lite" : "normal") + " gen=" + generation);
            // Sin red propia solo se llega aquí con la salida por la malla.
            boolean viaMesh = underlying == null && meshEgress;
            Log.i(TAG, "salida de Tor " + (viaMesh ? "por la malla" : "por la red") + " gen=" + generation);
            return Core.torConfig(generation, torState.getAbsolutePath(), torCache.getAbsolutePath(),
                    bridges.lines, !direct, lowMemory, addresses, viaMesh);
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
        public String resolve(String host) {
            Network net = underlying;
            if (net == null) {
                return null;
            }
            try {
                StringBuilder out = new StringBuilder();
                for (InetAddress a : net.getAllByName(host)) {
                    out.append(out.length() == 0 ? "" : " ").append(a.getHostAddress());
                }
                return out.toString();
            } catch (IOException | RuntimeException e) {
                return null;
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
        public int egressDial(String addr, int port) {
            // Hilo del motor, que puede esperar: la malla tarda lo que tarde la pasarela.
            ServiceLink<IUnboundMesh> m = mesh;
            try {
                IUnboundMesh s = m == null ? null : m.get(5000);
                if (s == null || s.getApiVersion() < 3) {
                    return -1;
                }
                ParcelFileDescriptor pfd = s.openEgress(addr, port);
                return pfd == null ? -1 : pfd.detachFd();
            } catch (android.os.RemoteException | RuntimeException e) {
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
