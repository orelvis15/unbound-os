// SPDX-License-Identifier: GPL-3.0-or-later
package com.neomambi.unbound.tunnel.core;

import static com.neomambi.unbound.common.IUnboundTunnel.BRIDGE_ADDRESS;
import static com.neomambi.unbound.common.IUnboundTunnel.BRIDGE_ARGUMENT;
import static com.neomambi.unbound.common.IUnboundTunnel.BRIDGE_CERT;
import static com.neomambi.unbound.common.IUnboundTunnel.BRIDGE_EMPTY;
import static com.neomambi.unbound.common.IUnboundTunnel.BRIDGE_FINGERPRINT;
import static com.neomambi.unbound.common.IUnboundTunnel.BRIDGE_FORMAT;
import static com.neomambi.unbound.common.IUnboundTunnel.BRIDGE_TOO_LONG;
import static com.neomambi.unbound.common.IUnboundTunnel.BRIDGE_TOO_MANY;
import static com.neomambi.unbound.common.IUnboundTunnel.BRIDGE_STUN;
import static com.neomambi.unbound.common.IUnboundTunnel.BRIDGE_UNSUPPORTED;
import static com.neomambi.unbound.common.IUnboundTunnel.BRIDGE_URL;
import static com.neomambi.unbound.tunnel.core.ServiceRuleSet.*;
import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotEquals;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertThrows;
import static org.junit.Assert.assertTrue;

import java.util.Arrays;
import java.util.List;
import java.util.Locale;
import org.junit.Test;
import org.junit.runner.RunWith;
import org.junit.runners.Parameterized;

/** Puentes de Tor que pone la persona (§5.2, NET-05), contra Java y contra Rust. */
@RunWith(Parameterized.class)
public class BridgeRulesTest {

    static final String FP = "4352E58420E68F5E40BF7C74FADDCCD9D1349413";
    static final String CERT = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8gISIjJCUmJygpKissLS4vMDEyMw";
    private static final String DIRECT = "192.0.2.1:443 " + FP;
    static final String WEB = "webtunnel [2001:db8::7]:443 " + FP;
    private static final String SNOW = "snowflake 192.0.2.3:80 " + FP;
    static final String HASH = CERT.substring(0, 43) + "=";
    private static final String OBFS4 = "obfs4 192.0.2.11:443 " + FP + " cert=" + CERT + " iat-mode=0";

    @Parameterized.Parameters(name = "{0}")
    public static List<Object[]> impls() {
        return Impl.both();
    }

    private final ServiceRuleSet rules;

    public BridgeRulesTest(Impl impl) {
        impl.check();
        rules = impl.rules();
    }

    private void accepts(String text, String... lines) {
        BridgeList l = rules.parseBridges(text);
        assertTrue(text + " → " + l, l.ok());
        assertEquals(0, l.line);
        assertEquals(Arrays.asList(lines), l.lines);
    }

    private void rejects(int reason, int line, String text) {
        BridgeList l = rules.parseBridges(text);
        assertFalse(text, l.ok());
        assertEquals(text, reason, l.reason);
        assertEquals(text, line, l.line);
        assertTrue(l.lines.isEmpty());
    }

    @Test
    public void acceptsLinesAsTheyAreHandedOut() {
        accepts(OBFS4, OBFS4);
        accepts(DIRECT, DIRECT);
        accepts("[2001:db8::1]:9001 " + FP, "[2001:db8::1]:9001 " + FP);
        accepts("\r\n# de un amigo\r\n  Bridge " + OBFS4 + "  \r\n\r\n" + DIRECT, OBFS4, DIRECT);
    }

    @Test
    public void tidiesWhatCopyingLeavesBehind() {
        accepts("﻿BRIDGE\tOBFS4 192.0.2.11:443 ​" + FP.toLowerCase(Locale.ROOT) + " cert=" + CERT + "==",
                OBFS4);
        accepts(DIRECT + "\n" + DIRECT.toLowerCase(Locale.ROOT) + "\n" + OBFS4 + "\n"
                + OBFS4.replace("iat-mode=0", "iat-mode=1"), DIRECT, OBFS4);
    }

