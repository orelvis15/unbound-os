// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore;

import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.TreeMap;

/**
 * {@link BleLinks} en Java: el oráculo de {@code rust/mesh/src/ble.rs}. Los
 * mapas van ordenados para que las dos implementaciones den las mismas
 * órdenes en el mismo orden.
 */
public final class BleLinkTable implements BleLinks {

    /** Esperas antes de volver a un vecino que falló. */
    private static final long[] BACKOFF_MS = {1_000, 2_000, 4_000, 5_000};
    private static final long NEVER = -1;

    private enum Radio { CLOSED, OPENING, OPEN }

    private enum Step { CONNECTING, DISCOVERING, NEGOTIATING, SUBSCRIBING, LINKED }

    /** Tramas pendientes de un enlace, con tope de octetos. */
    private static final class Queue {
        final ArrayDeque<byte[]> frames = new ArrayDeque<>();
        int bytes;

        void add(byte[] f) {
            if (bytes + f.length > MAX_QUEUED_BYTES) return;
            frames.add(f);
            bytes += f.length;
        }

        byte[] poll() {
            byte[] f = frames.poll();
            if (f != null) bytes -= f.length;
            return f;
        }
    }

    private static final class Central {
        final String addr;
        final Queue queue = new Queue();
        Step step = Step.CONNECTING;
        int maxFrame = frameFor(DEFAULT_MTU);
        boolean writing;
        /** De la conexión hasta que hay enlace; después, de la escritura en curso. */
        long deadline;

        Central(String addr, long deadline) {
            this.addr = addr;
            this.deadline = deadline;
        }

        String id() {
            return "c:" + addr;
        }
    }

    private static final class Peripheral {
        final Queue queue = new Queue();
        int maxFrame;

        Peripheral(int maxFrame) {
            this.maxFrame = maxFrame;
        }
    }

    private static final class Retry {
        final long until;
        final int attempt;

        Retry(long until, int attempt) {
            this.until = until;
            this.attempt = attempt;
        }
    }

    private boolean wanted;
    private Radio radio = Radio.CLOSED;
    private long nextConn = 1;
    private final TreeMap<Long, Central> centrals = new TreeMap<>();
    private final TreeMap<String, Peripheral> peripherals = new TreeMap<>();
    private final TreeMap<String, Integer> serverMtu = new TreeMap<>();
    private final TreeMap<String, Retry> retries = new TreeMap<>();
    /** Central al que se notifica ahora: el servidor va de una en una para todos. */
    private String notifying;
    private String lastNotified = "";
    private long notifyDeadline = NEVER;
    private long scanDeadline = NEVER;
    private long reopenDeadline = NEVER;
    private List<BleCommand> out = new ArrayList<>();

    @Override
    public List<BleCommand> on(BleEvent e, long now) {
        switch (e.kind) {
            case BleEvent.START:
                wanted = true;
                if (e.ok) open();
                break;
            case BleEvent.STOP:
                wanted = false;
                teardown();
                break;
            case BleEvent.RADIO:
                if (!wanted) break;
                if (e.ok) open();
                else teardown();
                break;
            case BleEvent.OPENED:
                opened(e.ok, e.value != 0, now);
                break;
            case BleEvent.SCAN_HIT:
                scanHit(e.addr, now);
                break;
            case BleEvent.SERVER_GONE:
                serverMtu.remove(e.addr);
                dropPeripheral(e.addr, now);
                break;
            case BleEvent.SERVER_MTU:
                serverMtu(e.addr, e.value);
                break;
            case BleEvent.SERVER_SUBSCRIBED:
                if (e.ok) addPeripheral(e.addr);
                else dropPeripheral(e.addr, now);
                break;
            case BleEvent.SERVER_FRAME:
                if (peripherals.containsKey(e.addr)) emit(BleCommand.FRAME, 0, "p:" + e.addr, 0, e.frame);
                break;
            case BleEvent.NOTIFIED:
                if (notifying != null) {
                    endNotify();
                    notifyNext(now);
                }
                break;
            case BleEvent.SEND:
                send(e.addr, e.frame, now);
                break;
            case BleEvent.TICK:
                tick(now);
                break;
            default:
                client(e, now);
                break;
        }
        List<BleCommand> r = out;
        out = new ArrayList<>();
        return r;
    }

    @Override
    public long deadline() {
        long d = NEVER;
        for (Central c : centrals.values()) d = sooner(d, c.deadline);
        return sooner(sooner(sooner(d, notifyDeadline), scanDeadline), reopenDeadline);
    }

    @Override
    public void close() {
        // nada que liberar
    }

    // ------------------------------------------------------------------ radio

    private void open() {
        if (radio != Radio.CLOSED) return;
        radio = Radio.OPENING;
        reopenDeadline = NEVER;
        emit(BleCommand.OPEN, 0, null, 0, null);
    }

