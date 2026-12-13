// SPDX-License-Identifier: GPL-3.0-or-later
package com.neomambi.unbound.mesh;

import android.Manifest;
import android.annotation.SuppressLint;
import android.bluetooth.BluetoothAdapter;
import android.bluetooth.BluetoothDevice;
import android.bluetooth.BluetoothGatt;
import android.bluetooth.BluetoothGattCallback;
import android.bluetooth.BluetoothGattCharacteristic;
import android.bluetooth.BluetoothGattDescriptor;
import android.bluetooth.BluetoothGattServer;
import android.bluetooth.BluetoothGattServerCallback;
import android.bluetooth.BluetoothGattService;
import android.bluetooth.BluetoothManager;
import android.bluetooth.BluetoothProfile;
import android.bluetooth.BluetoothStatusCodes;
import android.bluetooth.le.AdvertiseCallback;
import android.bluetooth.le.AdvertiseData;
import android.bluetooth.le.AdvertiseSettings;
import android.bluetooth.le.BluetoothLeAdvertiser;
import android.bluetooth.le.BluetoothLeScanner;
import android.bluetooth.le.ScanCallback;
import android.bluetooth.le.ScanFilter;
import android.bluetooth.le.ScanResult;
import android.bluetooth.le.ScanSettings;
import android.content.Context;
import android.content.pm.PackageManager;
import android.os.Build;
import android.os.Handler;
import android.os.ParcelUuid;
import android.os.SystemClock;
import android.util.Log;

import com.neomambi.unbound.meshcore.transport.Link;
import com.neomambi.unbound.meshcore.transport.Transport;
import com.neomambi.unbound.meshcore.transport.TransportListener;

import java.util.ArrayDeque;
import java.util.Arrays;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.UUID;

/**
 * Transporte BLE compatible con Neo Mambí Mesh Chat (freedom-mesh): cada
 * teléfono es a la vez periférico (servidor GATT y anuncio) y central (escaneo
 * y cliente). El central escribe en RX; el periférico notifica por TX. Una
 * escritura o notificación lleva exactamente un paquete codificado, sin
 * prefijo de longitud.
 *
 * El anuncio solo lleva el UUID de servicio de 128 bits: sin nombre, sin
 * identificador de par y sin datos de fabricante.
 *
 * Todo el estado se manipula en el hilo del servicio de malla.
 */
@SuppressLint("MissingPermission")
final class BleTransport implements Transport {

    static final UUID SERVICE = UUID.fromString("a7c1e3d4-9b2f-4e5a-8c6b-1d2e3f4a5b6c");
    static final UUID TX = UUID.fromString("a7c1e3d4-9b2f-4e5a-8c6b-1d2e3f4a5b6d");
    static final UUID RX = UUID.fromString("a7c1e3d4-9b2f-4e5a-8c6b-1d2e3f4a5b6e");
    static final UUID CCCD = UUID.fromString("00002902-0000-1000-8000-00805f9b34fb");

    private static final String TAG = MeshService.TAG;
    private static final int REQUESTED_MTU = 512;
    private static final int DEFAULT_MTU = 23;
    private static final long CONNECT_TIMEOUT_MS = 8_000L;
    private static final long ACK_TIMEOUT_MS = 3_000L;
    private static final long SCAN_RESTART_MS = 30_000L;
    private static final long[] BACKOFF_MS = {1_000L, 2_000L, 4_000L, 5_000L};
    private static final int MAX_QUEUED = 64;
    private static final int MAX_CENTRAL_LINKS = 7;

    private final Context context;
    private final Handler handler;
    private TransportListener listener;
    private boolean running;

    private BluetoothAdapter adapter;
    private BluetoothGattServer server;
    private BluetoothGattCharacteristic serverTx;
    private BluetoothLeAdvertiser advertiser;
    private BluetoothLeScanner scanner;

    private final Map<String, Central> centrals = new HashMap<>();
    private final Map<String, Peripheral> peripherals = new HashMap<>();
    private final Map<String, Integer> serverMtu = new HashMap<>();
    private final Map<String, long[]> retryAt = new HashMap<>(); // {instante, intento}