    @Test
    public void saysWhichLineIsWrongAndWhy() {
        Object[][] cases = {
            {"hola", BRIDGE_FORMAT}, {"Bridge", BRIDGE_FORMAT}, {"obfs4x 192.0.2.1:1 " + FP, BRIDGE_FORMAT},
            {"brİdge " + DIRECT, BRIDGE_FORMAT}, {"obſs4 " + DIRECT, BRIDGE_FORMAT},
            {"meek_lite 192.0.2.3:80 " + FP, BRIDGE_UNSUPPORTED},
            {"snowflake 192.0.2.3:80 x", BRIDGE_FINGERPRINT}, {SNOW, BRIDGE_URL},
            {SNOW + " url=https://b.example", BRIDGE_STUN},
            {"webtunnel sitio.example:443", BRIDGE_ADDRESS}, {"webtunnel [2001:db8::2]:443 x", BRIDGE_FINGERPRINT},
            {WEB, BRIDGE_URL}, {WEB + " url=http://sitio.example/x", BRIDGE_URL},
            {"obfs4", BRIDGE_ADDRESS}, {"obfs4 puente.example:443 " + FP, BRIDGE_ADDRESS},
            {"obfs4 192.0.2.1:0 " + FP, BRIDGE_ADDRESS}, {"obfs4 192.0.2.1:65536 " + FP, BRIDGE_ADDRESS},
            {"obfs4 192.0.2.256:1 " + FP, BRIDGE_ADDRESS}, {"obfs4 2001:db8::1:443 " + FP, BRIDGE_ADDRESS},
            {"obfs4 [fe80::1%25wlan0]:443 " + FP, BRIDGE_ADDRESS},
            {"192.0.2.1:443", BRIDGE_FINGERPRINT}, {"192.0.2.1:443 " + FP.substring(1), BRIDGE_FINGERPRINT},
            {"obfs4 192.0.2.1:443 cert=" + CERT, BRIDGE_FINGERPRINT},
            {DIRECT + " sobra", BRIDGE_ARGUMENT}, {"obfs4 " + DIRECT, BRIDGE_CERT},
            {"obfs4 " + DIRECT + " cert=" + CERT.substring(8), BRIDGE_CERT},
            {"obfs4 " + DIRECT + " cert=" + CERT + " iat-mode=3", BRIDGE_ARGUMENT},
            {"obfs4 " + DIRECT + " cert=" + CERT + " cert=" + CERT, BRIDGE_ARGUMENT},
            {"obfs4 " + DIRECT + " cert=" + CERT + " otro=1", BRIDGE_ARGUMENT},
        };
        for (Object[] c : cases) {
            rejects((int) c[1], 1, (String) c[0]);
            rejects((int) c[1], 3, DIRECT + "\r\n\r" + c[0] + "\n" + OBFS4);
        }
    }

    @Test
    public void snowflake() {
        String least = SNOW + " fingerprint=" + FP + " url=https://b.example ice=stun:s.example:3478,stun:192.0.2.1";
        accepts(least, least);
        accepts("Bridge SnowFlake 192.0.2.3:80 " + FP.toLowerCase(Locale.ROOT)
                + " ice=STUN:S.example:3478,stun:192.0.2.1 url=HTTPS://B.example", least);
        String all = SNOW + " fingerprint=" + FP + " url=https://b.example/x ampcache=https://amp.example/"
                + " fronts=a.example,c.example ice=stun:[2001:db8::1]:1 utls-imitate=helloios_auto utls-nosni=true";
        accepts(all, all);
        Object[][] extras = {
            {"ampcache=https://amp.example/", BRIDGE_ARGUMENT}, {"fronts=a.example,", BRIDGE_ARGUMENT},
            {"front=a.example", BRIDGE_ARGUMENT}, {"utls-imitate=otro", BRIDGE_ARGUMENT},
            {"utls-nosni=1", BRIDGE_ARGUMENT}, {"sqsqueue=https://q.example/x", BRIDGE_ARGUMENT},
            {"proxy=socks5://192.0.2.1:1", BRIDGE_ARGUMENT}, {"ice=stun:s.example", BRIDGE_ARGUMENT},
        };
        for (Object[] e : extras) {
            rejects((int) e[1], 1, least + " " + e[0]);
        }
        for (String ice : new String[] {"", "stun:", "s.example:1", "turn:s.example:1", "stun:s.example:0", "stun:s",
            "stun:2001:db8::1", "stun:s.example:1,", "stun:s.example:1?x"}) {
            rejects(BRIDGE_STUN, 1, SNOW + " url=https://b.example ice=" + ice);
        }
        rejects(BRIDGE_FINGERPRINT, 1, least.replace("fingerprint=4", "fingerprint=5"));
    }