    private void opened(boolean ok, boolean scanning, long now) {
        if (radio != Radio.OPENING) return;
        if (ok) {
            radio = Radio.OPEN;
            scanDeadline = scanning ? now + SCAN_RESTART_MS : NEVER;
        } else {
            radio = Radio.CLOSED;
            reopenDeadline = now + REOPEN_MS;
            emit(BleCommand.CLOSE, 0, null, 0, null);
        }
    }

    /** Todos los enlaces abajo y la radio cerrada. No quedan plazos. */
    private void teardown() {
        reopenDeadline = NEVER;
        if (radio == Radio.CLOSED) return;
        for (Map.Entry<Long, Central> c : centrals.entrySet()) hangUp(c.getKey(), c.getValue());
        centrals.clear();
        for (String addr : peripherals.keySet()) emit(BleCommand.LINK_DOWN, 0, "p:" + addr, 0, null);
        peripherals.clear();
        serverMtu.clear();
        retries.clear();
        endNotify();
        scanDeadline = NEVER;
        radio = Radio.CLOSED;
        emit(BleCommand.CLOSE, 0, null, 0, null);
    }

    // ------------------------------------------------------------------ central

    private void scanHit(String addr, long now) {
        if (radio != Radio.OPEN || centrals.size() >= MAX_CENTRAL_LINKS) return;
        for (Central c : centrals.values()) if (c.addr.equals(addr)) return;
        Retry r = retries.get(addr);
        if (r != null && now < r.until) return;
        long conn = nextConn++;
        centrals.put(conn, new Central(addr, now + CONNECT_TIMEOUT_MS));
        emit(BleCommand.CONNECT, conn, addr, 0, null);
    }

    /** Avisos de una conexión propia. Los de una ya cerrada no encuentran su número. */
    private void client(BleEvent e, long now) {
        Central c = centrals.get(e.conn);
        if (c == null) return;
        switch (e.kind) {
            case BleEvent.CLIENT_STATE:
                if (!e.ok) {
                    fail(e.conn, c, now);
                } else if (c.step == Step.CONNECTING) {
                    c.step = Step.DISCOVERING;
                    emit(BleCommand.DISCOVER, e.conn, null, 0, null);
                }
                break;
            case BleEvent.SERVICES:
                if (c.step != Step.DISCOVERING) break;
                if (e.ok) {
                    c.step = Step.NEGOTIATING;
                    emit(BleCommand.REQUEST_MTU, e.conn, null, REQUESTED_MTU, null);
                } else {
                    fail(e.conn, c, now);
                }
                break;
            case BleEvent.CLIENT_MTU:
                clientMtu(e.conn, c, e.value, e.ok);
                break;
            case BleEvent.SUBSCRIBED:
                if (c.step != Step.SUBSCRIBING) break;
                if (e.ok) {
                    c.step = Step.LINKED;
                    c.deadline = NEVER;
                    retries.remove(c.addr);
                    emit(BleCommand.LINK_UP, e.conn, c.id(), c.maxFrame, null);
                } else {
                    fail(e.conn, c, now);
                }
                break;
            case BleEvent.WRITTEN:
                if (!c.writing) break;
                c.writing = false;
                c.deadline = NEVER;
                if (e.ok) writeNext(e.conn, c, now);
                else fail(e.conn, c, now);
                break;
            case BleEvent.CLIENT_FRAME:
                if (c.step == Step.LINKED) emit(BleCommand.FRAME, 0, c.id(), 0, e.frame);
                break;
            default:
                break;
        }
    }

    /**
     * La MTU es de la conexión física, que comparten los dos sentidos: el
     * aviso puede llegar sin haberla pedido, antes de descubrir los servicios
     * o con el enlace en uso. Solo la respuesta a la petición hace avanzar.
     */
    private void clientMtu(long conn, Central c, int mtu, boolean ok) {
        if (c.step == Step.NEGOTIATING) {
            c.maxFrame = frameFor(ok ? mtu : DEFAULT_MTU);
            c.step = Step.SUBSCRIBING;
            emit(BleCommand.SUBSCRIBE, conn, null, 0, null);
        } else if (ok && c.maxFrame != frameFor(mtu)) {
            c.maxFrame = frameFor(mtu);
            if (c.step == Step.LINKED) emit(BleCommand.LINK_MTU, 0, c.id(), c.maxFrame, null);
        }
    }

    private void writeNext(long conn, Central c, long now) {
        if (c.step != Step.LINKED || c.writing) return;
        byte[] f = c.queue.poll();
        if (f == null) return;
        c.writing = true;
        c.deadline = now + ACK_TIMEOUT_MS;
        emit(BleCommand.WRITE, conn, null, 0, f);
    }

