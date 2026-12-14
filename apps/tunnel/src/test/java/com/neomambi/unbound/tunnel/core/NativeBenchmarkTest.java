package com.neomambi.unbound.tunnel.core;

import static org.junit.Assert.assertEquals;

import java.io.BufferedReader;
import java.io.IOException;
import java.io.StringReader;
import java.io.UncheckedIOException;
import java.net.InetAddress;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.security.PublicKey;
import java.util.Arrays;
import java.util.Locale;
import java.util.Map;
import java.util.function.LongSupplier;

import org.junit.Assume;
import org.junit.BeforeClass;
import org.junit.Test;

/**
 * Coste por llamada de Java frente a Rust por JNI en la JVM del anfitrión.
 * Solo con {@code -Punbound.bench=true} (que compila libunboundnet en
 * release). Cada medida es la mediana de 21 lotes tras calentar el JIT.
 */
public class NativeBenchmarkTest {

    private static final int BATCHES = 21;

    @BeforeClass
    public static void onlyWhenAsked() {
        Assume.assumeTrue("medición desactivada (-Punbound.bench=true)", Boolean.getBoolean("unbound.bench"));
        Impl.requireNative();
    }

    /** Mediana en ns por operación de {@code BATCHES} lotes de {@code n} operaciones. */
    private static double median(int n, LongSupplier batch) {
        for (int i = 0; i < 5; i++) {
            batch.getAsLong(); // calentamiento
        }
        double[] perOp = new double[BATCHES];
        for (int i = 0; i < BATCHES; i++) {
            long t0 = System.nanoTime();
            long sink = batch.getAsLong();
            long t1 = System.nanoTime();
            if (sink == Long.MIN_VALUE) {
                throw new AssertionError();
            }
            perOp[i] = (t1 - t0) / (double) n;
        }
        Arrays.sort(perOp);
        return perOp[BATCHES / 2];
    }

    private static void report(String what, double java, double rust) {
        System.out.println(String.format(Locale.ROOT, "MEDIDA | %-44s | Java %10.0f ns | Rust %10.0f ns | x%.2f",
                what, java, rust, rust / java));
    }

    /** Env mínimo: sin trabajo propio, para medir solo el controlador. */
    static final class QuietEnv implements TunnelController.Env {
        long handle;
        int states;

        @Override public boolean establishTun(int mode) {
            return true;
        }
        @Override public String engineConfig(int mode, long generation) {
            return "{}";
        }
        @Override public long startEngine(String configJson, long generation) {
            return ++handle;
        }
        @Override public void stopEngine(long h) {}
        @Override public void scheduleRetry(long delayMillis) {}
        @Override public void cancelRetry() {}
        @Override public void onStateChanged(int state, String cause, long generation) {
            states++;
        }
    }

    @Test
    public void controllerEvents() {
        int n = 20_000;
        double[] change = new double[2];
        double[] stale = new double[2];
        double[] getter = new double[2];
        for (Impl impl : Impl.values()) {
            QuietEnv env = new QuietEnv();
            TunnelControl c = impl.controller(env, () -> 0.5);
            c.start(TunnelController.MODE_TOR, true);
            // Cambio de red: parar motor, interfaz de bloqueo, estado, nueva
            // configuración, interfaz, motor y estado (8 llamadas al Env).
            change[impl.ordinal()] = median(n, () -> {
                for (int i = 0; i < n; i++) {
                    c.onNetworkChanged();
                }
                return c.generation();
            });
            // Evento tardío: sin llamadas al Env (coste de la frontera).
            stale[impl.ordinal()] = median(n, () -> {
                for (int i = 0; i < n; i++) {
                    c.onEngineState(-1, TunnelController.STATE_READY_TOR, "tarde");
                }
                return c.lateEvents();
            });
            getter[impl.ordinal()] = median(n, () -> {
                long s = 0;
                for (int i = 0; i < n; i++) {
                    s += c.state();
                }
                return s;
            });
        }
        report("controlador: cambio de red (8 llamadas Env)", change[0], change[1]);
        report("controlador: evento tardío (sin Env)", stale[0], stale[1]);
        report("controlador: state()", getter[0], getter[1]);
    }