    /** Notificaciones del servidor, en serie para todos los dispositivos. */
    private final ArrayDeque<Object[]> notifyQueue = new ArrayDeque<>();
    private boolean notifyInFlight;

    BleTransport(Context context, Handler handler) {
        this.context = context.getApplicationContext();
        this.handler = handler;
    }

    static boolean hasPermissions(Context c) {
        if (Build.VERSION.SDK_INT >= 31) {
            return granted(c, Manifest.permission.BLUETOOTH_SCAN)
                    && granted(c, Manifest.permission.BLUETOOTH_CONNECT)
                    && granted(c, Manifest.permission.BLUETOOTH_ADVERTISE);
        }
        return granted(c, Manifest.permission.ACCESS_FINE_LOCATION);
    }

    private static boolean granted(Context c, String p) {
        return c.checkSelfPermission(p) == PackageManager.PERMISSION_GRANTED;
    }

    // ------------------------------------------------------------ Transport

    @Override
    public void start(TransportListener l) {
        handler.post(() -> {
            if (running) {
                return;
            }
            listener = l;
            BluetoothManager bm = context.getSystemService(BluetoothManager.class);
            adapter = bm == null ? null : bm.getAdapter();
            if (adapter == null || !adapter.isEnabled()) {
                Log.i(TAG, "BLE no disponible o apagado");
                return;
            }
            if (!hasPermissions(context)) {
                Log.i(TAG, "BLE sin permisos de dispositivos cercanos");
                return;
            }
            try {
                openServer(bm);
                startAdvertising();
                startScan();
                running = true;
                Log.i(TAG, "BLE activo");
            } catch (SecurityException | IllegalStateException e) {
                Log.w(TAG, "BLE no arrancó: " + e.getClass().getSimpleName());
                stopNow();
            }
        });
    }

    @Override
    public void stop() {
        handler.post(this::stopNow);
    }

    private void stopNow() {
        handler.removeCallbacks(scanRestart);
        try {
            if (scanner != null) {
                scanner.stopScan(scanCallback);
            }
            if (advertiser != null) {
                advertiser.stopAdvertising(advertiseCallback);
            }
        } catch (SecurityException | IllegalStateException ignored) {
            // adaptador apagado
        }
        for (Central c : centrals.values().toArray(new Central[0])) {
            c.close();
        }
        centrals.clear();
        for (String id : peripherals.keySet().toArray(new String[0])) {
            Peripheral p = peripherals.remove(id);
            if (p != null && listener != null) {
                listener.onLinkDown(p.id());
            }
        }
        if (server != null) {
            try {
                server.close();
            } catch (SecurityException ignored) {
                // permisos retirados
            }
        }
        server = null;
        scanner = null;
        advertiser = null;
        notifyQueue.clear();
        notifyInFlight = false;
        running = false;
    }

    // ------------------------------------------------------------ periférico

    private void openServer(BluetoothManager bm) {
        server = bm.openGattServer(context, serverCallback);
        if (server == null) {
            throw new IllegalStateException("sin servidor GATT");
        }
        BluetoothGattService svc = new BluetoothGattService(SERVICE, BluetoothGattService.SERVICE_TYPE_PRIMARY);
        serverTx = new BluetoothGattCharacteristic(TX,
                BluetoothGattCharacteristic.PROPERTY_READ | BluetoothGattCharacteristic.PROPERTY_NOTIFY,
                BluetoothGattCharacteristic.PERMISSION_READ);
        serverTx.addDescriptor(new BluetoothGattDescriptor(CCCD,
                BluetoothGattDescriptor.PERMISSION_READ | BluetoothGattDescriptor.PERMISSION_WRITE));
        BluetoothGattCharacteristic rx = new BluetoothGattCharacteristic(RX,
                BluetoothGattCharacteristic.PROPERTY_WRITE | BluetoothGattCharacteristic.PROPERTY_WRITE_NO_RESPONSE,
                BluetoothGattCharacteristic.PERMISSION_WRITE);
        svc.addCharacteristic(serverTx);
        svc.addCharacteristic(rx);
        server.addService(svc);
    }

