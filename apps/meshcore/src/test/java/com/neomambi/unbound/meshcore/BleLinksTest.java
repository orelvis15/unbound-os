// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertThrows;

import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import org.junit.After;
import org.junit.Before;
import org.junit.Test;
import org.junit.runner.RunWith;
import org.junit.runners.Parameterized;

/** Las decisiones del transporte Bluetooth LE, una a una, en Java y en Rust. */
@RunWith(Parameterized.class)
public class BleLinksTest {

    private static final String A = "AA:00:00:00:00:01";
    private static final String B = "BB:00:00:00:00:02";

    @Parameterized.Parameters(name = "{0}")
    public static List<Object[]> implementations() {
        return Impl.parameters();
    }

    @Parameterized.Parameter
    public Impl impl;

    private BleLinks links;
    private long now = 1_000;

    @Before
    public void open() {
        links = impl.bleLinks();
    }

    @After
    public void close() {
        links.close();
    }

    private void expect(BleEvent e, BleCommand... want) {
        assertEquals(e.toString(), Arrays.asList(want), links.on(e, now));
    }

    private static BleCommand cmd(int op) {
        return new BleCommand(op, 0, null, 0, null);
    }

    private static BleCommand conn(int op, long conn) {
        return new BleCommand(op, conn, null, 0, null);
    }

    private static BleCommand link(int op, String id, int value) {
        return new BleCommand(op, 0, id, value, null);
    }

    private static BleCommand connect(long conn, String addr) {
        return new BleCommand(BleCommand.CONNECT, conn, addr, 0, null);
    }

    private static BleCommand write(long conn, byte... frame) {
        return new BleCommand(BleCommand.WRITE, conn, null, 0, frame);
    }

    private static BleCommand notify(String addr, byte... frame) {
        return new BleCommand(BleCommand.NOTIFY, 0, addr, 0, frame);
    }

    private static byte[] frame(int n) {
        return new byte[] {(byte) n};
    }

    /** Transporte en marcha, escaneando. */
    private void started() {
        expect(BleEvent.start(true), cmd(BleCommand.OPEN));
        expect(BleEvent.opened(true, true));
    }

    /** Todos los pasos de una conexión propia, con la MTU que da Android 14 y posteriores. */
    private void linkAsCentral(long conn, String addr) {
        expect(BleEvent.scanHit(addr), connect(conn, addr));
        expect(BleEvent.clientState(conn, true), conn(BleCommand.DISCOVER, conn));
        expect(BleEvent.services(conn, true), new BleCommand(BleCommand.REQUEST_MTU, conn, null, 512, null));
        expect(BleEvent.clientMtu(conn, 517, true), conn(BleCommand.SUBSCRIBE, conn));
        expect(BleEvent.subscribed(conn, true), new BleCommand(BleCommand.LINK_UP, conn, "c:" + addr, 512, null));
    }

    private void linkAsPeripheral(String addr) {
        expect(BleEvent.serverMtu(addr, 517));
        expect(BleEvent.serverSubscribed(addr, true), link(BleCommand.LINK_UP, "p:" + addr, 512));
    }

    @Test
    public void centralLinkGoesStepByStep() {
        started();
        linkAsCentral(1, A);
        expect(BleEvent.scanHit(A)); // ya conectado
        expect(BleEvent.clientFrame(1, frame(9)), new BleCommand(BleCommand.FRAME, 0, "c:" + A, 0, frame(9)));
        expect(BleEvent.clientState(1, false), link(BleCommand.LINK_DOWN, "c:" + A, 0),
                conn(BleCommand.DISCONNECT, 1));
        // Lo que llegue después de esa conexión ya no cuenta.
        expect(BleEvent.clientFrame(1, frame(9)));
        expect(BleEvent.subscribed(1, true));
        expect(BleEvent.clientState(1, true));
    }

    @Test
    public void framesBeforeTheLinkAreIgnored() {
        started();
        expect(BleEvent.scanHit(A), connect(1, A));
        expect(BleEvent.clientFrame(1, frame(1)));
        expect(BleEvent.send("c:" + A, frame(1)));
        expect(BleEvent.serverFrame(A, frame(1)));
        expect(BleEvent.send("p:" + A, frame(1)));
        expect(BleEvent.send("otro", frame(1)));
    }

