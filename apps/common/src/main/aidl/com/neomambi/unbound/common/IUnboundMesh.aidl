package com.neomambi.unbound.common;

import com.neomambi.unbound.common.IUnboundMeshListener;

/**
 * Contrato del servicio de malla UnboundMesh (§4, §6). Versionado: los clientes
 * comprueban getApiVersion() antes de usar operaciones nuevas.
 *
 * Se enlaza con la acción Unbound.ACTION_BIND_MESH en el paquete Unbound.PKG_MESH y
 * está protegido por la permission de firma com.neomambi.unbound.permission.CONTROL
 * (Unbound.PERMISSION_CONTROL). Cada usuario o perfil tiene su propia instancia,
 * con su identidad, contactos y cola separados.
 *
 * Errores: los argumentos inválidos lanzan IllegalArgumentException; las negativas
 * de estado lanzan IllegalStateException cuyo mensaje empieza por el motivo
 * (UNKNOWN_CONTACT, IDENTITY_CHANGED, QUEUE_FULL, STORAGE).
 */
interface IUnboundMesh {
    const int VERSION = 1;

    // Estados de un mensaje propio (getMessageState / onMessageState).
    const int STATE_UNKNOWN = 0;
    /** Cifrado y guardado en la cola local; ningún vecino lo ha aceptado aún. */
    const int STATE_QUEUED = 1;
    /** Un vecino lo aceptó para reenviarlo. NO es entrega final. */
    const int STATE_RELAY_ACCEPTED = 2;
    /** Recibo autenticado del destinatario (entrega final). */
    const int STATE_DELIVERED = 3;
    const int STATE_EXPIRED = 4;
    /** Cancelado: contacto revocado, identidad cambiada o cola purgada. */
    const int STATE_REJECTED = 5;

    // Resultados de addContact.
    const int ADD_OK = 0;
    const int ADD_ALREADY_KNOWN = 1;
    const int ADD_INVALID = 2;
    /** La tarjeta corresponde a un contacto existente con otras claves: aviso y nueva verificación. */
    const int ADD_KEY_CHANGED = 3;
    const int ADD_SELF = 4;

    /** Caducidad máxima de un mensaje: 24 h. */
    const long MAX_TTL_MILLIS = 86400000;
    /** Tamaño máximo del cuerpo de un mensaje. */
    const int MAX_BODY_BYTES = 16275;

    int getApiVersion();

    /**
     * Cifra el mensaje para el contacto verificado y lo encola para entrega directa o
     * diferida. ttlMillis en (0, MAX_TTL_MILLIS]. Devuelve el ID aleatorio (32 hex).
     */
    String sendLocal(String contactId, in byte[] body, long ttlMillis);

    /** STATE_* del mensaje propio; STATE_UNKNOWN si no existe o ya se olvidó. */
    int getMessageState(String messageId);

    /**
     * Consentimiento explícito y revocable para reenviar sobres ajenos, con cuota en
     * bytes y vencimiento. enabled=false (o vencido) borra los sobres ajenos retenidos.
     * Con batería por debajo del 20 % no se reenvía salvo que el usuario lo permita.
     */
    void allowRelay(boolean enabled, long quotaBytes, long expiresAtMillis);

    /** Revoca un contacto: cancela sesiones y purga sus mensajes pendientes. */
    void revokePeer(String contactId);

    /** Descubrimiento temporal (emisión de ANNOUNCE) hasta untilMillis. */
    void setDiscoveryEnabled(boolean enabled, long untilMillis);

    /** URL neomambi://contact propia, para mostrarla como QR. */
    String getIdentityUrl();

    /** Huella propia (SHA-256 de la clave Noise, hex) para comparar a mano. */
    String getFingerprint();

    /** Añade un contacto desde una URL neomambi://contact leída por QR. ADD_*. */
    int addContact(String contactUrl);

    /** Como addContact, pero sin asociar por apodo (otra persona con el mismo nombre). */
    int addContactAsNew(String contactUrl);

    /**
     * Acepta las claves nuevas de un contacto marcado como IDENTITY_CHANGED, tras
     * comparar la huella nueva. Los mensajes pendientes para la clave antigua no se
     * recifran: quedan en STATE_REJECTED.
     */
    boolean confirmIdentityChange(String contactId);

    /**
     * Contactos como array JSON: [{"id","nickname","peerId","fingerprint",
     * "status":"VERIFIED"|"IDENTITY_CHANGED","pendingFingerprint"?,"present","addedAt"}].
     */
    String listContactsJson();

    /** Ocupación de la cola: {"ownItems","relayItems","totalBytes","relayBytes","relaying"}. */
    String getQueueStatsJson();

    /** Borra la cola completa (propios y ajenos). */
    void purgeQueue();

    void registerListener(IUnboundMeshListener listener);
    void unregisterListener(IUnboundMeshListener listener);
}