    @Test
    public void bundleVerify() throws Exception {
        byte[] raw = BundleVectors.read("full.unbound");
        Map<String, PublicKey> keys = BundleVectors.trusted();
        int n = 500;
        double[] t = new double[2];
        for (Impl impl : Impl.values()) {
            t[impl.ordinal()] = median(n, () -> {
                long s = 0;
                for (int i = 0; i < n; i++) {
                    try {
                        s += impl.verify(raw, keys, BundleVectors.NOW).issuedAt;
                    } catch (ConfigBundle.BundleException e) {
                        throw new AssertionError(e);
                    }
                }
                return s;
            });
        }
        report("paquete firmado: verify (full.unbound)", t[0], t[1]);
    }

    static String procNet1000() {
        StringBuilder sb = new StringBuilder(ProcNetOwnerDifferentialTest.HEADER_TCP);
        for (int i = 0; i < 1000; i++) {
            sb.append(String.format(Locale.ROOT,
                    "%5d: %08X:%04X %08X:%04X 01 00000000:00000000 00:00000000 00000000 %5d        0 %d 1 0000000000000000 20 4 30 10 -1\n",
                    i, 0x0200_6F0A + (i << 24), 40000 + i, 0x5DB8_D822 + i, 443, 10000 + i, 100000 + i));
        }
        return sb.toString();
    }

    @Test
    public void procNetThousandLines() throws IOException {
        String text = procNet1000();
        byte[] local = ProcNetOwner.mapped(InetAddress.getByName("10.111.0.2"));
        byte[] remote = ProcNetOwner.mapped(InetAddress.getByName("93.184.216.34"));
        // Consulta que no está: recorre las 1000 líneas.
        assertEquals(-1, ProcNetOwner.find(new BufferedReader(new StringReader(text)), local, 1, remote, 443, false));
        assertEquals(-1, NativeProcNetOwner.find(text, local, 1, remote, 443, false));
        int n = 200;
        double java = median(n, () -> {
            long s = 0;
            for (int i = 0; i < n; i++) {
                try {
                    s += ProcNetOwner.find(new BufferedReader(new StringReader(text)), local, 1, remote, 443, false);
                } catch (IOException e) {
                    throw new UncheckedIOException(e);
                }
            }
            return s;
        });
        double rust = median(n, () -> {
            long s = 0;
            for (int i = 0; i < n; i++) {
                s += NativeProcNetOwner.find(text, local, 1, remote, 443, false);
            }
            return s;
        });
        report("/proc/net: find en 1000 líneas (texto)", java, rust);

        Path root = Files.createTempDirectory("procnet-bench");
        Path net = Files.createDirectories(root.resolve("proc/net"));
        Files.write(net.resolve("tcp"), text.getBytes(StandardCharsets.UTF_8));
        Files.write(net.resolve("tcp6"), ProcNetOwnerDifferentialTest.HEADER_TCP.getBytes(StandardCharsets.UTF_8));
        String r = root + "/";
        InetAddress l = InetAddress.getByName("10.111.0.2");
        InetAddress d = InetAddress.getByName("93.184.216.34");
        double javaFile = median(n, () -> {
            long s = 0;
            for (int i = 0; i < n; i++) {
                s += ProcNetOwner.lookup(r, 6, l, 1, d, 443);
            }
            return s;
        });
        double rustFile = median(n, () -> {
            long s = 0;
            for (int i = 0; i < n; i++) {
                s += NativeProcNetOwner.lookup(r, 6, l, 1, d, 443);
            }
            return s;
        });
        report("/proc/net: lookup leyendo tcp+tcp6 (1000 líneas)", javaFile, rustFile);
        Files.delete(net.resolve("tcp"));
        Files.delete(net.resolve("tcp6"));
    }
}
