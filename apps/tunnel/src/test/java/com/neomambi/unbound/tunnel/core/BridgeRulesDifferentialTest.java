// SPDX-License-Identifier: GPL-3.0-or-later
package com.neomambi.unbound.tunnel.core;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertTrue;

import java.util.Random;
import org.junit.Before;
import org.junit.Test;

/** Los mismos textos al azar a las reglas de puentes en Java y en Rust. */
public class BridgeRulesDifferentialTest {

    private static final String[] WORDS = {
        "obfs4", "OBFS4", "Bridge", "br\u0130dge", "snowflake", "meek_lite", "fte", "#", "# x", "=", "a=b",
        "\u017f", "\ud83d\ude00", "\u0000", "\u2028", "\u0085",
    };
    private static final String[] ADDRESSES = {
        "192.0.2.1:443", "1.2.3.4:65535", "255.255.255.255:1", "[2001:db8::1]:443", "[::]:1", "[::1.2.3.4]:5",
        "[1:2:3:4:5:6:7:8]:9", "[1:2:3:4:5:6:7::]:9", "[1:2:3:4:5:6:1.2.3.4]:9",
        "192.0.2.01:443", "1.2.3.4:0", "1.2.3.4:65536", "1.2.3.4:080", "1.2.3:4", "1.2.3.4.5:6", "256.1.1.1:1",
        "[1::2::3]:4", "[1:2:3:4:5:6:7:8::]:9", "[::1:2:3:4:5:6:7:8]:9", "[1.2.3.4::]:9", "[:1]:2", "[12345::]:1",
        "[fe80::1%1]:2", "[]:1", "[:1", "]:1", "[:::]:1", "[::1:]:1",
    };
    private static final String[] FINGERPRINTS = {
        BridgeRulesTest.FP, BridgeRulesTest.FP.toLowerCase(java.util.Locale.ROOT), BridgeRulesTest.FP.substring(1),
    };
    private static final String[] CERTS = {
        "cert=" + BridgeRulesTest.CERT, "cert=" + BridgeRulesTest.CERT + "=", "cert=" + BridgeRulesTest.CERT + "==",
        "cert=" + BridgeRulesTest.CERT + "===", "cert=", "cert", "Cert=" + BridgeRulesTest.CERT,
    };
    private static final String[] MODES = {"iat-mode=0", "iat-mode=2", "", "iat-mode=9", "iat-mode", "iat-mode=00"};
    /** Trozos de una URL: los dos primeros de cada grupo son válidos. */
    private static final String[][] URL = {
        {"https://", "HTTPS://", "http://", "https:/", "https//", "https:///", ""},
        {"sitio.example", "a-1.B2.example", "192.0.2.1", "sitio", "-a.example", "a-.example", "a..example", "1.2.3",
            "a.1b", "192.0.2.256", "u@a.example", "[::1]", "a_b.example", ".example", "a.example.", ""},
        {"", ":8443", ":0", ":", ":65536", ":44x", ":1:2"},
        {"", "/Ruta/%2Fx;a=b,c@d:e", "/", "/%2", "/%", "/%g0", "/?a", "?a", "/#", "/\"", "/\u00f1", "//"},
    };
    private static final String[] WEB_ARGS = {
        "ver=0.0.3", "addr=192.0.2.9:8443", "cert=" + BridgeRulesTest.HASH, "cert-domain=a.example",
        "servername=a.example,b.example", "sni-imitation=a.example", "addr=[::1]:443", "ver=1+b-2.C",
        "ver=", "ver=a_b", "addr=a.example:443", "cert=", "cert=" + BridgeRulesTest.CERT, "cert-domain=a.example,b.example",
        "servername=", "servername=,a.example", "sni-imitation=a", "utls=none", "Ver=1", "x", "=", "url=https://b.example",
    };
    /** Los ocho primeros son válidos. */
    private static final String[] SNOW_ARGS = {
        "fingerprint=" + BridgeRulesTest.FP, "fingerprint=" + BridgeRulesTest.FP.toLowerCase(java.util.Locale.ROOT),
        "fronts=a.example,B.example", "fronts=a.example", "utls-imitate=HelloiOS_auto", "utls-nosni=true",
        "ampcache=https://amp.example/", "utls-imitate=hellorandomizedalpn",
        "fingerprint=", "fingerprint=" + BridgeRulesTest.FP.replace('4', '5'), "fronts=", "fronts=a.example,", "front=a.example",
        "fronts=192.0.2.1", "utls-imitate=", "utls-imitate=hellochrome_99", "utls-nosni=", "utls-nosni=yes", "ampcache=http://a.example",
        "sqsqueue=https://q.example", "proxy=x", "max=1", "ice=stun:x.example", "Ice=stun:x.example", "ice", "\u00f1=1",
    };
    /** Los seis primeros son válidos. */
    private static final String[] STUN = {
        "stun:s.example:3478", "stun:s.example", "STUN:S.example:1", "stun:192.0.2.1", "stun:192.0.2.1:65535",
        "stun:[2001:db8::1]:3478",
        "", "stun:", "stun", "s.example:1", "turn:s.example:1", "stuns:s.example:1", "stun:s", "stun:s.example:0", "stun:s.example:",
        "stun:[2001:db8::1]", "stun:2001:db8::1", "stun:2001:db8::1:1", "stun:s.example:1:2", "stun:u@s.example", "stun:s.example?x",
        "stun:stun:s.example", "stun:1.2.3:4", "stun::1",
    };
    private static final String[] GAPS = {
        " ", " ", " ", " ", "  ", "\t", " ", "﻿", "​", "　", "\n", "\n", "\r\n", "\r", "\n\n", "",
    };

