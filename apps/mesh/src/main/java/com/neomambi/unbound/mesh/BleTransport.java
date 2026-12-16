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
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.content.pm.PackageManager;
import android.os.Build;
import android.os.Handler;
import android.os.ParcelUuid;
import android.os.SystemClock;
import android.util.Log;

import com.neomambi.unbound.meshcore.BleCommand;
import com.neomambi.unbound.meshcore.BleEvent;
import com.neomambi.unbound.meshcore.BleLinks;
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
 * Esta clase solo habla con Android: cada aviso se convierte en un
 * {@link BleEvent} y cada {@link BleCommand}, en una llamada. A quién
 * conectarse, los pasos, las colas, los plazos y los reintentos los decide
 * {@link BleLinks} (en Rust, rust/mesh/src/ble.rs).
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

    private final Context context;
    private final Handler handler;
    private final BleLinks links;
    private final Runnable tick = () -> on(BleEvent.tick());
    private TransportListener listener;
    private boolean listening;
    private boolean released;

    private volatile BluetoothGattServer server;
    private BluetoothGattCharacteristic serverTx;
    private BluetoothLeAdvertiser advertiser;
    private BluetoothLeScanner scanner;

    /** Órdenes por ejecutar: ejecutar una puede dar lugar a otras. */
    private final ArrayDeque<BleCommand> pending = new ArrayDeque<>();
    private boolean executing;
    /** El vecino del escaneo en curso, para la orden CONNECT que provoque. */
    private BluetoothDevice scanned;
    private final Map<Long, Client> clients = new HashMap<>();
    /** Centrales suscritos al servidor propio, por dirección. */
    private final Map<String, BluetoothDevice> subscribers = new HashMap<>();
    private final Map<String, BleLink> live = new HashMap<>();

    BleTransport(Context context, Handler handler, BleLinks links) {
        this.context = context.getApplicationContext();
        this.handler = handler;
        this.links = links;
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
            if (released) {
                return;
            }
            listener = l;
            if (!listening) {
                listening = true;
                context.registerReceiver(radio, new IntentFilter(BluetoothAdapter.ACTION_STATE_CHANGED), null,
                        handler);
            }
            on(BleEvent.start(ready()));
        });
    }

    @Override
    public void stop() {
        handler.post(this::stopNow);
    }

    /** Como {@link #stop()}, y ya no se puede volver a arrancar. */
    void release() {
        handler.post(() -> {
            stopNow();
            released = true;
            links.close();
        });
    }

    private void stopNow() {
        if (listening) {
            listening = false;
            context.unregisterReceiver(radio);
        }
        on(BleEvent.stop());
    }

    /** Bluetooth se enciende o se apaga (también con el modo avión). */
    private final BroadcastReceiver radio = new BroadcastReceiver() {
        @Override
        public void onReceive(Context c, Intent intent) {
            on(BleEvent.radio(ready()));
        }
    };

    private BluetoothAdapter adapter() {
        BluetoothManager bm = context.getSystemService(BluetoothManager.class);
        return bm == null ? null : bm.getAdapter();
    }

    private boolean ready() {
        BluetoothAdapter a = adapter();
        if (a == null || a.getState() != BluetoothAdapter.STATE_ON) {
            Log.i(TAG, "BLE no disponible o apagado");
            return false;
        }
        if (!hasPermissions(context)) {
            Log.i(TAG, "BLE sin permisos de dispositivos cercanos");
            return false;
        }
        return true;
    }

    // ------------------------------------------------------------ eventos y órdenes

    private void post(BleEvent e) {
        handler.post(() -> on(e));
    }

    private void on(BleEvent e) {
        if (released) {
            return;
        }
        pending.addAll(links.on(e, SystemClock.elapsedRealtime()));
        if (executing) {
            return; // las ejecuta, en su turno, quien ya está en el bucle
        }
        executing = true;
        try {
            for (BleCommand c = pending.poll(); c != null; c = pending.poll()) {
                execute(c);
            }
        } finally {
            executing = false;
        }
        handler.removeCallbacks(tick);
        long at = links.deadline();
        if (at >= 0) {
            handler.postDelayed(tick, Math.max(0, at - SystemClock.elapsedRealtime()));
        }
    }

    private void execute(BleCommand c) {
        Client client = clients.get(c.conn);
        switch (c.op) {
            case BleCommand.OPEN:
                open();
                break;
            case BleCommand.CLOSE:
                close();
                break;
            case BleCommand.RESTART_SCAN:
                stopScan();
                try {
                    startScan();
                } catch (SecurityException | IllegalStateException e) {
                    Log.w(TAG, "escaneo BLE no arrancó: " + e.getClass().getSimpleName());
                }
                break;
            case BleCommand.CONNECT:
                connect(c.conn);
                break;
            case BleCommand.DISCOVER:
                if (!client.discover()) {
                    on(BleEvent.services(c.conn, false));
                }
                break;
            case BleCommand.REQUEST_MTU:
                if (!client.requestMtu(c.value)) {
                    on(BleEvent.clientState(c.conn, false));
                }
                break;
            case BleCommand.SUBSCRIBE:
                if (!client.subscribe()) {
                    on(BleEvent.subscribed(c.conn, false));
                }
                break;
            case BleCommand.WRITE:
                if (!client.write(c.frame)) {
                    on(BleEvent.written(c.conn, false));
                }
                break;
            case BleCommand.DISCONNECT:
                clients.remove(c.conn);
                if (client != null) {
                    client.close();
                }
                break;
            case BleCommand.NOTIFY:
                if (!notify(subscribers.get(c.id), c.frame)) {
                    on(BleEvent.notified(false));
                }
                break;
            case BleCommand.LINK_UP: {
                BleLink link = new BleLink(c.id, c.value);
                live.put(c.id, link);
                listener.onLinkUp(link);
                break;
            }
            case BleCommand.LINK_DOWN:
                live.remove(c.id);
                listener.onLinkDown(c.id);
                break;
            case BleCommand.LINK_MTU:
                live.get(c.id).maxFrame = c.value;
                break;
            case BleCommand.FRAME:
                listener.onFrame(c.id, c.frame);
                break;
            default:
                throw new IllegalStateException(c.toString());
        }
    }

    /** Un enlace en uso, visto por el nodo. */
    private final class BleLink implements Link {
        private final String id;
        volatile int maxFrame;

        BleLink(String id, int maxFrame) {
            this.id = id;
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
            post(BleEvent.send(id, frame.clone()));
            return true;
        }
    }

    // ------------------------------------------------------------ servidor, anuncio y escaneo

    private void open() {
        boolean ok = false;
        try {
            openServer();
            startAdvertising();
            startScan();
            ok = true;
            Log.i(TAG, "BLE activo");
        } catch (SecurityException | IllegalStateException e) {
            Log.w(TAG, "BLE no arrancó: " + e.getClass().getSimpleName());
        }
        on(BleEvent.opened(ok, scanner != null));
    }

    private void close() {
        stopScan();
        try {
            if (advertiser != null) {
                advertiser.stopAdvertising(advertiseCallback);
            }
        } catch (SecurityException | IllegalStateException ignored) {
            // adaptador apagado o permisos retirados
        }
        try {
            if (server != null) {
                server.close();
            }
        } catch (SecurityException | IllegalStateException ignored) {
            // adaptador apagado o permisos retirados
        }
        server = null;
        scanner = null;
        advertiser = null;
        subscribers.clear();
        Log.i(TAG, "BLE parado");
    }

    private void openServer() {
        BluetoothManager bm = context.getSystemService(BluetoothManager.class);
        BluetoothGattServer s = bm.openGattServer(context, serverCallback);
        if (s == null) {
            throw new IllegalStateException("sin servidor GATT");
        }
        server = s;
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
        s.addService(svc);
    }

    private void startAdvertising() {
        advertiser = LabTransports.canAdvertise(context) ? adapter().getBluetoothLeAdvertiser() : null;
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

    private void startScan() {
        scanner = adapter().getBluetoothLeScanner();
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
    }

    private void stopScan() {
        try {
            if (scanner != null) {
                scanner.stopScan(scanCallback);
            }
        } catch (SecurityException | IllegalStateException ignored) {
            // adaptador apagado
        }
    }

    private final ScanCallback scanCallback = new ScanCallback() {
        @Override
        public void onScanResult(int callbackType, ScanResult result) {
            BluetoothDevice device = result.getDevice();
            handler.post(() -> {
                scanned = device;
                on(BleEvent.scanHit(device.getAddress()));
                scanned = null;
            });
        }

        @Override
        public void onScanFailed(int errorCode) {
            Log.w(TAG, "escaneo BLE falló: " + errorCode);
        }
    };

    // ------------------------------------------------------------ periférico

    private final BluetoothGattServerCallback serverCallback = new BluetoothGattServerCallback() {
        @Override
        public void onConnectionStateChange(BluetoothDevice device, int status, int newState) {
            if (newState == BluetoothProfile.STATE_DISCONNECTED) {
                String addr = device.getAddress();
                handler.post(() -> {
                    on(BleEvent.serverGone(addr));
                    subscribers.remove(addr);
                });
            }
        }

        @Override
        public void onMtuChanged(BluetoothDevice device, int mtu) {
            post(BleEvent.serverMtu(device.getAddress(), mtu));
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
                if (enable) {
                    subscribers.put(addr, device);
                }
                on(BleEvent.serverSubscribed(addr, enable));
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
            if (ok) {
                post(BleEvent.serverFrame(device.getAddress(), value.clone()));
            }
        }

        @Override
        public void onNotificationSent(BluetoothDevice device, int status) {
            post(BleEvent.notified(status == BluetoothGatt.GATT_SUCCESS));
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

    @SuppressWarnings("deprecation")
    private boolean notify(BluetoothDevice device, byte[] frame) {
        if (device == null || server == null) {
            return false;
        }
        try {
            if (Build.VERSION.SDK_INT >= 33) {
                return server.notifyCharacteristicChanged(device, serverTx, false, frame)
                        == BluetoothStatusCodes.SUCCESS;
            }
            serverTx.setValue(frame);
            return server.notifyCharacteristicChanged(device, serverTx, false);
        } catch (SecurityException | IllegalArgumentException e) {
            return false;
        }
    }

    // ------------------------------------------------------------ central

    private void connect(long conn) {
        Client c = new Client(conn);
        try {
            c.gatt = scanned == null ? null
                    : scanned.connectGatt(context, false, c, BluetoothDevice.TRANSPORT_LE);
        } catch (SecurityException e) {
            c.gatt = null;
        }
        if (c.gatt == null) {
            on(BleEvent.clientState(conn, false));
            return;
        }
        clients.put(conn, c);
    }

    /** Conexión propia con el servidor GATT de un vecino. */
    private final class Client extends BluetoothGattCallback {
        final long conn;
        BluetoothGatt gatt;
        private BluetoothGattCharacteristic rx;
        private BluetoothGattCharacteristic tx;

        Client(long conn) {
            this.conn = conn;
        }

        boolean discover() {
            try {
                return gatt.discoverServices();
            } catch (SecurityException e) {
                return false;
            }
        }

        boolean requestMtu(int mtu) {
            try {
                return gatt.requestMtu(mtu);
            } catch (SecurityException e) {
                return false;
            }
        }

        @SuppressWarnings("deprecation")
        boolean subscribe() {
            BluetoothGattDescriptor cccd = tx.getDescriptor(CCCD);
            if (cccd == null) {
                return false;
            }
            try {
                gatt.setCharacteristicNotification(tx, true);
                if (Build.VERSION.SDK_INT >= 33) {
                    return gatt.writeDescriptor(cccd, BluetoothGattDescriptor.ENABLE_NOTIFICATION_VALUE)
                            == BluetoothStatusCodes.SUCCESS;
                }
                cccd.setValue(BluetoothGattDescriptor.ENABLE_NOTIFICATION_VALUE);
                return gatt.writeDescriptor(cccd);
            } catch (SecurityException e) {
                return false;
            }
        }

        @SuppressWarnings("deprecation")
        boolean write(byte[] frame) {
            try {
                if (Build.VERSION.SDK_INT >= 33) {
                    return gatt.writeCharacteristic(rx, frame, BluetoothGattCharacteristic.WRITE_TYPE_DEFAULT)
                            == BluetoothStatusCodes.SUCCESS;
                }
                rx.setWriteType(BluetoothGattCharacteristic.WRITE_TYPE_DEFAULT);
                rx.setValue(frame);
                return gatt.writeCharacteristic(rx);
            } catch (SecurityException | IllegalArgumentException e) {
                return false;
            }
        }

        void close() {
            try {
                gatt.disconnect();
                gatt.close();
            } catch (SecurityException ignored) {
                // permisos retirados
            }
        }

        @Override
        public void onConnectionStateChange(BluetoothGatt g, int status, int newState) {
            post(BleEvent.clientState(conn,
                    newState == BluetoothProfile.STATE_CONNECTED && status == BluetoothGatt.GATT_SUCCESS));
        }

        @Override
        public void onServicesDiscovered(BluetoothGatt g, int status) {
            handler.post(() -> {
                BluetoothGattService svc = status == BluetoothGatt.GATT_SUCCESS ? g.getService(SERVICE) : null;
                tx = svc == null ? null : svc.getCharacteristic(TX);
                rx = svc == null ? null : svc.getCharacteristic(RX);
                on(BleEvent.services(conn, tx != null && rx != null));
            });
        }

        @Override
        public void onMtuChanged(BluetoothGatt g, int mtu, int status) {
            post(BleEvent.clientMtu(conn, mtu, status == BluetoothGatt.GATT_SUCCESS));
        }

        @Override
        public void onDescriptorWrite(BluetoothGatt g, BluetoothGattDescriptor d, int status) {
            post(BleEvent.subscribed(conn, status == BluetoothGatt.GATT_SUCCESS));
        }

        @Override
        public void onCharacteristicWrite(BluetoothGatt g, BluetoothGattCharacteristic c, int status) {
            post(BleEvent.written(conn, status == BluetoothGatt.GATT_SUCCESS));
        }

        @Override
        public void onCharacteristicChanged(BluetoothGatt g, BluetoothGattCharacteristic c, byte[] value) {
            deliver(c, value);
        }

        @Override
        @SuppressWarnings("deprecation")
        public void onCharacteristicChanged(BluetoothGatt g, BluetoothGattCharacteristic c) {
            if (Build.VERSION.SDK_INT < 33) {
                deliver(c, c.getValue());
            }
        }

        private void deliver(BluetoothGattCharacteristic c, byte[] value) {
            if (TX.equals(c.getUuid()) && value != null) {
                post(BleEvent.clientFrame(conn, value.clone()));
            }
        }
    }
}
