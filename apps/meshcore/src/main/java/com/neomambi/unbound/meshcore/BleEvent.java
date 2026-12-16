// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore;

/** Lo que le pasa al transporte Bluetooth LE ({@link BleLinks}). */
public final class BleEvent {

    // Los mismos números que rust/mesh/src/ble.rs.
    public static final int START = 1;
    public static final int STOP = 2;
    public static final int RADIO = 3;
    public static final int OPENED = 4;
    public static final int SCAN_HIT = 5;
    public static final int CLIENT_STATE = 6;
    public static final int SERVICES = 7;
    public static final int CLIENT_MTU = 8;
    public static final int SUBSCRIBED = 9;
    public static final int WRITTEN = 10;
    public static final int CLIENT_FRAME = 11;
    public static final int SERVER_GONE = 12;
    public static final int SERVER_MTU = 13;
    public static final int SERVER_SUBSCRIBED = 14;
    public static final int SERVER_FRAME = 15;
    public static final int NOTIFIED = 16;
    public static final int SEND = 17;
    public static final int TICK = 18;

    public final int kind;
    /** Número de la conexión como central (de {@link BleCommand#CONNECT}). */
    public final long conn;
    /** Dirección del vecino o, en {@link #SEND}, identificador del enlace. */
    public final String addr;
    public final int value;
    public final boolean ok;
    public final byte[] frame;

    private BleEvent(int kind, long conn, String addr, int value, boolean ok, byte[] frame) {
        this.kind = kind;
        this.conn = conn;
        this.addr = addr;
        this.value = value;
        this.ok = ok;
        this.frame = frame;
    }

    /** El nodo pide el transporte; {@code ready}: Bluetooth encendido y con permisos. */
    public static BleEvent start(boolean ready) {
        return new BleEvent(START, 0, null, 0, ready, null);
    }

    public static BleEvent stop() {
        return new BleEvent(STOP, 0, null, 0, false, null);
    }

    /** Bluetooth se enciende o se apaga. */
    public static BleEvent radio(boolean ready) {
        return new BleEvent(RADIO, 0, null, 0, ready, null);
    }

    /** Resultado de {@link BleCommand#OPEN}; {@code scanning}: hay escáner. */
    public static BleEvent opened(boolean ok, boolean scanning) {
        return new BleEvent(OPENED, 0, null, scanning ? 1 : 0, ok, null);
    }

    /** El escaneo ve un vecino con el servicio de la malla. */
    public static BleEvent scanHit(String addr) {
        return new BleEvent(SCAN_HIT, 0, addr, 0, true, null);
    }

    /** Conectado, o desconectado o imposible de conectar. */
    public static BleEvent clientState(long conn, boolean connected) {
        return new BleEvent(CLIENT_STATE, conn, null, 0, connected, null);
    }

    /** Servicios descubiertos; {@code ok}: está el de la malla, con TX y RX. */
    public static BleEvent services(long conn, boolean ok) {
        return new BleEvent(SERVICES, conn, null, 0, ok, null);
    }

    public static BleEvent clientMtu(long conn, int mtu, boolean ok) {
        return new BleEvent(CLIENT_MTU, conn, null, mtu, ok, null);
    }

    /** Notificaciones de TX activadas en el vecino. */
    public static BleEvent subscribed(long conn, boolean ok) {
        return new BleEvent(SUBSCRIBED, conn, null, 0, ok, null);
    }

    /** Acuse de {@link BleCommand#WRITE}, o {@code false} si no se pudo escribir. */
    public static BleEvent written(long conn, boolean ok) {
        return new BleEvent(WRITTEN, conn, null, 0, ok, null);
    }

    /** Notificación recibida por una conexión propia. */
    public static BleEvent clientFrame(long conn, byte[] frame) {
        return new BleEvent(CLIENT_FRAME, conn, null, 0, true, frame);
    }

    /** Un central se desconecta del servidor GATT. */
    public static BleEvent serverGone(String addr) {
        return new BleEvent(SERVER_GONE, 0, addr, 0, false, null);
    }

    public static BleEvent serverMtu(String addr, int mtu) {
        return new BleEvent(SERVER_MTU, 0, addr, mtu, true, null);
    }

    /** Un central activa o desactiva las notificaciones de TX. */
    public static BleEvent serverSubscribed(String addr, boolean enable) {
        return new BleEvent(SERVER_SUBSCRIBED, 0, addr, 0, enable, null);
    }

    /** Un central escribe en RX. */
    public static BleEvent serverFrame(String addr, byte[] frame) {
        return new BleEvent(SERVER_FRAME, 0, addr, 0, true, frame);
    }

    /** Acuse de {@link BleCommand#NOTIFY}, o {@code false} si no se pudo notificar. */
    public static BleEvent notified(boolean ok) {
        return new BleEvent(NOTIFIED, 0, null, 0, ok, null);
    }

    /** El nodo envía una trama por un enlace. */
    public static BleEvent send(String linkId, byte[] frame) {
        return new BleEvent(SEND, 0, linkId, 0, true, frame);
    }

    /** Vence {@link BleLinks#deadline()}. */
    public static BleEvent tick() {
        return new BleEvent(TICK, 0, null, 0, true, null);
    }

    /** Sin el contenido de la trama: solo su tamaño. */
    @Override
    public String toString() {
        return "evento " + kind + " conn=" + conn + " addr=" + addr + " value=" + value + " ok=" + ok
                + " trama=" + (frame == null ? -1 : frame.length);
    }
}