    private void startAdvertising() {
        advertiser = adapter.getBluetoothLeAdvertiser();
        if (advertiser == null) {
            Log.i(TAG, "sin anunciante BLE: solo modo central");
            return;
        }
        AdvertiseSettings settings = new AdvertiseSettings.Builder()
                .setAdvertiseMode(AdvertiseSettings.ADVERTISE_MODE_LOW_LATENCY)
                .setTxPowerLevel(AdvertiseSettings.ADVERTISE_TX_POWER_HIGH)
                .setConnectable(true)
                .build();
        AdvertiseData data = new AdvertiseData.Builder()
                .addServiceUuid(new ParcelUuid(SERVICE))
                .setIncludeDeviceName(false)
                .setIncludeTxPowerLevel(false)
                .build();
        advertiser.startAdvertising(settings, data, advertiseCallback);
    }

    private final AdvertiseCallback advertiseCallback = new AdvertiseCallback() {
        @Override
        public void onStartFailure(int errorCode) {
            Log.w(TAG, "anuncio BLE falló: " + errorCode);
        }
    };

    private final BluetoothGattServerCallback serverCallback = new BluetoothGattServerCallback() {
        @Override
        public void onConnectionStateChange(BluetoothDevice device, int status, int newState) {
            String addr = device.getAddress();
            handler.post(() -> {
                if (newState == BluetoothProfile.STATE_DISCONNECTED) {
                    serverMtu.remove(addr);
                    Peripheral p = peripherals.remove("p:" + addr);
                    if (p != null && listener != null) {
                        listener.onLinkDown(p.id());
                    }
                }
            });
        }

        @Override
        public void onMtuChanged(BluetoothDevice device, int mtu) {
            String addr = device.getAddress();
            handler.post(() -> serverMtu.put(addr, mtu));
        }

        @Override
        public void onCharacteristicReadRequest(BluetoothDevice device, int requestId, int offset,
                                                BluetoothGattCharacteristic characteristic) {
            respond(device, requestId, BluetoothGatt.GATT_SUCCESS, new byte[0]);
        }

        @Override
        public void onDescriptorReadRequest(BluetoothDevice device, int requestId, int offset,
                                            BluetoothGattDescriptor descriptor) {
            respond(device, requestId, BluetoothGatt.GATT_SUCCESS,
                    BluetoothGattDescriptor.DISABLE_NOTIFICATION_VALUE);
        }

        @Override
        public void onDescriptorWriteRequest(BluetoothDevice device, int requestId,
                                             BluetoothGattDescriptor descriptor, boolean preparedWrite,
                                             boolean responseNeeded, int offset, byte[] value) {
            boolean ours = CCCD.equals(descriptor.getUuid()) && descriptor.getCharacteristic() != null
                    && TX.equals(descriptor.getCharacteristic().getUuid());
            if (responseNeeded) {
                respond(device, requestId, ours ? BluetoothGatt.GATT_SUCCESS : BluetoothGatt.GATT_FAILURE, null);
            }
            if (!ours) {
                return;
            }
            boolean enable = Arrays.equals(value, BluetoothGattDescriptor.ENABLE_NOTIFICATION_VALUE);
            String addr = device.getAddress();
            handler.post(() -> {
                String id = "p:" + addr;
                Peripheral existing = peripherals.get(id);
                if (enable && existing == null && running) {
                    Integer mtu = serverMtu.get(addr);
                    Peripheral p = new Peripheral(id, device, (mtu == null ? DEFAULT_MTU : mtu) - 3);
                    peripherals.put(id, p);
                    listener.onLinkUp(p);
                } else if (!enable && existing != null) {
                    peripherals.remove(id);
                    listener.onLinkDown(id);
                }
            });
        }

        @Override
        public void onCharacteristicWriteRequest(BluetoothDevice device, int requestId,
                                                 BluetoothGattCharacteristic characteristic, boolean preparedWrite,
                                                 boolean responseNeeded, int offset, byte[] value) {
            boolean ok = RX.equals(characteristic.getUuid()) && !preparedWrite && offset == 0 && value != null;
            if (responseNeeded) {
                respond(device, requestId, ok ? BluetoothGatt.GATT_SUCCESS : BluetoothGatt.GATT_FAILURE, null);
            }
            if (!ok) {
                return;
            }
            String id = "p:" + device.getAddress();
            byte[] frame = value.clone();
            handler.post(() -> {
                if (peripherals.containsKey(id)) {
                    listener.onFrame(id, frame);
                }
            });
        }

        @Override
        public void onNotificationSent(BluetoothDevice device, int status) {
            handler.post(() -> {
                handler.removeCallbacks(notifyTimeout);
                notifyInFlight = false;
                pumpNotify();
            });
        }
    };

