package com.neomambi.unbound.common;

/** Avisos del servicio de malla. */
oneway interface IUnboundMeshListener {
    /** Mensaje privado autenticado de un contacto (entregado una sola vez). */
    void onMessage(String contactId, String messageId, in byte[] body, long sentAtMillis);

    /** Cambio de estado de un mensaje propio (IUnboundMesh.STATE_*). */
    void onMessageState(String messageId, int state);

    /** Otra identidad se presentó como este contacto: requiere nueva verificación. */
    void onIdentityChanged(String contactId);

    /** Mensaje público de la sala Neo Mambí (no cifrado; peerId en hex). */
    void onPublicMessage(String peerId, String nickname, String text);
}
