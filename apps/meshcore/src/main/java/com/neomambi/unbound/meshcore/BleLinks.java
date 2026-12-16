// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore;

import java.util.List;

/**
 * Las decisiones del transporte Bluetooth LE, sin Android: a qué vecinos
 * conectarse y cuándo reintentar, los pasos de cada conexión, las colas de
 * envío, los plazos, y qué hacer cuando Bluetooth se apaga y se enciende.
 *
 * <p>{@code BleTransport} (app de la malla) traduce cada aviso de Android a un
 * {@link BleEvent} y ejecuta, en orden, las {@link BleCommand} que salen. El
 * reloj entra como argumento, así que las pruebas no esperan a nadie. Hay dos
 * implementaciones: {@link BleLinkTable} (Java, el oráculo) y
 * {@link NativeBleLinks} (Rust, {@code rust/mesh/src/ble.rs}).
 *
 * <p>Un vecino puede tener dos enlaces: {@code "c:" + dirección}, donde este
 * teléfono es el central (escribe en RX), y {@code "p:" + dirección}, donde es
 * el periférico (notifica por TX). No es seguro entre hilos: lo usa solo el
 * hilo del transporte.
 */
public interface BleLinks extends AutoCloseable {

    /** Conexiones que este teléfono abre a la vez. */
    int MAX_CENTRAL_LINKS = 7;
    /** Desde que se pide la conexión hasta que el enlace sirve. */
    long CONNECT_TIMEOUT_MS = 8_000;
    /** Lo que se espera el acuse de una escritura o de una notificación. */
    long ACK_TIMEOUT_MS = 3_000;
    /** Android detiene los escaneos largos; Neo Mambí los reinicia cada 30 s. */
    long SCAN_RESTART_MS = 30_000;
    /** Si el servidor GATT no abre con Bluetooth encendido, se prueba otra vez. */
    long REOPEN_MS = 5_000;
    /** Pasado este tiempo desde su último plazo, un vecino vuelve a la primera espera. */
    long RETRY_FORGET_MS = 60_000;
    /**
     * Vecinos fallidos que se recuerdan. Las direcciones de Bluetooth LE
     * cambian cada pocos minutos: sin tope, la lista crecería siempre.
     */
    int MAX_RETRIES = 256;
    /**
     * Octetos en cola por enlace. Un mensaje del tamaño máximo son unos 110
     * fragmentos y 20 KB; caben más de veinte.
     */
    int MAX_QUEUED_BYTES = 512 * 1024;
    /** MTU que se pide: 509 octetos por trama, como Neo Mambí. */
    int REQUESTED_MTU = 512;
    /** MTU de una conexión que no la negocia. */
    int DEFAULT_MTU = 23;
    /**
     * Tamaño máximo de un atributo GATT. Desde Android 14 la MTU es siempre
     * 517, y escribir 514 octetos lanzaría IllegalArgumentException
     * (BluetoothGatt.GATT_MAX_ATTR_LEN).
     */
    int MAX_FRAME = 512;

    /** Anota el evento, ocurrido en {@code now}, y dice qué hacer, en orden. */
    List<BleCommand> on(BleEvent event, long now);

    /** Cuándo hay que entregar el próximo {@link BleEvent#tick()}; −1, ninguno. */
    long deadline();

    @Override
    void close();
}
