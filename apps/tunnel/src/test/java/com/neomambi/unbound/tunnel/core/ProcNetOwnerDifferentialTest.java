package com.neomambi.unbound.tunnel.core;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertTrue;

import java.io.IOException;
import java.net.InetAddress;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.Locale;
import java.util.Random;

import org.junit.BeforeClass;
import org.junit.Test;

/**
 * Prueba diferencial de la atribución por /proc/net: ficheros con el formato
 * real de tcp, tcp6, udp y udp6 (direcciones en orden del núcleo, IPv4
 * mapeadas, sockets sin conectar) y líneas alteradas al azar (signos, cifras
 * Unicode, campos de más o de menos, CR sueltos, octetos no UTF-8). Las
 * consultas salen de las propias líneas (aciertos) y de variaciones
 * (fallos). Java y Rust tienen que devolver el mismo UID.
 */
public class ProcNetOwnerDifferentialTest {

    static final String HEADER_TCP =
            "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n";
    static final String HEADER_UDP =
            "   sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode ref pointer drops\n";

    @BeforeClass
    public static void requireNative() {
        Impl.requireNative();
    }

    /** Conexión de una línea: direcciones de 16 octetos (IPv4 mapeada) y puertos. */
    static final class Conn {
        final byte[] local;
        final int localPort;
        final byte[] remote;
        final int remotePort;

        Conn(byte[] local, int localPort, byte[] remote, int remotePort) {
            this.local = local;
            this.localPort = localPort;
            this.remote = remote;
            this.remotePort = remotePort;
        }
    }

    static byte[] mapped(byte[] a) {
        if (a.length == 16) {
            return a;
        }
        byte[] m = new byte[16];
        m[10] = (byte) 0xff;
        m[11] = (byte) 0xff;
        System.arraycopy(a, 0, m, 12, 4);
        return m;
    }

    /** Dirección en el formato del núcleo: palabras de 32 bits little-endian. */
    static String kernelHex(byte[] a) {
        StringBuilder sb = new StringBuilder();
        for (int w = 0; w < a.length / 4; w++) {
            for (int b = 3; b >= 0; b--) {
                sb.append(String.format("%02X", a[w * 4 + b] & 0xff));
            }
        }
        return sb.toString();
    }

    static byte[] address(Random r, boolean v6) {
        byte[] a = new byte[v6 ? 16 : 4];
        switch (r.nextInt(6)) {
            case 0:
                break; // 0.0.0.0 o ::
            case 1:
                if (v6) {
                    a[10] = (byte) 0xff;
                    a[11] = (byte) 0xff;
                    a[12] = 10;
                    a[13] = 111;
                    a[15] = (byte) (1 + r.nextInt(3));
                } else {
                    a[0] = 10;
                    a[1] = 111;
                    a[3] = (byte) (1 + r.nextInt(3));
                }
                break;
            default:
                r.nextBytes(a);
        }
        return a;
    }

    static String line(Random r, int index, boolean v6, boolean udp, List<Conn> conns) {
        byte[] l = address(r, v6);
        byte[] rem = r.nextInt(4) == 0 ? new byte[v6 ? 16 : 4] : address(r, v6);
        int lp = r.nextInt(4) == 0 ? 40000 + r.nextInt(3) : r.nextInt(65536);
        int rp = rem.length > 0 && isZero(rem) && r.nextBoolean() ? 0 : r.nextInt(65536);
        int uid = Fuzz.pick(r, 0, 1000, 10057, 10061, 99999, r.nextInt(200000));
        conns.add(new Conn(mapped(l), lp, mapped(rem), rp));
        String hexL = kernelHex(l);
        String hexR = kernelHex(rem);
        if (r.nextInt(10) == 0) {
            hexL = hexL.toLowerCase(Locale.ROOT);
        }
        String base = String.format("%5d: %s:%04X %s:%04X %02X %08X:%08X %02X:%08X %08X %5d %8d %d",
                index, hexL, lp, hexR, rp, udp ? 7 : 1 + r.nextInt(11), 0, 0, 0, 0, 0, uid, 0,
                r.nextInt(1 << 20));
        String tail = udp ? " 2 0000000000000000 0" : " 1 0000000000000000 20 4 30 10 -1";
        return base + tail;
    }

    static boolean isZero(byte[] a) {
        for (byte b : a) {
            if (b != 0) {
                return false;
            }
        }
        return true;
    }