    @Test
    public void writesGoOneAtATime() {
        started();
        linkAsCentral(1, A);
        expect(BleEvent.send("c:" + A, frame(1)), write(1, (byte) 1));
        assertEquals(now + BleLinks.ACK_TIMEOUT_MS, links.deadline());
        expect(BleEvent.send("c:" + A, frame(2)));
        expect(BleEvent.send("c:" + A, frame(3)));
        expect(BleEvent.written(1, true), write(1, (byte) 2));
        expect(BleEvent.written(1, true), write(1, (byte) 3));
        expect(BleEvent.written(1, true));
        expect(BleEvent.written(1, false)); // sin escritura en curso no es un fallo
        expect(BleEvent.send("c:" + A, frame(4)), write(1, (byte) 4));
        expect(BleEvent.written(1, false), link(BleCommand.LINK_DOWN, "c:" + A, 0), conn(BleCommand.DISCONNECT, 1));
    }

    @Test
    public void unacknowledgedWriteDropsTheLink() {
        started();
        linkAsCentral(1, A);
        expect(BleEvent.send("c:" + A, frame(1)), write(1, (byte) 1));
        now += BleLinks.ACK_TIMEOUT_MS - 1;
        expect(BleEvent.tick());
        now += 1;
        expect(BleEvent.tick(), link(BleCommand.LINK_DOWN, "c:" + A, 0), conn(BleCommand.DISCONNECT, 1));
    }

    /** Un mensaje del tamaño máximo cabe entero por cualquiera de los dos enlaces. */
    @Test
    public void largestMessageFitsInEitherQueue() {
        started();
        linkAsCentral(1, A);
        linkAsPeripheral(B);
        int fragments = 120;
        byte[] fragment = new byte[190];
        int written = 0;
        int notified = 0;
        for (int i = 0; i < fragments; i++) {
            written += links.on(BleEvent.send("c:" + A, fragment), now).size();
            notified += links.on(BleEvent.send("p:" + B, fragment), now).size();
        }
        while (!links.on(BleEvent.written(1, true), now).isEmpty()) written++;
        while (!links.on(BleEvent.notified(true), now).isEmpty()) notified++;
        assertEquals(fragments, written);
        assertEquals(fragments, notified);
    }

    @Test
    public void queueHasALimitInBytes() {
        started();
        linkAsCentral(1, A);
        byte[] f = new byte[512];
        int fit = BleLinks.MAX_QUEUED_BYTES / f.length;
        for (int i = 0; i < fit + 50; i++) links.on(BleEvent.send("c:" + A, f), now);
        int more = 0;
        while (!links.on(BleEvent.written(1, true), now).isEmpty()) more++;
        assertEquals(fit, more); // además de la primera, que salió sin esperar
    }

    @Test
    public void retriesWaitLongerEachTime() {
        started();
        long conn = 1;
        for (long wait : new long[] {1_000, 2_000, 4_000, 5_000, 5_000}) {
            expect(BleEvent.scanHit(A), connect(conn, A));
            expect(BleEvent.clientState(conn, false), conn(BleCommand.DISCONNECT, conn));
            now += wait - 1;
            expect(BleEvent.scanHit(A));
            now += 1;
            conn++;
        }
        // Un enlace que funciona borra la cuenta.
        linkAsCentral(conn, A);
        expect(BleEvent.clientState(conn, false), link(BleCommand.LINK_DOWN, "c:" + A, 0),
                conn(BleCommand.DISCONNECT, conn));
        now += 1_000;
        expect(BleEvent.scanHit(A), connect(conn + 1, A));
        // Y también un minuto sin fallar.
        expect(BleEvent.clientState(conn + 1, false), conn(BleCommand.DISCONNECT, conn + 1));
        now += 2_000 + BleLinks.RETRY_FORGET_MS;
        expect(BleEvent.scanHit(A), connect(conn + 2, A));
        expect(BleEvent.clientState(conn + 2, false), conn(BleCommand.DISCONNECT, conn + 2));
        now += 1_000;
        expect(BleEvent.scanHit(A), connect(conn + 3, A));
    }

    @Test
    public void stalledConnectionGivesUp() {
        started();
        expect(BleEvent.scanHit(A), connect(1, A));
        expect(BleEvent.clientState(1, true), conn(BleCommand.DISCOVER, 1));
        assertEquals(now + BleLinks.CONNECT_TIMEOUT_MS, links.deadline());
        now += BleLinks.CONNECT_TIMEOUT_MS;
        expect(BleEvent.tick(), conn(BleCommand.DISCONNECT, 1));
    }