    @Before
    public void needsRust() {
        Impl.requireNative();
    }

    /** Uno de los primeros {@code good} (válidos) tres de cada cuatro veces. */
    private static String pick(Random r, String[] all, int good) {
        return all[r.nextInt(r.nextInt(4) == 0 ? all.length : good)];
    }

    private static String line(Random r) {
        String bridge = pick(r, ADDRESSES, 9) + " " + pick(r, FINGERPRINTS, 2);
        if (r.nextInt(3) == 0) {
            return web(r, "webtunnel " + bridge);
        }
        if (r.nextInt(3) == 0) {
            return snow(r, (r.nextInt(8) == 0 ? "SnowFlake " : "snowflake ") + bridge);
        }
        return r.nextBoolean() ? bridge : "obfs4 " + bridge + " " + pick(r, CERTS, 3) + " " + pick(r, MODES, 3);
    }

    private static String url(Random r) {
        StringBuilder url = new StringBuilder(r.nextInt(30) == 0 ? "URL=" : "url=");
        for (String[] part : URL) {
            url.append(part[r.nextInt(r.nextInt(12) == 0 ? part.length : 2)]);
        }
        return url.toString();
    }

    private static String snow(Random r, String head) {
        java.util.List<String> args = new java.util.ArrayList<>();
        if (r.nextInt(30) != 0) {
            args.add(url(r));
        }
        if (r.nextInt(30) != 0) {
            StringBuilder ice = new StringBuilder("ice=");
            for (int i = r.nextInt(12) == 0 ? 15 + r.nextInt(3) : r.nextInt(3); i >= 0; i--) {
                ice.append(STUN[r.nextInt(r.nextInt(30) == 0 ? STUN.length : 6)]).append(i > 0 ? "," : "");
            }
            args.add(ice.toString());
        }
        for (int i = r.nextInt(4); i > 0; i--) {
            args.add(SNOW_ARGS[r.nextInt(r.nextInt(10) == 0 ? SNOW_ARGS.length : 8)]);
        }
        java.util.Collections.shuffle(args, r);
        return head + " " + String.join(" ", args);
    }

    private static String web(Random r, String head) {
        java.util.List<String> args = new java.util.ArrayList<>();
        if (r.nextInt(30) != 0) {
            args.add(url(r));
        }
        for (int i = r.nextInt(4); i > 0; i--) {
            args.add(WEB_ARGS[r.nextInt(r.nextInt(10) == 0 ? WEB_ARGS.length : 8)]);
        }
        java.util.Collections.shuffle(args, r);
        return head + " " + String.join(" ", args);
    }

    private static String text(Random r) {
        StringBuilder sb = new StringBuilder();
        for (int i = r.nextInt(8); i >= 0; i--) {
            if (r.nextInt(6) == 0) {
                sb.append(WORDS[r.nextInt(WORDS.length)]).append(GAPS[r.nextInt(GAPS.length)]);
            } else {
                sb.append(line(r)).append(GAPS[r.nextInt(GAPS.length)]);
            }
        }
        // De vez en cuando, un carácter cambiado.
        if (sb.length() > 0 && r.nextInt(3) == 0) {
            sb.setCharAt(r.nextInt(sb.length()), (char) (r.nextInt(8) == 0 ? r.nextInt(0x10000) : r.nextInt(0x80)));
        }
        return sb.toString();
    }

    @Test
    public void sameAnswerForAnyText() {
        Random r = new Random(0xB81D6E);
        int accepted = 0;
        int[] reasons = new int[13];
        int webs = 0;
        int snows = 0;
        for (int i = 0; i < 200_000; i++) {
            String t = text(r);
            BridgeList j = ServiceRules.JAVA.parseBridges(t);
            BridgeList n = NativeServiceRules.RUST.parseBridges(t);
            assertEquals(t, j.reason + ":" + j.line, n.reason + ":" + n.line);
            assertEquals(t, j.lines, n.lines);
            accepted += j.ok() ? 1 : 0;
            webs += j.ok() && j.lines.toString().contains("webtunnel") ? 1 : 0;
            snows += j.ok() && j.lines.toString().contains("snowflake") ? 1 : 0;
            reasons[j.reason]++;
        }
        System.out.println("BridgeRulesDifferentialTest: " + accepted + " textos aceptados (" + webs + " con webtunnel, " + snows + " con snowflake), motivos "
                + java.util.Arrays.toString(reasons));
        // La batería llega a las dos ramas y a casi todos los motivos.
        assertTrue("aceptados " + accepted, accepted > 5_000);
        assertTrue("con webtunnel " + webs, webs > 2_000);
        assertTrue("con snowflake " + snows, snows > 1_000);
        for (int reason : new int[] {1, 4, 5, 6, 7, 8, 9, 11, 12}) {
            assertTrue("motivo " + reason + ": " + reasons[reason], reasons[reason] > 20);
        }
    }

    @Test
    public void samePlanForEveryInput() {
        for (int remembered = -3; remembered <= 3; remembered++) {
            for (int bundle = -1; bundle <= 5; bundle++) {
                for (int bits = 0; bits < 4; bits++) {
                    int[] j = ServiceRules.JAVA.bridgePlan((bits & 1) != 0, remembered, (bits & 2) != 0, bundle);
                    int[] n = NativeServiceRules.RUST.bridgePlan((bits & 1) != 0, remembered, (bits & 2) != 0, bundle);
                    assertArrayEquals(remembered + " " + bundle + " " + bits, j, n);
                }
            }
        }
        for (int p = -2; p < 10; p++) {
            assertEquals(ServiceRules.JAVA.bridgePlanCause(p), NativeServiceRules.RUST.bridgePlanCause(p));
        }
    }
}
