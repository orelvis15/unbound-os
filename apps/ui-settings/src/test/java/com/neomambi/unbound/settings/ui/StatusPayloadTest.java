package com.neomambi.unbound.settings.ui;

import static org.junit.Assert.assertEquals;

import com.neomambi.unbound.common.TunnelStatus;

import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;
import org.junit.Test;

/**
 * Bytes de referencia del formato {@code unbound.tunnel.status} v1. La prueba de
 * Rust ({@code status.rs}) decodifica el mismo archivo y comprueba cada campo.
 */
public class StatusPayloadTest {

    static String hex(byte[] b) {
        StringBuilder sb = new StringBuilder();
        for (byte x : b) {
            sb.append(String.format("%02x", x & 0xff));
        }
        return sb.toString();
    }

    static List<String> generate() {
        TunnelStatus st = new TunnelStatus();
        st.requestedMode = 1;
        st.state = TunnelStatus.STATE_READY_TOR;
        st.cause = "verified";
        st.lastFailure = "bootstrap-timeout";
        st.generation = 0x0102030405060708L;
        st.bytesIn = 12_345_678_901L;
        st.bytesOut = 42;
        st.droppedPackets = -1;
        st.sinceMillis = 1_765_000_000_000L;
        st.lockdown = true;
        st.perAppIsolation = false;
        st.engineAvailable = true;
        return List.of(
                hex(StatusPayload.status(7, st, "12,35 GB", "42 B")),
                hex(StatusPayload.lost(8)),
                hex(StatusPayload.status(0, new TunnelStatus(), "0 B", "ñ")));
    }

    @Test
    public void goldenBytes() throws Exception {
        Path path = Path.of(System.getProperty("unbound.statusPayloadGolden"));
        List<String> now = generate();
        if (Boolean.getBoolean("unbound.updateGolden")) {
            Files.write(path, now, StandardCharsets.UTF_8);
            return;
        }
        assertEquals(Files.readAllLines(path, StandardCharsets.UTF_8), now);
    }
}
