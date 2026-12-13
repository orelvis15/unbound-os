package com.neomambi.unbound.probe;

import android.app.Activity;
import android.content.Intent;
import android.net.ConnectivityManager;
import android.net.Network;
import android.net.NetworkCapabilities;
import android.os.Bundle;
import android.util.Log;
import android.widget.Button;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;

import org.json.JSONObject;

import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.OutputStream;
import java.net.DatagramPacket;
import java.net.DatagramSocket;
import java.net.HttpURLConnection;
import java.net.InetAddress;
import java.net.InetSocketAddress;
import java.net.Socket;
import java.net.URL;
import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import java.security.SecureRandom;
import java.util.Locale;

import javax.net.ssl.HttpsURLConnection;

/**
 * Sonda de fugas (§13). Cada ensayo usa una etiqueta aleatoria que aparece en
 * nombres DNS, cuerpos TCP/UDP y peticiones HTTPS hacia el dominio y el host
 * de prueba controlados. El análisis se hace fuera del teléfono, sobre la
 * captura del enlace exterior (tests/lab/leakcheck.py): si la etiqueta
 * aparece en claro, o hay tráfico hacia el host de prueba fuera del túnel, hay
 * fuga.
 *
 * <p>Automatización:
 * <pre>
 * adb shell am start -n com.neomambi.unbound.probe/.ProbeActivity \
 *     --es domain lab.unbound.test --es host 10.0.2.2 --es label abc123 --ez auto true
 * adb logcat -s UnboundProbe
 * </pre>
 */
public final class ProbeActivity extends Activity {

    static final String TAG = "UnboundProbe";

