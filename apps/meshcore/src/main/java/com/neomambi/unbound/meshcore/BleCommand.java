// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore;

import java.util.Arrays;
import java.util.Objects;

/** Lo que {@link BleLinks} manda hacer al transporte Bluetooth LE. */
public final class BleCommand {

    // Los mismos números que rust/mesh/src/ble.rs.
    /** Abrir el servidor GATT, anunciarse y escanear; se contesta con OPENED. */
    public static final int OPEN = 1;
    /** Cerrar servidor, anuncio y escaneo. */
    public static final int CLOSE = 2;
    public static final int RESTART_SCAN = 3;
    /** Conectarse al vecino {@link #id} con el número {@link #conn}. */
    public static final int CONNECT = 4;
    public static final int DISCOVER = 5;
    /** Pedir la MTU {@link #value}. */
    public static final int REQUEST_MTU = 6;
    /** Activar las notificaciones de TX del vecino. */
    public static final int SUBSCRIBE = 7;
    /** Escribir {@link #frame} en RX. */
    public static final int WRITE = 8;
    public static final int DISCONNECT = 9;
    /** Notificar {@link #frame} por TX al central {@link #id}. */
    public static final int NOTIFY = 10;
    /** El enlace {@link #id} sirve, con tramas de hasta {@link #value}. */
    public static final int LINK_UP = 11;
    public static final int LINK_DOWN = 12;
    /** Cambia el tamaño máximo de trama del enlace {@link #id}. */
    public static final int LINK_MTU = 13;
    /** Entregar al nodo {@link #frame}, recibida por el enlace {@link #id}. */
    public static final int FRAME = 14;

    public final int op;
    public final long conn;
    public final String id;
    public final int value;
    public final byte[] frame;

    BleCommand(int op, long conn, String id, int value, byte[] frame) {
        this.op = op;
        this.conn = conn;
        this.id = id;
        this.value = value;
        this.frame = frame;
    }

    @Override
    public boolean equals(Object o) {
        if (!(o instanceof BleCommand)) return false;
        BleCommand c = (BleCommand) o;
        return op == c.op && conn == c.conn && value == c.value && Objects.equals(id, c.id)
                && Arrays.equals(frame, c.frame);
    }

    @Override
    public int hashCode() {
        return Objects.hash(op, conn, id, value, Arrays.hashCode(frame));
    }

    /** Sin el contenido de la trama: solo su tamaño. */
    @Override
    public String toString() {
        return "orden " + op + " conn=" + conn + " id=" + id + " value=" + value
                + " trama=" + (frame == null ? -1 : frame.length);
    }
}