    @Test
    public void acceptsWebtunnel() {
        String line = WEB + " url=https://sitio.example/Ruta%20x/a=b ver=0.0.3";
        accepts(line, line);
        accepts("Bridge WebTunnel [2001:db8::7]:443 " + FP.toLowerCase(Locale.ROOT)
                + " ver=0.0.3 url=HTTPS://Sitio.Example/Ruta%20x/a=b\n" + WEB + " url=https://otro.example", line);
        String all = WEB + " url=https://sitio.example:8443 addr=192.0.2.9:8443 cert=" + HASH
                + " cert-domain=a.example servername=b.example,c.example sni-imitation=d.example ver=0.0.3";
        accepts(all, all);
        accepts(WEB + " url=https://192.0.2.1/x", WEB + " url=https://192.0.2.1/x");
    }

    @Test
    public void webtunnelAddressIsAWebPage() {
        for (String url : new String[] {"", "https://", "https:///x", "http://sitio.example/x", "https:/sitio.example",
            "https://sitio", "https://sitio.example.", "https://-a.example", "https://a_b.example", "https://1.2.3",
            "https://1.2.3.0x4", "https://192.0.2.01", "https://[2001:db8::1]/x", "https://a:b@sitio.example/",
            "https://sitio.example:0/", "https://sitio.example:/", "https://sitio.example/?a=1",
            "https://sitio.example?a=1", "https://sitio.example/#x", "https://sitio.example/%2",
            "https://sitio.example/%zz", "https://sitio.example/\\x", "https://sitio.example/\"x"}) {
            rejects(BRIDGE_URL, 1, WEB + " url=" + url);
        }
        Object[][] extras = {
            {"addr=sitio.example:443", BRIDGE_ADDRESS}, {"addr=192.0.2.1", BRIDGE_ADDRESS},
            {"cert=abc", BRIDGE_CERT}, {"cert=" + CERT.substring(0, 44), BRIDGE_CERT},
            {"cert=" + CERT.substring(0, 42) + "=", BRIDGE_CERT}, {"cert=" + CERT.substring(0, 44) + "=", BRIDGE_CERT},
            {"cert-domain=sitio", BRIDGE_ARGUMENT}, {"servername=a.example,", BRIDGE_ARGUMENT},
            {"ver=", BRIDGE_ARGUMENT}, {"ver=a;b", BRIDGE_ARGUMENT}, {"URL=https://sitio.example/x", BRIDGE_ARGUMENT},
            {"url=https://sitio.example/x", BRIDGE_ARGUMENT}, {"utls=none", BRIDGE_ARGUMENT}, {"sobra", BRIDGE_ARGUMENT},
        };
        for (Object[] e : extras) {
            rejects((int) e[1], 1, WEB + " url=https://sitio.example/x " + e[0]);
        }
    }

