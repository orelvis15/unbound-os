package com.neomambi.unbound.common;

import static org.junit.Assert.assertEquals;

import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import org.junit.Test;

/**
 * Oráculo de los textos de estado para la versión en Rust (APP-1).
 *
 * <p>Genera los textos que produce esta implementación para una batería de
 * entradas y los compara con {@code rust/apps/settings/tests/golden/status-text.tsv},
 * que la prueba de Rust también lee. Si cambia un texto aquí, regenerar con
 * {@code -Dunbound.updateGolden=true} y la prueba de Rust dirá qué falta portar.
 */
public class StatusTextGoldenTest {

    static final String[] CAUSES = {
        "", "mode-block", "stale-generation", "superseded", "network-changed", "handshake",
        "dns-probe", "tor-probe", "verified", "handshake-timeout", "wg-expired", "wg-no-reply",
        "bootstrap-timeout", "bootstrap-failed", "tor-clock", "verify-timeout", "verify-failed",
        "bridges-locked", "bridges-expired", "bridges-lost", "pt-unsupported", "pt-unavailable", "pt-start", "pt-config", "pt-random",
        "verify-config", "tor-init", "tor-config", "tor-storage", "tor-runtime",
        "protect-failed", "socket-error", "tun-error", "bootstrap 0%", "bootstrap 44%",
        "bootstrap 100%", "invalid-config:", "invalid-config:wg-key", "arrancando",
        "Esperando el consentimiento VPN", "desconocido-xyz", "bootstrap", "BOOTSTRAP 5%",
        "invalid-config", "ñandú ✓",
    };

    static String esc(String s) {
        return s.replace("\\", "\\\\").replace("\t", "\\t").replace("\n", "\\n");
    }

    static List<String> generate() {
        List<String> out = new ArrayList<>();
        for (int state = -1; state <= 6; state++) {
            out.add("label\t" + state + "\t\t\t" + esc(TunnelStatus.label(state)));
        }
        for (String c : CAUSES) {
            out.add("cause\t0\t" + esc(c) + "\t\t" + esc(TunnelStatus.describeCause(c)));
        }
        String[] lasts = {"", "bootstrap-timeout", "tor-clock", "handshake-timeout", "desconocido-xyz", "verified"};
        String[] nows = {"", "bootstrap 44%", "arrancando", "handshake", "bootstrap-timeout", "verified"};
        for (int state = 0; state <= 5; state++) {
            for (String now : nows) {
                for (String last : lasts) {
                    out.add("full\t" + state + "\t" + esc(now) + "\t" + esc(last) + "\t"
                            + esc(TunnelStatus.describeWithLastFailure(state, now, last)));
                }
            }
        }
        return out;
    }

    @Test
    public void goldenMatchesThisImplementation() throws Exception {
        Path path = Path.of(System.getProperty("unbound.statusGolden"));
        List<String> now = generate();
        if (Boolean.getBoolean("unbound.updateGolden")) {
            Files.write(path, now, StandardCharsets.UTF_8);
            return;
        }
        List<String> golden = Files.readAllLines(path, StandardCharsets.UTF_8);
        assertEquals(String.join("\n", golden), String.join("\n", now));
    }
}
