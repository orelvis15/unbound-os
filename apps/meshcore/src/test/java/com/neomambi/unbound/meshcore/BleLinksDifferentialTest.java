// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertTrue;

import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.Random;
import org.junit.Before;
import org.junit.Test;

/**
 * {@link BleLinkTable} (Java) y {@link NativeBleLinks} (Rust) con los mismos
 * eventos al azar (semilla fija): mismas órdenes, en el mismo orden, y mismo
 * plazo. En la mitad de las sesiones los eventos siguen a las órdenes, como en
 * Android; en la otra llega cualquier cosa en cualquier momento.
 */
public class BleLinksDifferentialTest {

    private static final int[] MTUS = {-1, 0, 22, 23, 24, 100, 185, 247, 512, 514, 515, 516, 517, 65_535};

    @Before
    public void loadRust() {
        Impl.assumeNative();
    }

    /** Las dos implementaciones a la vez. */
    private static final class Pair {
        final BleLinks java = Impl.JAVA.bleLinks();
        final BleLinks rust = Impl.RUST.bleLinks();
        final List<String> trace = new ArrayList<>();

        List<BleCommand> on(BleEvent e, long now) {
            trace.add(now + " " + e);
            List<BleCommand> want = java.on(e, now);
            String where = String.join("\n", trace.subList(Math.max(0, trace.size() - 12), trace.size()));
            assertEquals(where, want, rust.on(e, now));
            assertEquals(where, java.deadline(), rust.deadline());
            return want;
        }

        void close() {
            java.close();
            rust.close();
        }
    }

    private static String addr(Random r, int n) {
        return String.format("%02X:00:00:00:00:00", r.nextInt(n));
    }

    private static byte[] frame(Random r) {
        byte[] f = new byte[r.nextInt(8) == 0 ? 505 + r.nextInt(12) : r.nextInt(40)];
        r.nextBytes(f);
        return f;
    }

    private static BleEvent anyEvent(Random r, int addrs, long conns) {
        long conn = r.nextInt((int) conns + 2);
        boolean ok = r.nextInt(4) != 0;
        String addr = addr(r, addrs);
        switch (r.nextInt(20)) {
            case 0: return r.nextInt(10) == 0 ? BleEvent.start(ok) : BleEvent.tick();
            case 1: return r.nextInt(40) == 0 ? BleEvent.stop() : BleEvent.tick();
            case 2: return r.nextInt(10) == 0 ? BleEvent.radio(ok) : BleEvent.tick();
            case 3: return BleEvent.opened(ok, r.nextBoolean());
            case 4: case 5: return BleEvent.scanHit(addr);
            case 6: return BleEvent.clientState(conn, ok);
            case 7: return BleEvent.services(conn, ok);
            case 8: return BleEvent.clientMtu(conn, MTUS[r.nextInt(MTUS.length)], ok);
            case 9: return BleEvent.subscribed(conn, ok);
            case 10: return BleEvent.written(conn, ok);
            case 11: return BleEvent.clientFrame(conn, frame(r));
            case 12: return BleEvent.serverGone(addr);
            case 13: return BleEvent.serverMtu(addr, MTUS[r.nextInt(MTUS.length)]);
            case 14: return BleEvent.serverSubscribed(addr, ok);
            case 15: return BleEvent.serverFrame(addr, frame(r));
            case 16: return BleEvent.notified(ok);
            default: return BleEvent.send((r.nextBoolean() ? "c:" : "p:") + addr, frame(r));
        }
    }

    @Test
    public void anythingAtAnyTime() {
        for (int seed = 0; seed < 60; seed++) {
            Random r = new Random(0xb1e0 + seed);
            Pair p = new Pair();
            long now = r.nextInt(1_000_000);
            long conns = 0;
            int addrs = 1 + r.nextInt(12);
            p.on(BleEvent.start(true), now);
            p.on(BleEvent.opened(true, true), now);
            for (int i = 0; i < 2_000; i++) {
                now += r.nextInt(6) == 0 ? r.nextInt(5_000) : r.nextInt(50);
                for (BleCommand c : p.on(anyEvent(r, addrs, conns), now)) conns = Math.max(conns, c.conn);
            }
            p.close();
        }
    }