    /** Alteraciones de una línea que pueden cambiar o no su lectura. */
    static String mangle(Random r, String line) {
        switch (r.nextInt(14)) {
            case 0: return line.replaceFirst(":", ":+");
            case 1: return line.replaceFirst(":", ":-");
            case 2: return line.replace(" 1000 ", " \u0661\u0660\u0660\u0660 ");
            case 3: return line.replace(' ', '\t');
            case 4: return "  " + line + "   \u000b";
            case 5: return line.substring(0, r.nextInt(line.length() + 1));
            case 6: return line.replaceFirst("([0-9A-F]{8}):", "$1$1:");
            case 7: return line.replace(":", "");
            case 8: return line + "\r";
            case 9: return line.replaceFirst(" ([0-9]+) ", " +$1 ");
            case 10: return line.replace("0", "\uff10");
            case 11: return Fuzz.mutate(r, line);
            case 12: return Fuzz.text(r, 40);
            default: return line.replaceFirst("\\d+: ", "");
        }
    }

    static String file(Random r, boolean v6, boolean udp, List<Conn> conns) {
        StringBuilder sb = new StringBuilder(udp ? HEADER_UDP : HEADER_TCP);
        int n = r.nextInt(40);
        for (int i = 0; i < n; i++) {
            String l = line(r, i, v6, udp, conns);
            if (r.nextInt(6) == 0) {
                l = mangle(r, l);
            }
            sb.append(l).append(Fuzz.pickOf(r, "\n", "\n", "\n", "\r\n", "\r"));
        }
        if (r.nextInt(10) == 0) {
            sb.setLength(sb.length() - 1);
        }
        return sb.toString();
    }

    static Conn query(Random r, List<Conn> conns) {
        if (!conns.isEmpty() && r.nextInt(4) != 0) {
            Conn c = conns.get(r.nextInt(conns.size()));
            switch (r.nextInt(5)) {
                case 0: return new Conn(c.local, c.localPort, c.remote, c.remotePort + 1);
                case 1: return new Conn(c.local, c.localPort, mapped(new byte[] {10, 111, 0, 53}), 53);
                default: return c;
            }
        }
        return new Conn(mapped(address(r, r.nextBoolean())), r.nextInt(65536),
                mapped(address(r, r.nextBoolean())), r.nextInt(65536));
    }

    @Test
    public void findMatchesOnRealFormatAndFuzzedFiles() {
        Random r = new Random(0x9C0);
        int hits = 0;
        int queries = 0;
        for (int f = 0; f < 3_000; f++) {
            boolean v6 = r.nextBoolean();
            boolean udp = r.nextBoolean();
            List<Conn> conns = new ArrayList<>();
            String text = r.nextInt(30) == 0 ? Fuzz.text(r, 200) : file(r, v6, udp, conns);
            for (int q = 0; q < 8; q++) {
                Conn c = query(r, conns);
                boolean allow = r.nextInt(3) == 0 ? !udp : udp;
                int java = Impl.JAVA.find(text, c.local, c.localPort, c.remote, c.remotePort, allow);
                int rust = Impl.NATIVE.find(text, c.local, c.localPort, c.remote, c.remotePort, allow);
                assertEquals("fichero " + f + " consulta " + q + "\n" + text, java, rust);
                queries++;
                if (java >= 0) {
                    hits++;
                }
            }
        }
        System.out.println("ProcNetOwnerDifferentialTest: " + queries + " consultas, " + hits + " aciertos");
        assertTrue("aciertos: " + hits, hits > queries / 4);
    }

    private static String parse(Impl impl, String field) {
        try {
            return Arrays.toString(impl.address(field)) + "/" + impl.port(field);
        } catch (IllegalArgumentException e) {
            return "IAE";
        }
    }

    @Test
    public void addressAndPortFields() {
        Random r = new Random(0xF1E1D);
        List<String> seeds = List.of("0100007F:1F90", "0000000000000000FFFF000002006F0A:9C40",
                "626E75FD0000756F0000000002000000:C350", "00000000:0000");
        for (int i = 0; i < 30_000; i++) {
            String field;
            switch (r.nextInt(4)) {
                case 0: field = Fuzz.pick(r, seeds); break;
                case 1: field = Fuzz.mutate(r, Fuzz.mutate(r, Fuzz.pick(r, seeds))); break;
                case 2: {
                    String s = Fuzz.pick(r, seeds);
                    int at = r.nextInt(s.length());
                    field = s.substring(0, at) + Fuzz.pickOf(r, "+", "-", "\u0663", "\uff21", "g", ":", " ", "")
                            + s.substring(at + (r.nextBoolean() ? 1 : 0));
                    break;
                }
                default: field = Fuzz.text(r, 12); break;
            }
            assertEquals(field, parse(Impl.JAVA, field), parse(Impl.NATIVE, field));
        }
    }

