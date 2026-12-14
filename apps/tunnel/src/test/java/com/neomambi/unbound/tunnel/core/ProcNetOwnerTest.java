package com.neomambi.unbound.tunnel.core;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;

import org.junit.Test;
import org.junit.runner.RunWith;
import org.junit.runners.Parameterized;

import java.net.InetAddress;
import java.util.List;

/** Atribución de UID por /proc/net, contra Java y contra Rust. */
@RunWith(Parameterized.class)
public class ProcNetOwnerTest {

    @Parameterized.Parameters(name = "{0}")
    public static List<Object[]> impls() {
        return Impl.both();
    }

    private final Impl impl;

    public ProcNetOwnerTest(Impl impl) {
        this.impl = impl;
        impl.check();
    }

    private static final String HEADER =
            "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n";

    private int find(String body, String local, int lport, String remote, int rport, boolean udp)
            throws Exception {
        return impl.find(HEADER + body,
                ProcNetOwner.mapped(InetAddress.getByName(local)), lport,
                ProcNetOwner.mapped(InetAddress.getByName(remote)), rport, udp);
    }

    @Test
    public void decodesLittleEndianIpv4AndPort() {
        assertArrayEquals(ProcNetOwner.mapped(loopback()), impl.address("0100007F:1F90"));
        assertEquals(8080, impl.port("0100007F:1F90"));
    }

    @Test
    public void findsIpv4ConnectionFromTunAddress() throws Exception {
        // 10.111.0.2:40000 → 10.111.128.5:443, UID 10057
        String body = "   0: 0100007F:1F90 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000 0 1 1\n"
                + "   1: 02006F0A:9C40 05806F0A:01BB 02 00000000:00000000 00:00000000 00000000 10057 0 2 1\n";
        assertEquals(10057, find(body, "10.111.0.2", 40000, "10.111.128.5", 443, false));
        assertEquals(-1, find(body, "10.111.0.2", 40001, "10.111.128.5", 443, false));
        assertEquals(-1, find(body, "10.111.0.2", 40000, "10.111.128.5", 80, false));
    }

    @Test
    public void findsDualStackSocketInTcp6() throws Exception {
        // ::ffff:10.111.0.2:40000 → ::ffff:93.184.216.34:443, UID 10061
        String body = "   0: 0000000000000000FFFF000002006F0A:9C40 0000000000000000FFFF000022D8B85D:01BB "
                + "01 00000000:00000000 00:00000000 00000000 10061 0 3 1\n";
        assertEquals(10061, find(body, "10.111.0.2", 40000, "93.184.216.34", 443, false));
    }

    @Test
    public void findsIpv6Connection() throws Exception {
        // fd75:6e62:6f75::2 → 2001:db8::1, palabras en orden del núcleo
        String body = "   0: 626E75FD0000756F0000000002000000:C350 B80D0120000000000000000001000000:01BB "
                + "01 00000000:00000000 00:00000000 00000000 10070 0 4 1\n";
        assertEquals(10070, find(body, "fd75:6e62:6f75::2", 50000, "2001:db8::1", 443, false));
    }

    @Test
    public void udpFallsBackToUnconnectedSocket() throws Exception {
        String body = "   0: 00000000:D431 00000000:0000 07 00000000:00000000 00:00000000 00000000 10080 0 5 1\n";
        assertEquals(10080, find(body, "10.111.0.2", 54321, "10.111.0.53", 53, true));
        assertEquals("TCP no acepta sockets sin conectar", -1,
                find(body, "10.111.0.2", 54321, "10.111.0.53", 53, false));
    }

    @Test
    public void ignoresMalformedLines() throws Exception {
        String body = "basura\n   0: ZZZ:1 00000000:0000 0A 0 0 0 10000\n";
        assertEquals(-1, find(body, "10.111.0.2", 1, "10.111.0.3", 2, false));
    }

    private static InetAddress loopback() {
        try {
            return InetAddress.getByName("127.0.0.1");
        } catch (Exception e) {
            throw new AssertionError(e);
        }
    }
}