    /**
     * Un Android simulado: contesta a cada orden, casi siempre bien, con
     * retraso; Bluetooth se apaga y se enciende. Comprueba además lo que el
     * transporte da por hecho de las órdenes.
     */
    @Test
    public void answersLikeAndroid() {
        int links = 0;
        int frames = 0;
        for (int seed = 0; seed < 60; seed++) {
            Random r = new Random(0xa4d0 + seed);
            Pair p = new Pair();
            long now = r.nextInt(1_000_000);
            List<BleEvent> pending = new ArrayList<>();
            Map<String, Integer> up = new HashMap<>();
            Map<Long, Boolean> writing = new HashMap<>();
            boolean radio = true;
            pending.add(BleEvent.start(true));
            int addrs = 1 + r.nextInt(12);
            for (int i = 0; i < 3_000; i++) {
                now += r.nextInt(30);
                BleEvent e;
                long at = p.java.deadline();
                if (at >= 0 && at <= now) {
                    e = BleEvent.tick();
                } else if (!pending.isEmpty() && r.nextInt(4) != 0) {
                    e = pending.remove(0);
                } else if (r.nextInt(400) == 0) {
                    radio = !radio;
                    e = BleEvent.radio(radio);
                } else {
                    String addr = addr(r, addrs);
                    int what = r.nextInt(10);
                    if (what < 2) e = BleEvent.scanHit(addr);
                    else if (what == 2) e = BleEvent.serverMtu(addr, 517);
                    else if (what == 3) e = BleEvent.serverSubscribed(addr, r.nextInt(5) != 0);
                    else if (what == 4 && r.nextInt(5) == 0) e = BleEvent.serverGone(addr);
                    else e = BleEvent.send((r.nextBoolean() ? "c:" : "p:") + addr, frame(r));
                }
                if (e.kind == BleEvent.WRITTEN) writing.remove(e.conn);
                boolean ok = r.nextInt(12) != 0;
                for (BleCommand c : p.on(e, now)) {
                    switch (c.op) {
                        case BleCommand.OPEN: pending.add(BleEvent.opened(ok, true)); break;
                        case BleCommand.CONNECT: pending.add(BleEvent.clientState(c.conn, ok)); break;
                        case BleCommand.DISCOVER: pending.add(BleEvent.services(c.conn, ok)); break;
                        case BleCommand.REQUEST_MTU:
                            pending.add(BleEvent.clientMtu(c.conn, MTUS[r.nextInt(MTUS.length)], ok));
                            break;
                        case BleCommand.SUBSCRIBE: pending.add(BleEvent.subscribed(c.conn, ok)); break;
                        case BleCommand.WRITE:
                            assertTrue("dos escrituras a la vez", writing.put(c.conn, true) == null);
                            if (r.nextInt(30) != 0) pending.add(BleEvent.written(c.conn, ok));
                            frames++;
                            break;
                        case BleCommand.NOTIFY:
                            assertTrue("central sin enlace", up.containsKey("p:" + c.id));
                            assertTrue("trama demasiado grande", c.frame.length <= up.get("p:" + c.id));
                            if (r.nextInt(30) != 0) pending.add(BleEvent.notified(ok));
                            frames++;
                            break;
                        case BleCommand.LINK_UP:
                            assertTrue("enlace repetido " + c.id, up.put(c.id, c.value) == null);
                            links++;
                            break;
                        case BleCommand.LINK_MTU:
                            assertTrue("tamaño de un enlace que no hay", up.put(c.id, c.value) != null);
                            break;
                        case BleCommand.LINK_DOWN:
                            assertTrue("baja de un enlace que no hay", up.remove(c.id) != null);
                            break;
                        case BleCommand.CLOSE:
                            assertTrue("enlaces con la radio cerrada", up.isEmpty());
                            break;
                        default: break;
                    }
                }
            }
            p.on(BleEvent.stop(), now);
            assertEquals(-1, p.java.deadline());
            p.close();
        }
        assertTrue(links + " enlaces", links > 1_000);
        assertTrue(frames + " tramas", frames > 10_000);
    }

    /** Cientos de vecinos que fallan: la lista de reintentos tiene tope en las dos. */
    @Test
    public void manyFailingNeighbours() {
        Random r = new Random(0xfa11);
        Pair p = new Pair();
        p.on(BleEvent.start(true), 0);
        p.on(BleEvent.opened(true, true), 0);
        long now = 0;
        for (int i = 0; i < 20_000; i++) {
            now += r.nextInt(20);
            String addr = String.format("%05X", r.nextInt(600));
            for (BleCommand c : p.on(BleEvent.scanHit(addr), now)) p.on(BleEvent.clientState(c.conn, false), now);
        }
        p.close();
    }
}
