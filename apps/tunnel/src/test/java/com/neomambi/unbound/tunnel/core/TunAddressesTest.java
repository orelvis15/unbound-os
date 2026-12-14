package com.neomambi.unbound.tunnel.core;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertNotEquals;
import static org.junit.Assert.assertThrows;
import static org.junit.Assert.assertTrue;

import java.net.Inet4Address;
import java.net.Inet6Address;
import java.net.InetAddress;
import java.util.HashSet;
import java.util.Random;
import java.util.Set;

import org.json.JSONObject;
import org.junit.Test;

/** Direcciones internas del túnel al azar (RFC 4193 en IPv6, 10.A.B.0/24 en IPv4). */
public class TunAddressesTest {

    private static byte[] seed(int... v) {
        byte[] b = new byte[v.length];
        for (int i = 0; i < v.length; i++) {
            b[i] = (byte) v[i];
        }
        return b;
    }

    @Test
    public void knownSeedGivesKnownAddresses() {
        TunAddresses t = TunAddresses.fromSeed(seed(0x3a, 0x00, 0x9c, 0xe1, 0xf0, 0xb8, 0x07));
        // 16 + 0xb8 % 239 = 16 + 184 = 200.
        assertEquals("10.200.7.2", t.ipv4);
        assertEquals("10.200.7.53", t.dnsV4);
        assertEquals("fd3a:9c:e1f0::2", t.ipv6);
        assertEquals("fd3a:9c:e1f0::53", t.dnsV6);
    }

    @Test
    public void extremesStayInsideTheirRanges() {
        TunAddresses lo = TunAddresses.fromSeed(seed(0, 0, 0, 0, 0, 0, 0));
        assertEquals("10.16.0.2", lo.ipv4);
        assertEquals("fd00:0:0::2", lo.ipv6);
        TunAddresses hi = TunAddresses.fromSeed(seed(0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff));
        // 16 + 255 % 239 = 32.
        assertEquals("10.32.255.2", hi.ipv4);
        assertEquals("fdff:ffff:ffff::53", hi.dnsV6);
        TunAddresses top = TunAddresses.fromSeed(seed(1, 2, 3, 4, 5, 238, 9));
        assertEquals("10.254.9.53", top.dnsV4);
    }

    @Test
    public void randomOnesAreValidUlaAndPrivateV4() throws Exception {
        Random r = new Random(0x7A11);
        Set<String> prefixes = new HashSet<>();
        for (int i = 0; i < 5_000; i++) {
            TunAddresses t = TunAddresses.random(r);
            InetAddress v4 = InetAddress.getByName(t.ipv4);
            InetAddress d4 = InetAddress.getByName(t.dnsV4);
            InetAddress v6 = InetAddress.getByName(t.ipv6);
            InetAddress d6 = InetAddress.getByName(t.dnsV6);
            assertTrue(v4 instanceof Inet4Address && d4 instanceof Inet4Address);
            assertTrue(v6 instanceof Inet6Address && d6 instanceof Inet6Address);
            byte[] a = v4.getAddress();
            assertEquals(10, a[0]);
            int second = a[1] & 0xff;
            assertTrue(t.ipv4, second >= 16 && second <= 254);
            assertNotEquals(v4, d4);
            byte[] b = v6.getAddress();
            assertEquals((byte) 0xfd, b[0]);  // fd00::/8, L=1
            for (int k = 6; k < 15; k++) {
                assertEquals(t.ipv6, 0, b[k]);  // subred 0 e interfaz ::2
            }
            assertEquals(2, b[15]);
            assertEquals(0x53, d6.getAddress()[15]);
            prefixes.add(t.ipv6.substring(0, t.ipv6.length() - 3));
        }
        assertTrue("prefijos repetidos: " + (5_000 - prefixes.size()), prefixes.size() > 4_990);
    }

    @Test
    public void wrongSeedIsRefused() {
        assertThrows(IllegalArgumentException.class, () -> TunAddresses.fromSeed(null));
        assertThrows(IllegalArgumentException.class, () -> TunAddresses.fromSeed(new byte[6]));
    }

    @Test
    public void fixedOnesAreTheReferenceAndReachTheJson() throws Exception {
        assertEquals(EngineConfig.TUN_IPV6, TunAddresses.FIXED.ipv6);
        TunAddresses t = TunAddresses.random(new Random(5));
        JSONObject tun = new JSONObject(EngineConfig.tor(1, "/s", "/c", null, false, false, t))
                .getJSONObject("tun");
        assertEquals(t.ipv4, tun.getString("ipv4"));
        assertEquals(t.ipv6, tun.getString("ipv6"));
        assertEquals(t.dnsV4, tun.getString("dns_v4"));
        assertEquals(t.dnsV6, tun.getString("dns_v6"));
    }
}