    /** Cierra la conexión y apunta cuándo volver: 1, 2, 4 y 5 s. */
    private void fail(long conn, Central c, long now) {
        Retry r = retries.get(c.addr);
        int attempt = r == null || r.until + RETRY_FORGET_MS <= now
                ? 0 : Math.min(r.attempt + 1, BACKOFF_MS.length - 1);
        retries.values().removeIf(x -> x.until + RETRY_FORGET_MS <= now);
        if (retries.size() >= MAX_RETRIES && !retries.containsKey(c.addr)) {
            String oldest = null;
            for (Map.Entry<String, Retry> x : retries.entrySet()) {
                if (oldest == null || x.getValue().until < retries.get(oldest).until) oldest = x.getKey();
            }
            retries.remove(oldest);
        }
        retries.put(c.addr, new Retry(now + BACKOFF_MS[attempt], attempt));
        centrals.remove(conn);
        hangUp(conn, c);
    }

    private void hangUp(long conn, Central c) {
        if (c.step == Step.LINKED) emit(BleCommand.LINK_DOWN, 0, c.id(), 0, null);
        emit(BleCommand.DISCONNECT, conn, null, 0, null);
    }

    // ------------------------------------------------------------------ periférico

    private void serverMtu(String addr, int mtu) {
        if (radio != Radio.OPEN) return;
        serverMtu.put(addr, mtu);
        Peripheral p = peripherals.get(addr);
        if (p != null && p.maxFrame != frameFor(mtu)) {
            p.maxFrame = frameFor(mtu);
            emit(BleCommand.LINK_MTU, 0, "p:" + addr, p.maxFrame, null);
        }
    }

    private void addPeripheral(String addr) {
        if (radio != Radio.OPEN || peripherals.containsKey(addr)) return;
        Peripheral p = new Peripheral(frameFor(serverMtu.getOrDefault(addr, DEFAULT_MTU)));
        peripherals.put(addr, p);
        emit(BleCommand.LINK_UP, 0, "p:" + addr, p.maxFrame, null);
    }

    private void dropPeripheral(String addr, long now) {
        if (peripherals.remove(addr) == null) return;
        emit(BleCommand.LINK_DOWN, 0, "p:" + addr, 0, null);
        if (addr.equals(notifying)) {
            // Su acuse ya no llegará: los demás no tienen por qué esperarlo.
            endNotify();
            notifyNext(now);
        }
    }

    private void endNotify() {
        notifying = null;
        notifyDeadline = NEVER;
    }

    /** Una trama por central y vuelta, para que uno lento no pare a los demás. */
    private void notifyNext(long now) {
        if (notifying != null) return;
        String next = null;
        for (Map.Entry<String, Peripheral> p : peripherals.entrySet()) {
            if (p.getValue().queue.frames.isEmpty()) continue;
            if (p.getKey().compareTo(lastNotified) > 0) {
                next = p.getKey();
                break;
            }
            if (next == null) next = p.getKey();
        }
        if (next == null) return;
        notifying = next;
        lastNotified = next;
        notifyDeadline = now + ACK_TIMEOUT_MS;
        emit(BleCommand.NOTIFY, 0, next, 0, peripherals.get(next).queue.poll());
    }

    // ------------------------------------------------------------------ los dos

    private void send(String linkId, byte[] frame, long now) {
        if (linkId.startsWith("p:")) {
            Peripheral p = peripherals.get(linkId.substring(2));
            if (p == null || frame.length > p.maxFrame) return;
            p.queue.add(frame);
            notifyNext(now);
            return;
        }
        for (Map.Entry<Long, Central> e : centrals.entrySet()) {
            Central c = e.getValue();
            if (!c.id().equals(linkId)) continue;
            if (c.step != Step.LINKED || frame.length > c.maxFrame) return;
            c.queue.add(frame);
            writeNext(e.getKey(), c, now);
            return;
        }
    }

    private void tick(long now) {
        for (Map.Entry<Long, Central> e : new ArrayList<>(centrals.entrySet())) {
            if (due(e.getValue().deadline, now)) fail(e.getKey(), e.getValue(), now);
        }
        if (due(notifyDeadline, now)) {
            endNotify();
            notifyNext(now);
        }
        if (due(scanDeadline, now)) {
            scanDeadline = now + SCAN_RESTART_MS;
            emit(BleCommand.RESTART_SCAN, 0, null, 0, null);
        }
        if (due(reopenDeadline, now)) open();
    }

    private void emit(int op, long conn, String id, int value, byte[] frame) {
        out.add(new BleCommand(op, conn, id, value, frame));
    }

    private static boolean due(long deadline, long now) {
        return deadline != NEVER && deadline <= now;
    }

    private static long sooner(long a, long b) {
        if (a == NEVER) return b;
        return b == NEVER ? a : Math.min(a, b);
    }

    /** Una escritura o notificación gasta 3 octetos de la MTU. */
    static int frameFor(int mtu) {
        return Math.min(Math.max(mtu, DEFAULT_MTU) - 3, MAX_FRAME);
    }
}