    private void respond(BluetoothDevice device, int requestId, int status, byte[] value) {
        try {
            BluetoothGattServer s = server;
            if (s != null) {
                s.sendResponse(device, requestId, status, 0, value);
            }
        } catch (SecurityException ignored) {
            // permisos retirados
        }
    }

    private final Runnable notifyTimeout = () -> {
        notifyInFlight = false;
        pumpNotify();
    };

    @SuppressWarnings("deprecation")
    private void pumpNotify() {
        while (!notifyInFlight && !notifyQueue.isEmpty() && server != null) {
            Object[] item = notifyQueue.poll();
            Peripheral p = (Peripheral) item[0];
            byte[] frame = (byte[]) item[1];
            if (!peripherals.containsKey(p.id())) {
                continue;
            }
            boolean sent;
            try {
                if (Build.VERSION.SDK_INT >= 33) {
                    sent = server.notifyCharacteristicChanged(p.device, serverTx, false, frame)
                            == BluetoothStatusCodes.SUCCESS;
                } else {
                    serverTx.setValue(frame);
                    sent = server.notifyCharacteristicChanged(p.device, serverTx, false);
                }
            } catch (SecurityException | IllegalArgumentException e) {
                sent = false;
            }
            if (sent) {
                notifyInFlight = true;
                handler.postDelayed(notifyTimeout, ACK_TIMEOUT_MS);
            }
        }
    }

    private final class Peripheral implements Link {
        private final String id;
        final BluetoothDevice device;
        private final int maxFrame;

        Peripheral(String id, BluetoothDevice device, int maxFrame) {
            this.id = id;
            this.device = device;
            this.maxFrame = maxFrame;
        }

        @Override
        public String id() {
            return id;
        }

        @Override
        public int maxFrameSize() {
            return maxFrame;
        }

        @Override
        public boolean send(byte[] frame) {
            if (frame == null || frame.length > maxFrame) {
                return false;
            }
            byte[] copy = frame.clone();
            handler.post(() -> {
                if (notifyQueue.size() < MAX_QUEUED * 4) {
                    notifyQueue.add(new Object[] {this, copy});
                    pumpNotify();
                }
            });
            return true;
        }
    }

    // ------------------------------------------------------------ central

    private void startScan() {
        scanner = adapter.getBluetoothLeScanner();
        if (scanner == null) {
            Log.i(TAG, "sin escáner BLE: solo modo periférico");
            return;
        }
        ScanSettings settings = new ScanSettings.Builder()
                .setScanMode(ScanSettings.SCAN_MODE_LOW_LATENCY)
                .setCallbackType(ScanSettings.CALLBACK_TYPE_ALL_MATCHES)
                .build();
        List<ScanFilter> filters = List.of(new ScanFilter.Builder()
                .setServiceUuid(new ParcelUuid(SERVICE)).build());
        scanner.startScan(filters, settings, scanCallback);
        handler.postDelayed(scanRestart, SCAN_RESTART_MS);
    }

    /** Android detiene escaneos largos; Neo Mambí reinicia cada 30 s. */
    private final Runnable scanRestart = this::restartScan;

    private void restartScan() {
        if (scanner == null) {
            return;
        }
        try {
            scanner.stopScan(scanCallback);
        } catch (SecurityException | IllegalStateException ignored) {
            // adaptador apagado
        }
        startScan();
    }

