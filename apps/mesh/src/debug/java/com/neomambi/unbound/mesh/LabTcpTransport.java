// SPDX-License-Identifier: GPL-3.0-or-later
package com.neomambi.unbound.mesh;

import android.os.Handler;
import android.util.Log;

import com.neomambi.unbound.meshcore.transport.LengthPrefixedFraming;
import com.neomambi.unbound.meshcore.transport.Link;
import com.neomambi.unbound.meshcore.transport.Transport;
import com.neomambi.unbound.meshcore.transport.TransportListener;

import java.io.BufferedInputStream;
import java.io.BufferedOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.InetAddress;
import java.net.InetSocketAddress;
import java.net.Socket;
import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import java.util.HashSet;
import java.util.Set;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/**
 * Adaptador de laboratorio (solo debug, §11): sustituye a BLE en emuladores.
 * Se conecta a 127.0.0.1:puerto, que "adb reverse" lleva al simulador de
 * enlaces del host. El simulador decide qué nodos se ven (A–B, luego B–C) y
 * nunca deja pasar A–C.
 *
 * Tramas (LengthPrefixedFraming):
 *   cliente → simulador: 'H' + nodo          saludo
 *                        'F' + n + par + datos  trama para el vecino "par"
 *   simulador → cliente: 'U' + par           enlace levantado
 *                        'D' + par           enlace caído
 *                        'F' + n + par + datos  trama del vecino "par"
 */
final class LabTcpTransport implements Transport {

    private static final String TAG = MeshService.TAG;
    /** Igual que BLE con MTU 512. */
    private static final int MAX_FRAME = 509;

    private final String node;
    private final int port;
    private final Handler handler;
    private volatile boolean running;
    private volatile Socket socket;
    private volatile OutputStream out;
    private Thread reader;
    private final Set<String> up = new HashSet<>();
    /**
     * Las tramas se escriben en un hilo propio y en orden, como BleTransport
     * las encola: quien envía (el nodo, a veces desde el hilo principal) no
     * espera a la red.
     */
    private final ExecutorService writer =
            Executors.newSingleThreadExecutor(r -> new Thread(r, "unbound-mesh-lab-write"));

    LabTcpTransport(String node, int port, Handler handler) {
        this.node = node;
        this.port = port;
        this.handler = handler;
    }

    @Override
    public void start(TransportListener listener) {
        if (running) {
            return;
        }
        running = true;
        reader = new Thread(() -> loop(listener), "unbound-mesh-lab");
        reader.start();
    }

    @Override
    public void stop() {
        running = false;
        Socket s = socket;
        if (s != null) {
            try {
                s.close();
            } catch (IOException ignored) {
                // cerrado
            }
        }
    }

    private void loop(TransportListener listener) {
        while (running) {
            try (Socket s = new Socket()) {
                s.connect(new InetSocketAddress(InetAddress.getLoopbackAddress(), port), 3_000);
                s.setTcpNoDelay(true);
                socket = s;
                out = new BufferedOutputStream(s.getOutputStream());
                write(concat(new byte[] {'H'}, node.getBytes(StandardCharsets.UTF_8)));
                Log.i(TAG, "laboratorio conectado como " + node);
                InputStream in = new BufferedInputStream(s.getInputStream());
                byte[] f;
                while (running && (f = LengthPrefixedFraming.read(in)) != null) {
                    handle(listener, f);
                }
            } catch (IOException e) {
                // simulador ausente o reiniciado: se reintenta
            } finally {
                out = null;
                socket = null;
                handler.post(() -> {
                    for (String peer : up) {
                        listener.onLinkDown("lab:" + peer);
                    }
                    up.clear();
                });
            }
            if (running) {
                try {
                    Thread.sleep(2_000);
                } catch (InterruptedException e) {
                    return;
                }
            }
        }
    }

    private void handle(TransportListener listener, byte[] f) {
        if (f.length < 2) {
            return;
        }
        byte kind = f[0];
        if (kind == 'U' || kind == 'D') {
            String peer = new String(f, 1, f.length - 1, StandardCharsets.UTF_8);
            handler.post(() -> {
                if (kind == 'U' && up.add(peer)) {
                    listener.onLinkUp(new LabLink(peer));
                } else if (kind == 'D' && up.remove(peer)) {
                    listener.onLinkDown("lab:" + peer);
                }
            });
        } else if (kind == 'F') {
            int n = f[1] & 0xff;
            if (f.length < 2 + n) {
                return;
            }
            String peer = new String(f, 2, n, StandardCharsets.UTF_8);
            byte[] data = Arrays.copyOfRange(f, 2 + n, f.length);
            handler.post(() -> {
                if (up.contains(peer)) {
                    listener.onFrame("lab:" + peer, data);
                }
            });
        }
    }

    private void write(byte[] frame) throws IOException {
        OutputStream o = out;
        if (o == null) {
            throw new IOException("sin conexión");
        }
        synchronized (this) {
            LengthPrefixedFraming.write(o, frame);
        }
    }

    private static byte[] concat(byte[] a, byte[] b) {
        byte[] r = Arrays.copyOf(a, a.length + b.length);
        System.arraycopy(b, 0, r, a.length, b.length);
        return r;
    }

    private final class LabLink implements Link {
        private final String peer;

        LabLink(String peer) {
            this.peer = peer;
        }

        @Override
        public String id() {
            return "lab:" + peer;
        }

        @Override
        public int maxFrameSize() {
            return MAX_FRAME;
        }

        @Override
        public boolean send(byte[] frame) {
            if (frame == null || frame.length > MAX_FRAME) {
                return false;
            }
            if (out == null) {
                return false;
            }
            byte[] name = peer.getBytes(StandardCharsets.UTF_8);
            byte[] head = new byte[2 + name.length];
            head[0] = 'F';
            head[1] = (byte) name.length;
            System.arraycopy(name, 0, head, 2, name.length);
            byte[] f = concat(head, frame);
            writer.execute(() -> {
                try {
                    write(f);
                } catch (IOException e) {
                    // enlace caído: el bucle de lectura avisa al nodo
                }
            });
            return true;
        }
    }
}