    @Test
    public void lookupReadsTheSameFiles() throws IOException {
        Random r = new Random(0x100C);
        Path root = Files.createTempDirectory("procnet");
        try {
            Path net = Files.createDirectories(root.resolve("proc/net"));
            String rootText = root.toString() + "/";
            int hits = 0;
            for (int round = 0; round < 200; round++) {
                List<Conn> conns = new ArrayList<>();
                for (String name : new String[] {"tcp", "tcp6", "udp", "udp6"}) {
                    Path p = net.resolve(name);
                    Files.deleteIfExists(p);
                    if (r.nextInt(8) == 0) {
                        continue;
                    }
                    String text = file(r, name.endsWith("6"), name.startsWith("udp"), conns);
                    byte[] bytes = text.getBytes(StandardCharsets.UTF_8);
                    if (r.nextInt(6) == 0) {
                        byte[] junk = Fuzz.utf8ish(r, 30);
                        bytes = Arrays.copyOf(bytes, bytes.length + junk.length);
                        System.arraycopy(junk, 0, bytes, bytes.length - junk.length, junk.length);
                    }
                    Files.write(p, bytes);
                }
                for (int q = 0; q < 20; q++) {
                    Conn c = query(r, conns);
                    int proto = Fuzz.pick(r, 6, 17, 6, 17, 1);
                    InetAddress l = inet(c.local, r);
                    InetAddress rem = inet(c.remote, r);
                    int java = Impl.JAVA.lookup(rootText, proto, l, c.localPort, rem, c.remotePort);
                    int rust = Impl.NATIVE.lookup(rootText, proto, l, c.localPort, rem, c.remotePort);
                    assertEquals("ronda " + round + " consulta " + q, java, rust);
                    if (java >= 0) {
                        hits++;
                    }
                }
            }
            assertTrue("aciertos: " + hits, hits > 100);
        } finally {
            try (var walk = Files.walk(root)) {
                walk.sorted((a, b) -> b.compareTo(a)).forEach(p -> p.toFile().delete());
            }
        }
    }

    private static String outcome(java.util.concurrent.Callable<Object> call) {
        try {
            Object v = call.call();
            return v instanceof byte[] ? Arrays.toString((byte[]) v) : String.valueOf(v);
        } catch (Exception e) {
            return e.getClass().getName();
        }
    }

    @Test
    public void nullArgumentsBehaveAlike() throws IOException {
        InetAddress a = InetAddress.getByName("10.111.0.2");
        for (int proto : new int[] {6, 17, 1, -1}) {
            for (InetAddress l : new InetAddress[] {a, null}) {
                for (InetAddress rem : new InetAddress[] {a, null}) {
                    for (String root : new String[] {"/nonexistent/", null}) {
                        String where = proto + " " + l + " " + rem + " " + root;
                        assertEquals(where,
                                outcome(() -> Impl.JAVA.lookup(root, proto, l, 1, rem, 2)),
                                outcome(() -> Impl.NATIVE.lookup(root, proto, l, 1, rem, 2)));
                    }
                }
            }
        }
        assertEquals(outcome(() -> Impl.JAVA.address(null)), outcome(() -> Impl.NATIVE.address(null)));
        assertEquals(outcome(() -> Impl.JAVA.port(null)), outcome(() -> Impl.NATIVE.port(null)));
    }

    /** InetAddress de una dirección mapeada: a veces como IPv4 (Inet4Address). */
    private static InetAddress inet(byte[] mapped16, Random r) throws IOException {
        boolean v4mapped = mapped16[10] == (byte) 0xff && mapped16[11] == (byte) 0xff && isZero(Arrays.copyOf(mapped16, 10));
        if (v4mapped && r.nextInt(4) != 0) {
            return InetAddress.getByAddress(Arrays.copyOfRange(mapped16, 12, 16));
        }
        return InetAddress.getByAddress(mapped16);
    }
}