    private final ScanCallback scanCallback = new ScanCallback() {
        @Override
        public void onScanResult(int callbackType, ScanResult result) {
            BluetoothDevice device = result.getDevice();
            handler.post(() -> maybeConnect(device));
        }

        @Override
        public void onScanFailed(int errorCode) {
            Log.w(TAG, "escaneo BLE falló: " + errorCode);
        }
    };

    private void maybeConnect(BluetoothDevice device) {
        if (!running) {
            return;
        }
        String addr = device.getAddress();
        if (centrals.containsKey(addr) || centrals.size() >= MAX_CENTRAL_LINKS) {
            return;
        }
        long[] r = retryAt.get(addr);
        if (r != null && SystemClock.elapsedRealtime() < r[0]) {
            return;
        }
        Central c = new Central(addr);
        centrals.put(addr, c);
        try {
            c.gatt = device.connectGatt(context, false, c, BluetoothDevice.TRANSPORT_LE);
        } catch (SecurityException e) {
            c.gatt = null;
        }
        if (c.gatt == null) {
            c.fail();
            return;
        }
        handler.postDelayed(c.connectTimeout, CONNECT_TIMEOUT_MS);
    }

    private final class Central extends BluetoothGattCallback implements Link {
        final String addr;
        final String id;
        BluetoothGatt gatt;
        BluetoothGattCharacteristic rx;
        int maxFrame = DEFAULT_MTU - 3;
        boolean linked;
        boolean writeInFlight;
        final ArrayDeque<byte[]> queue = new ArrayDeque<>();

        final Runnable connectTimeout = this::fail;
        final Runnable ackTimeout = this::fail;

        Central(String addr) {
            this.addr = addr;
            this.id = "c:" + addr;
        }

        @Override
        public String id() {
            return id;
        }

        @Override
        public int maxFrameSize() {
            return maxFrame;
        }

        @Override
        public boolean send(byte[] frame) {
            if (frame == null || frame.length > maxFrame) {
                return false;
            }
            byte[] copy = frame.clone();
            handler.post(() -> {
                if (linked && queue.size() < MAX_QUEUED) {
                    queue.add(copy);
                    pump();
                }
            });
            return true;
        }

        @SuppressWarnings("deprecation")
        private void pump() {
            if (writeInFlight || queue.isEmpty() || gatt == null || rx == null) {
                return;
            }
            byte[] frame = queue.poll();
            boolean ok;
            try {
                if (Build.VERSION.SDK_INT >= 33) {
                    ok = gatt.writeCharacteristic(rx, frame, BluetoothGattCharacteristic.WRITE_TYPE_DEFAULT)
                            == BluetoothStatusCodes.SUCCESS;
                } else {
                    rx.setWriteType(BluetoothGattCharacteristic.WRITE_TYPE_DEFAULT);
                    rx.setValue(frame);
                    ok = gatt.writeCharacteristic(rx);
                }
            } catch (SecurityException e) {
                ok = false;
            }
            if (!ok) {
                fail();
                return;
            }
            writeInFlight = true;
            handler.postDelayed(ackTimeout, ACK_TIMEOUT_MS);
        }

        /** Cierra y programa el reintento con espera 1, 2, 4, 5 s. */
        void fail() {
            long[] r = retryAt.get(addr);
            int attempt = r == null ? 0 : (int) Math.min(r[1] + 1, BACKOFF_MS.length - 1);
            retryAt.put(addr, new long[] {SystemClock.elapsedRealtime() + BACKOFF_MS[attempt], attempt});
            close();
        }

        void close() {
            handler.removeCallbacks(connectTimeout);
            handler.removeCallbacks(ackTimeout);
            if (centrals.get(addr) == this) {
                centrals.remove(addr);
            }
            if (linked) {
                linked = false;
                listener.onLinkDown(id);
            }
            queue.clear();
            if (gatt != null) {
                try {
                    gatt.disconnect();
                    gatt.close();
                } catch (SecurityException ignored) {
                    // permisos retirados
                }
                gatt = null;
            }
        }

