package com.neomambi.unbound.common;

import android.os.ParcelFileDescriptor;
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
    /**
     * 2: historial, estado para la interfaz y aviso de permisos.
     * 3: salida a Internet por la malla (docs/SALIDA-MALLA.md).
     */
    const int VERSION = 3;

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

    /**
     * Revoca un contacto: cancela sesiones y purga sus mensajes pendientes. Desde la
     * versión 2 también borra su historial, como hacía la pantalla de la malla.
     */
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

    // ---- Versión 2. Al final: los códigos de transacción de la 1 no cambian.

    /**
     * Historial con un contacto, del más antiguo al más reciente, como array JSON:
     * [{"id","out":bool,"text","at":ms,"state":STATE_*}]. Hasta 500 mensajes por
     * contacto; "[]" si no hay historial. Los recibidos llevan state 0.
     */
    String getConversationJson(String contactId);
    /**
     * Estado para la interfaz: {"permissions":bool (permisos de dispositivos
     * cercanos de esta app), "discoveryActive":bool, "discoveryUntil":ms (0 si no
     * se pidió)}.
     */
    String getStatusJson();
    /**
     * La app de malla pidió permisos (concedidos o no): reinicia los transportes y
     * pasa a primer plano si ya puede, como tras onRequestPermissionsResult.
     */
    void permissionsChanged();

    // ---- Versión 3: salida por la malla. Al final, por el mismo motivo.

    /**
     * Conexión con el relé de Tor ip:port (IP literal) a través de un contacto
     * verificado que comparte su conexión: un socket local ya unido con la pasarela,
     * o null si no hay pasarela o la rechaza. Bloquea hasta un minuto. La usa el
     * túnel cuando este teléfono no tiene red.
     */
    ParcelFileDescriptor openEgress(String ip, int port);

    /**
     * Compartir la conexión de Tor de este teléfono con los contactos verificados:
     * solo hacia relés de Tor, con cuota en bytes (los dos sentidos) y vencimiento.
     * enabled=false (o vencido) cierra los canales en curso.
     */
    void allowEgress(boolean enabled, long quotaBytes, long expiresAtMillis);

    /**
     * {"available":bool (protocolo de malla en Rust), "sharing", "active",
     * "quota_bytes", "expires_at", "used_bytes", "channels", "streams", "links"}.
     * links: enlaces que pueden llevar la salida; el túnel, sin ninguno, queda
     * «sin red» (IUnboundTunnel.meshEgressChanged).
     */
    String getEgressJson();
}
