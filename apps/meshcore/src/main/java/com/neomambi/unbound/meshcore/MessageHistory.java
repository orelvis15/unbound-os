// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore;

import java.io.Closeable;

/**
 * Historial local de conversaciones del servicio de malla: un fichero JSON
 * por contacto con sus últimos mensajes. Dos implementaciones con los mismos
 * ficheros: {@code MessageLog} de apps/mesh (Java, el oráculo) y
 * {@link NativeMessageLog} (Rust, rust/mesh/src/history.rs).
 */
public interface MessageHistory extends Closeable {

    /** Historial de un contacto: el array JSON del fichero ({@code IUnboundMesh.getConversationJson}). */
    String json(String contactId);

    /** Anota un mensaje recibido (una sola vez por identificador). */
    void incoming(String contactId, String messageId, byte[] body, long sentAt);

    /** Anota un mensaje enviado (una sola vez por identificador). */
    void outgoing(String contactId, String messageId, byte[] body, long at);

    /** Cambia el estado de entrega de un mensaje enviado. */
    void state(String messageId, int state);

    /** Borra el historial de un contacto revocado, sin dejar rastro en el disco. */
    void forget(String contactId);

    @Override
    default void close() {}
}