        @Override
        public void onConnectionStateChange(BluetoothGatt g, int status, int newState) {
            handler.post(() -> {
                if (gatt != g) {
                    return;
                }
                if (newState == BluetoothProfile.STATE_CONNECTED && status == BluetoothGatt.GATT_SUCCESS) {
                    try {
                        g.discoverServices();
                    } catch (SecurityException e) {
                        fail();
                    }
                } else {
                    fail();
                }
            });
        }

        @Override
        public void onServicesDiscovered(BluetoothGatt g, int status) {
            handler.post(() -> {
                if (gatt != g) {
                    return;
                }
                BluetoothGattService svc = g.getService(SERVICE);
                if (status != BluetoothGatt.GATT_SUCCESS || svc == null
                        || svc.getCharacteristic(TX) == null || svc.getCharacteristic(RX) == null) {
                    fail();
                    return;
                }
                rx = svc.getCharacteristic(RX);
                try {
                    g.requestMtu(REQUESTED_MTU);
                } catch (SecurityException e) {
                    fail();
                }
            });
        }

        @Override
        @SuppressWarnings("deprecation")
        public void onMtuChanged(BluetoothGatt g, int mtu, int status) {
            handler.post(() -> {
                if (gatt != g) {
                    return;
                }
                maxFrame = (status == BluetoothGatt.GATT_SUCCESS ? mtu : DEFAULT_MTU) - 3;
                BluetoothGattCharacteristic tx = g.getService(SERVICE).getCharacteristic(TX);
                BluetoothGattDescriptor cccd = tx.getDescriptor(CCCD);
                if (cccd == null) {
                    fail();
                    return;
                }
                try {
                    g.setCharacteristicNotification(tx, true);
                    boolean ok;
                    if (Build.VERSION.SDK_INT >= 33) {
                        ok = g.writeDescriptor(cccd, BluetoothGattDescriptor.ENABLE_NOTIFICATION_VALUE)
                                == BluetoothStatusCodes.SUCCESS;
                    } else {
                        cccd.setValue(BluetoothGattDescriptor.ENABLE_NOTIFICATION_VALUE);
                        ok = g.writeDescriptor(cccd);
                    }
                    if (!ok) {
                        fail();
                    }
                } catch (SecurityException e) {
                    fail();
                }
            });
        }

        @Override
        public void onDescriptorWrite(BluetoothGatt g, BluetoothGattDescriptor d, int status) {
            handler.post(() -> {
                if (gatt != g) {
                    return;
                }
                if (status != BluetoothGatt.GATT_SUCCESS) {
                    fail();
                    return;
                }
                handler.removeCallbacks(connectTimeout);
                retryAt.remove(addr);
                if (!linked) {
                    linked = true;
                    listener.onLinkUp(this);
                }
            });
        }

        @Override
        public void onCharacteristicWrite(BluetoothGatt g, BluetoothGattCharacteristic c, int status) {
            handler.post(() -> {
                if (gatt != g) {
                    return;
                }
                handler.removeCallbacks(ackTimeout);
                writeInFlight = false;
                if (status != BluetoothGatt.GATT_SUCCESS) {
                    fail();
                    return;
                }
                pump();
            });
        }

        @Override
        public void onCharacteristicChanged(BluetoothGatt g, BluetoothGattCharacteristic c, byte[] value) {
            deliver(g, c, value);
        }

        @Override
        @SuppressWarnings("deprecation")
        public void onCharacteristicChanged(BluetoothGatt g, BluetoothGattCharacteristic c) {
            if (Build.VERSION.SDK_INT < 33) {
                deliver(g, c, c.getValue());
            }
        }

        private void deliver(BluetoothGatt g, BluetoothGattCharacteristic c, byte[] value) {
            if (!TX.equals(c.getUuid()) || value == null) {
                return;
            }
            byte[] frame = value.clone();
            handler.post(() -> {
                if (gatt == g && linked) {
                    listener.onFrame(id, frame);
                }
            });
        }
    }
}
