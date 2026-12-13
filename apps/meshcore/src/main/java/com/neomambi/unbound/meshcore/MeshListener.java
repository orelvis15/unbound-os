// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore;

/** Eventos del nodo hacia el servicio Android. Se invocan fuera del bloqueo interno. */
public interface MeshListener {
    /** Mensaje privado de un contacto verificado, entregado una sola vez. */
    default void onMessage(String contactId, String messageId, byte[] body, long sentAtMillis) {}

    default void onMessageState(String messageId, int state) {}

    /** La identidad de un contacto ha cambiado: exige nueva verificación (MESH-05). */
    default void onIdentityChanged(String contactId) {}

    /** Mensaje público (MESSAGE en claro) de Neo Mambí, ya verificado. */
    default void onPublicMessage(String senderPeerIdHex, String nickname, String text) {}
}