    @Test
    public void limits() {
        rejects(BRIDGE_EMPTY, 0, "");
        rejects(BRIDGE_EMPTY, 0, " \n# nada\n ");
        rejects(BRIDGE_EMPTY, 0, " ".repeat(BridgeRules.MAX_TEXT));
        rejects(BRIDGE_TOO_LONG, 0, " ".repeat(BridgeRules.MAX_TEXT + 1));
        String pad = " ".repeat(BridgeRules.MAX_LINE - DIRECT.length());
        accepts(DIRECT + pad, DIRECT);
        rejects(BRIDGE_TOO_LONG, 1, DIRECT + pad + " ");
        StringBuilder many = new StringBuilder();
        for (int i = 1; i <= BridgeRules.MAX_BRIDGES; i++) {
            many.append("192.0.2.").append(i).append(":443 ").append(FP).append('\n');
        }
        assertEquals(BridgeRules.MAX_BRIDGES, rules.parseBridges(many.toString()).lines.size());
        rejects(BRIDGE_TOO_MANY, 65, many + "192.0.2.200:443 " + FP);
        assertThrows(NullPointerException.class, () -> rules.parseBridges(null));
    }

    @Test
    public void acceptedLinesAreStable() {
        // Lo guardado se vuelve a leer igual (TransportStore#ownBridges).
        BridgeList l = rules.parseBridges("bridge " + OBFS4 + "\n" + DIRECT);
        assertEquals(l.lines, rules.parseBridges(String.join("\n", l.lines)).lines);
        assertFalse("los puentes no van a ningún registro", l.toString().contains("192.0.2"));
    }

    private void plan(int action, int remember, boolean readable, int remembered, boolean own, int bundle) {
        assertArrayEquals(new int[] {action, remember}, rules.bridgePlan(readable, remembered, own, bundle));
    }

    @Test
    public void onlyThePersonGoesBackToDirectTor() {
        for (boolean readable : new boolean[] {false, true}) {
            for (boolean own : new boolean[] {false, true}) {
                for (int bundle = BUNDLE_NONE; bundle <= BUNDLE_STALE; bundle++) {
                    int[] p = rules.bridgePlan(readable, REMEMBERED_BRIDGES, own, bundle);
                    assertNotEquals(PLAN_DIRECT, p[0]);
                    assertEquals(REMEMBERED_BRIDGES, p[1]);
                    boolean usable = readable && (own || bundle == BUNDLE_WITH);
                    assertEquals(usable, rules.bridgePlanCause(p[0]) == null);
                }
            }
        }
    }

    @Test
    public void plans() {
        plan(PLAN_DIRECT, REMEMBERED_DIRECT, false, REMEMBERED_DIRECT, false, BUNDLE_NONE);
        plan(PLAN_LOCKED, REMEMBERED_UNKNOWN, false, REMEMBERED_UNKNOWN, false, BUNDLE_NONE);
        plan(PLAN_LOCKED, REMEMBERED_BRIDGES, false, REMEMBERED_BRIDGES, false, BUNDLE_NONE);
        plan(PLAN_OWN, REMEMBERED_BRIDGES, true, REMEMBERED_DIRECT, true, BUNDLE_WITH);
        plan(PLAN_BUNDLE, REMEMBERED_BRIDGES, true, REMEMBERED_DIRECT, false, BUNDLE_WITH);
        plan(PLAN_EXPIRED, REMEMBERED_BRIDGES, true, REMEMBERED_BRIDGES, false, BUNDLE_STALE);
        plan(PLAN_EXPIRED, REMEMBERED_UNKNOWN, true, REMEMBERED_UNKNOWN, false, BUNDLE_STALE);
        plan(PLAN_DIRECT, REMEMBERED_DIRECT, true, REMEMBERED_DIRECT, false, BUNDLE_STALE);
        plan(PLAN_LOST, REMEMBERED_BRIDGES, true, REMEMBERED_BRIDGES, false, BUNDLE_WITHOUT);
        plan(PLAN_DIRECT, REMEMBERED_DIRECT, true, REMEMBERED_UNKNOWN, false, BUNDLE_NONE);
    }

    @Test
    public void causes() {
        assertEquals("bridges-locked", rules.bridgePlanCause(PLAN_LOCKED));
        assertEquals("bridges-expired", rules.bridgePlanCause(PLAN_EXPIRED));
        assertEquals("bridges-lost", rules.bridgePlanCause(PLAN_LOST));
        for (int p : new int[] {PLAN_DIRECT, PLAN_OWN, PLAN_BUNDLE, -1, 99}) {
            assertNull(rules.bridgePlanCause(p));
        }
    }
}