    @Test
    public void eachFailedStepCloses() {
        started();
        BleEvent[][] until = {
            {},
            {BleEvent.clientState(1, true)},
            {BleEvent.clientState(1, true), BleEvent.services(1, true), BleEvent.clientMtu(1, 517, true)},
        };
        BleEvent[] failure = {BleEvent.clientState(1, false), BleEvent.services(1, false),
            BleEvent.subscribed(1, false)};
        for (int i = 0; i < until.length; i++) {
            BleLinks l = impl.bleLinks();
            l.on(BleEvent.start(true), now);
            l.on(BleEvent.opened(true, true), now);
            l.on(BleEvent.scanHit(A), now);
            for (BleEvent e : until[i]) l.on(e, now);
            assertEquals(failure[i].toString(), List.of(conn(BleCommand.DISCONNECT, 1)), l.on(failure[i], now));
            l.close();
        }
    }

    @Test
    public void atMostSevenConnections() {
        started();
        for (int i = 1; i <= BleLinks.MAX_CENTRAL_LINKS; i++) expect(BleEvent.scanHit("X" + i), connect(i, "X" + i));
        expect(BleEvent.scanHit(A));
        expect(BleEvent.clientState(3, false), conn(BleCommand.DISCONNECT, 3));
        expect(BleEvent.scanHit(A), connect(8, A));
    }

    /**
     * La MTU se negocia una vez por conexión física. Si el vecino ya la pidió en
     * el otro sentido, el aviso llega antes de descubrir los servicios, o con el
     * enlace en uso: no hay que volver a activar notificaciones ni cerrar.
     */
    @Test
    public void unsolicitedMtuOnlyChangesTheFrameSize() {
        started();
        expect(BleEvent.scanHit(A), connect(1, A));
        expect(BleEvent.clientMtu(1, 100, true));
        expect(BleEvent.clientState(1, true), conn(BleCommand.DISCOVER, 1));
        expect(BleEvent.clientMtu(1, 200, true));
        expect(BleEvent.services(1, true), new BleCommand(BleCommand.REQUEST_MTU, 1, null, 512, null));
        expect(BleEvent.clientMtu(1, 247, true), conn(BleCommand.SUBSCRIBE, 1));
        expect(BleEvent.clientMtu(1, 247, true));
        expect(BleEvent.subscribed(1, true), new BleCommand(BleCommand.LINK_UP, 1, "c:" + A, 244, null));
        expect(BleEvent.clientMtu(1, 517, true), link(BleCommand.LINK_MTU, "c:" + A, 512));
        expect(BleEvent.clientMtu(1, 23, false));
        linkAsPeripheral(B);
        expect(BleEvent.serverMtu(B, 185), link(BleCommand.LINK_MTU, "p:" + B, 182));
        expect(BleEvent.serverMtu(B, 185));
    }

    /** MTU 517 (Android 14 y posteriores) daría 514; GATT no admite más de 512. */
    @Test
    public void frameNeverExceedsAnAttribute() {
        started();
        linkAsCentral(1, A);
        expect(BleEvent.send("c:" + A, new byte[513]));
        expect(BleEvent.send("c:" + A, new byte[512]), write(1, new byte[512]));
        // Sin negociar, 20 octetos; y una MTU imposible cuenta como la mínima.
        expect(BleEvent.serverSubscribed(B, true), link(BleCommand.LINK_UP, "p:" + B, 20));
        expect(BleEvent.serverMtu(B, 5));
        expect(BleEvent.send("p:" + B, new byte[21]));
        expect(BleEvent.send("p:" + B, new byte[20]), notify(B, new byte[20]));
    }

    @Test
    public void failedMtuFallsBackToTheMinimum() {
        started();
        expect(BleEvent.scanHit(A), connect(1, A));
        expect(BleEvent.clientState(1, true), conn(BleCommand.DISCOVER, 1));
        expect(BleEvent.services(1, true), new BleCommand(BleCommand.REQUEST_MTU, 1, null, 512, null));
        expect(BleEvent.clientMtu(1, 517, false), conn(BleCommand.SUBSCRIBE, 1));
        expect(BleEvent.subscribed(1, true), new BleCommand(BleCommand.LINK_UP, 1, "c:" + A, 20, null));
    }

    @Test
    public void notificationsTakeTurnsBetweenCentrals() {
        started();
        linkAsPeripheral(A);
        linkAsPeripheral(B);
        expect(BleEvent.send("p:" + A, frame(1)), notify(A, (byte) 1));
        expect(BleEvent.send("p:" + A, frame(2)));
        expect(BleEvent.send("p:" + A, frame(3)));
        expect(BleEvent.send("p:" + B, frame(4)));
        expect(BleEvent.notified(true), notify(B, (byte) 4));
        expect(BleEvent.notified(false), notify(A, (byte) 2)); // la que falla no se repite
        now += BleLinks.ACK_TIMEOUT_MS;
        expect(BleEvent.tick(), notify(A, (byte) 3)); // sin acuse tampoco se para
        expect(BleEvent.notified(true));
        expect(BleEvent.notified(true));
    }

