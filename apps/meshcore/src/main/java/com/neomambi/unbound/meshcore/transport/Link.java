// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore.transport;

/**
 * Enlace punto a punto con un vecino (conexión GATT, socket TCP de laboratorio,
 * enlace en memoria). Una llamada a {@link #send} = una trama = un paquete codificado.
 */
public interface Link {
    /** Identificador opaco, estable mientras el enlace esté arriba (p. ej. "c:AA:BB..."). */
    String id();

    /** Tamaño máximo de trama; por encima, el nodo fragmenta (BLE: MTU − 3 = 509). */
    int maxFrameSize();

    /** Encola la trama para envío. Devuelve false si el enlace ya no existe. */
    boolean send(byte[] frame);
}