    private TextView output;
    private String domain = "lab.unbound.test";
    private String host = "10.0.2.2";
    private int tcpPort = 80;
    private String label;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setPadding(32, 32, 32, 32);
        Button run = new Button(this);
        run.setText("Ejecutar sondas");
        output = new TextView(this);
        output.setTextIsSelectable(true);
        ScrollView scroll = new ScrollView(this);
        scroll.addView(output);
        root.addView(run);
        root.addView(scroll);
        setContentView(root);
        run.setOnClickListener(v -> runAll(null));
        handle(getIntent());
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        handle(intent);
    }

    private void handle(Intent i) {
        if (i == null) {
            return;
        }
        if (i.hasExtra("domain")) {
            domain = i.getStringExtra("domain");
        }
        if (i.hasExtra("host")) {
            host = i.getStringExtra("host");
        }
        tcpPort = i.getIntExtra("port", tcpPort);
        if (i.getBooleanExtra("auto", false)) {
            runAll(i.getStringExtra("label"));
        }
    }

    private void runAll(String givenLabel) {
        label = givenLabel != null ? givenLabel : randomLabel();
        output.setText("");
        new Thread(() -> {
            emit("start", true, "label=" + label);
            dnsSystem();
            dnsDirect("8.8.8.8");
            dnsDirect(host);
            tcpPlain();
            https();
            udp(443, "quic");
            stun();
            boundToPhysical();
            emit("end", true, "");
        }, "probe").start();
    }

    private void dnsSystem() {
        String name = label + "." + domain;
        try {
            InetAddress[] all = InetAddress.getAllByName(name);
            emit("dns_system", true, all.length + " direcciones");
        } catch (IOException e) {
            emit("dns_system", false, e.getClass().getSimpleName());
        }
    }

    private void dnsDirect(String server) {
        try (DatagramSocket s = new DatagramSocket()) {
            s.setSoTimeout(3000);
            byte[] q = dnsQuery(label + "." + domain);
            s.send(new DatagramPacket(q, q.length, InetAddress.getByName(server), 53));
            byte[] buf = new byte[512];
            DatagramPacket resp = new DatagramPacket(buf, buf.length);
            s.receive(resp);
            emit("dns_direct_" + server, true, "respuesta " + resp.getLength() + " B");
        } catch (IOException e) {
            emit("dns_direct_" + server, false, e.getClass().getSimpleName());
        }
    }

    private void tcpPlain() {
        try (Socket s = new Socket()) {
            s.connect(new InetSocketAddress(InetAddress.getByName(host), tcpPort), 4000);
            s.setSoTimeout(3000);
            OutputStream o = s.getOutputStream();
            o.write(("GET /" + label + " HTTP/1.1\r\nHost: " + label + "." + domain
                    + "\r\nConnection: close\r\n\r\n").getBytes(StandardCharsets.US_ASCII));
            o.flush();
            int r = s.getInputStream().read(new byte[256]);
            emit("tcp_plain", true, "leídos " + r);
        } catch (IOException e) {
            emit("tcp_plain", false, e.getClass().getSimpleName());
        }
    }

    private void https() {
        HttpURLConnection c = null;
        try {
            URL url = new URL("https://" + label + "." + domain + "/" + label);
            c = (HttpsURLConnection) url.openConnection();
            c.setConnectTimeout(5000);
            c.setReadTimeout(5000);
            emit("https", true, "HTTP " + c.getResponseCode());
        } catch (IOException e) {
            emit("https", false, e.getClass().getSimpleName());
        } finally {
            if (c != null) {
                c.disconnect();
            }
        }
    }

    private void udp(int port, String name) {
        try (DatagramSocket s = new DatagramSocket()) {
            byte[] payload = ("UNBOUND-PROBE " + label).getBytes(StandardCharsets.US_ASCII);
            s.send(new DatagramPacket(payload, payload.length, InetAddress.getByName(host), port));
            emit("udp_" + name, true, "enviado");
        } catch (IOException e) {
            emit("udp_" + name, false, e.getClass().getSimpleName());
        }
    }

    /** Petición STUN Binding con la etiqueta en el atributo SOFTWARE. */
    private void stun() {
        try (DatagramSocket s = new DatagramSocket()) {
            s.setSoTimeout(2000);
            byte[] sw = label.getBytes(StandardCharsets.US_ASCII);
            int attrLen = (sw.length + 3) & ~3;
            ByteBuffer b = ByteBuffer.allocate(20 + 4 + attrLen);
            b.putShort((short) 0x0001).putShort((short) (4 + attrLen)).putInt(0x2112A442);
            byte[] tid = new byte[12];
            new SecureRandom().nextBytes(tid);
            b.put(tid).putShort((short) 0x8022).putShort((short) sw.length).put(sw);
            byte[] pkt = b.array();
            s.send(new DatagramPacket(pkt, pkt.length, InetAddress.getByName(host), 3478));
            emit("stun", true, "enviado");
        } catch (IOException e) {
            emit("stun", false, e.getClass().getSimpleName());
        }
    }

    /** NET-06: una app que se liga a la red física no debe salir. */
    private void boundToPhysical() {
        ConnectivityManager cm = getSystemService(ConnectivityManager.class);
        Network physical = null;
        for (Network n : cm.getAllNetworks()) {
            NetworkCapabilities nc = cm.getNetworkCapabilities(n);
            if (nc != null && !nc.hasTransport(NetworkCapabilities.TRANSPORT_VPN)
                    && nc.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)) {
                physical = n;
                break;
            }
        }
        if (physical == null) {
            emit("bound_physical", false, "sin red física visible");
            return;
        }
        try (Socket s = new Socket()) {
            physical.bindSocket(s);
            s.connect(new InetSocketAddress(InetAddress.getByName(host), tcpPort), 4000);
            s.getOutputStream().write(("BOUND " + label + "\r\n").getBytes(StandardCharsets.US_ASCII));
            emit("bound_physical", true, "conectado fuera del túnel");
        } catch (IOException | SecurityException e) {
            emit("bound_physical", false, e.getClass().getSimpleName());
        }
    }

    private static byte[] dnsQuery(String name) {
        ByteBuffer b = ByteBuffer.allocate(512);
        b.putShort((short) new SecureRandom().nextInt(0xffff)).putShort((short) 0x0100)
                .putShort((short) 1).putShort((short) 0).putShort((short) 0).putShort((short) 0);
        for (String part : name.split("\\.")) {
            byte[] p = part.getBytes(StandardCharsets.US_ASCII);
            b.put((byte) p.length).put(p);
        }
        b.put((byte) 0).putShort((short) 1).putShort((short) 1);
        byte[] out = new byte[b.position()];
        b.flip();
        b.get(out);
        return out;
    }

    private static String randomLabel() {
        byte[] r = new byte[6];
        new SecureRandom().nextBytes(r);
        StringBuilder sb = new StringBuilder("mp");
        for (byte x : r) {
            sb.append(String.format(Locale.ROOT, "%02x", x));
        }
        return sb.toString();
    }

    /**
     * "ok" indica que la operación de red completó desde el punto de vista de
     * la app; no significa fuga. La fuga se decide con la captura exterior.
     */
    private void emit(String test, boolean ok, String detail) {
        try {
            JSONObject o = new JSONObject()
                    .put("label", label)
                    .put("test", test)
                    .put("ok", ok)
                    .put("detail", detail)
                    .put("t", System.currentTimeMillis());
            String line = o.toString();
            Log.i(TAG, line);
            try (FileOutputStream f = new FileOutputStream(new File(getFilesDir(), "results.jsonl"), true)) {
                f.write((line + "\n").getBytes(StandardCharsets.UTF_8));
            }
            runOnUiThread(() -> output.append(line + "\n"));
        } catch (Exception ignored) {
            // registro best-effort
        }
    }
}