    @Test
    public void centralThatLeavesDoesNotHoldTheOthers() {
        started();
        linkAsPeripheral(A);
        linkAsPeripheral(B);
        expect(BleEvent.send("p:" + A, frame(1)), notify(A, (byte) 1));
        expect(BleEvent.send("p:" + B, frame(2)));
        expect(BleEvent.serverGone(A), link(BleCommand.LINK_DOWN, "p:" + A, 0), notify(B, (byte) 2));
        expect(BleEvent.serverGone(A));
        expect(BleEvent.serverSubscribed(B, false), link(BleCommand.LINK_DOWN, "p:" + B, 0));
        expect(BleEvent.serverFrame(B, frame(3)));
        assertEquals(now + BleLinks.SCAN_RESTART_MS, links.deadline());
    }

    @Test
    public void scanRestartsEveryThirtySeconds() {
        started();
        for (int i = 0; i < 3; i++) {
            assertEquals(now + BleLinks.SCAN_RESTART_MS, links.deadline());
            now += BleLinks.SCAN_RESTART_MS;
            expect(BleEvent.tick(), cmd(BleCommand.RESTART_SCAN));
        }
    }

    @Test
    public void withoutScannerThereIsNothingToRestart() {
        expect(BleEvent.start(true), cmd(BleCommand.OPEN));
        expect(BleEvent.opened(true, false));
        assertEquals(-1, links.deadline());
        linkAsPeripheral(A);
    }

    /** El fallo que tenía el transporte Java: tras apagar y encender no volvía. */
    @Test
    public void bluetoothOffAndOn() {
        started();
        linkAsCentral(1, A);
        linkAsPeripheral(B);
        expect(BleEvent.send("c:" + A, frame(1)), write(1, (byte) 1));
        expect(BleEvent.radio(false), link(BleCommand.LINK_DOWN, "c:" + A, 0), conn(BleCommand.DISCONNECT, 1),
                link(BleCommand.LINK_DOWN, "p:" + B, 0), cmd(BleCommand.CLOSE));
        assertEquals(-1, links.deadline());
        expect(BleEvent.radio(false));
        expect(BleEvent.scanHit(A));
        expect(BleEvent.serverSubscribed(B, true));
        expect(BleEvent.radio(true), cmd(BleCommand.OPEN));
        expect(BleEvent.radio(true));
        expect(BleEvent.opened(true, true));
        linkAsCentral(2, A);
        linkAsPeripheral(B);
    }

    /** El otro: arrancado con Bluetooth apagado, no se enteraba de que se encendía. */
    @Test
    public void bluetoothTurnedOnAfterTheService() {
        expect(BleEvent.radio(true)); // nadie ha pedido el transporte
        expect(BleEvent.start(false));
        assertEquals(-1, links.deadline());
        expect(BleEvent.radio(true), cmd(BleCommand.OPEN));
        expect(BleEvent.opened(true, true));
        expect(BleEvent.stop(), cmd(BleCommand.CLOSE));
        expect(BleEvent.radio(false));
        expect(BleEvent.radio(true));
    }

    @Test
    public void failedOpenIsTriedAgain() {
        expect(BleEvent.start(true), cmd(BleCommand.OPEN));
        expect(BleEvent.start(true));
        expect(BleEvent.opened(false, false), cmd(BleCommand.CLOSE));
        assertEquals(now + BleLinks.REOPEN_MS, links.deadline());
        expect(BleEvent.opened(true, true)); // respuesta que nadie espera
        now += BleLinks.REOPEN_MS;
        expect(BleEvent.tick(), cmd(BleCommand.OPEN));
        assertEquals(-1, links.deadline());
        expect(BleEvent.opened(false, false), cmd(BleCommand.CLOSE));
        expect(BleEvent.stop());
        assertEquals(-1, links.deadline());
    }

    @Test
    public void eventTextHidesTheFrame() {
        byte[] secret = "secreto".getBytes(java.nio.charset.StandardCharsets.UTF_8);
        List<Object> all = new ArrayList<>(List.of(BleEvent.send("c:" + A, secret), write(1, secret)));
        for (Object o : all) {
            assertEquals(-1, o.toString().indexOf("secreto"));
            assertEquals(-1, o.toString().indexOf("115, 101"));
        }
    }

    @Test
    public void closedCoreRejectsEvents() {
        if (impl != Impl.RUST) return;
        links.close();
        links.close();
        assertThrows(IllegalStateException.class, () -> links.on(BleEvent.tick(), now));
    }
}
