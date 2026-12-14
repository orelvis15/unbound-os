package com.neomambi.unbound.tunnel.core;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

import org.json.JSONObject;
import org.junit.Test;
import org.junit.runner.RunWith;
import org.junit.runners.Parameterized;

import java.util.List;

/** JSON del motor, contra Java y contra Rust. */
@RunWith(Parameterized.class)
public class EngineConfigTest {

    @Parameterized.Parameters(name = "{0}")
    public static List<Object[]> impls() {
        return Impl.both();
    }

    private final Impl impl;

    public EngineConfigTest(Impl impl) {
        this.impl = impl;
        impl.check();
    }

    @Test
    public void torUsesInternalAddressesAndFixedMtu() throws Exception {
        JSONObject o = new JSONObject(impl.tor(7, "/s", "/c", List.of(), false));
        assertEquals(7, o.getLong("generation"));
        assertEquals("TOR", o.getString("mode"));
        assertEquals(EngineConfig.TUN_MTU, o.getInt("mtu"));
        assertEquals(EngineConfig.TUN_IPV4, o.getJSONObject("tun").getString("ipv4"));
        assertTrue(o.getJSONObject("tor").getBoolean("isolate_by_uid"));
        assertEquals(0, o.getJSONObject("tor").getJSONArray("bridges").length());
    }

    @Test
    public void lowMemoryFlagReachesEngine() throws Exception {
        assertFalse(new JSONObject(impl.tor(1, "/s", "/c", List.of(), false)).getBoolean("low_memory"));
        assertTrue(new JSONObject(impl.tor(1, "/s", "/c", List.of(), false, true)).getBoolean("low_memory"));
    }

    @Test
    public void bridgesOnlyWhenEnabled() throws Exception {
        List<String> b = List.of("192.0.2.3:443 4352E58420E68F5E40BF7C74FADDCCD9D1349413");
        assertEquals(0, new JSONObject(impl.tor(1, "/s", "/c", b, false))
                .getJSONObject("tor").getJSONArray("bridges").length());
        assertEquals(1, new JSONObject(impl.tor(1, "/s", "/c", b, true))
                .getJSONObject("tor").getJSONArray("bridges").length());
    }
}
