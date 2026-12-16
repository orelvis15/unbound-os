package com.neomambi.unbound.common;

import android.os.ParcelFileDescriptor;
import com.neomambi.unbound.common.IUnboundTunnelListener;
import com.neomambi.unbound.common.TunnelStatus;

/**
 * Contrato del servicio de túnel (§4). Versionado: los clientes comprueban
 * getApiVersion() antes de usar operaciones nuevas.
 *
 * El usuario se deduce del llamante: cada usuario o perfil tiene su propia
 * instancia del servicio. Protegido por com.neomambi.unbound.permission.CONTROL.
 */
interface IUnboundTunnel {
    /**
     * 2: puentes de Tor propios.
     * 3: salida por la malla (docs/SALIDA-MALLA.md).
     */
    const int VERSION = 4;

    const int MODE_BLOCK = 0;
    const int MODE_TOR = 1;
    const int MODE_VPN = 2;
    /** Sin Internet: solo malla local (estado LOCAL_ONLY). */
    const int MODE_LOCAL = 3;

    const int RESULT_OK = 0;
    const int RESULT_NEEDS_CONSENT = 1;
    const int RESULT_NOT_CONFIGURED = 2;
    const int RESULT_BAD_SIGNATURE = 3;
    const int RESULT_EXPIRED = 4;
    const int RESULT_INVALID = 5;
    const int RESULT_DENIED = 6;

    // Por qué no se aceptan los puentes (setTorBridges).
    const int BRIDGE_OK = 0;
    const int BRIDGE_EMPTY = 1;
    const int BRIDGE_TOO_LONG = 2;
    const int BRIDGE_TOO_MANY = 3;
    /** La línea no es la de un puente. */
    const int BRIDGE_FORMAT = 4;
    /** Transporte que el motor no ejecuta (meek, conjure…). */
    const int BRIDGE_UNSUPPORTED = 5;
    const int BRIDGE_ADDRESS = 6;
    const int BRIDGE_FINGERPRINT = 7;
    const int BRIDGE_CERT = 8;
    const int BRIDGE_ARGUMENT = 9;
    /** No se pudo guardar (teléfono sin desbloquear, almacén de claves). */
    const int BRIDGE_STORAGE = 10;
    /** Falta la URL de un puente webtunnel o snowflake, o no es https o no es válida. */
    const int BRIDGE_URL = 11;
    /** Faltan los servidores STUN de un puente snowflake, o no son válidos. */
    const int BRIDGE_STUN = 12;

    // Cómo sale Tor (getTorBridgeState).
    const int BRIDGES_DIRECT = 0;
    const int BRIDGES_OWN = 1;
    const int BRIDGES_BUNDLE = 2;
    /** Bloqueado hasta desbloquear el teléfono. */
    const int BRIDGES_LOCKED = 3;
    /** Bloqueado: el paquete que los traía ya no está vigente. */
    const int BRIDGES_EXPIRED = 4;
    /** Bloqueado: los puentes que se usaban ya no están. */
    const int BRIDGES_LOST = 5;

    int getApiVersion();

    /**
     * Cambia el modo por acción explícita del usuario. consentNonce debe venir
     * de requestModeChangeNonce() y se consume al usarlo. Devuelve RESULT_*.
     * Crea una nueva generación de política y pasa por BLOCKED.
     */
    int setMode(int mode, long consentNonce);

    /** Nonce de un solo uso que la interfaz obtiene tras la confirmación. */
    long requestModeChangeNonce();

    /** Modo solicitado, estado real, causa y contadores agregados. */
    TunnelStatus getStatus();

    /** Importa un paquete de configuración firmado (archivo local). RESULT_*. */
    int importConfig(in byte[] signedBundle);

    /** Clave pública WireGuard de este equipo para darla de alta en el proveedor. */
    String getDevicePublicKey();

    /** Modos con configuración válida: máscara de bits (1 << MODE_TOR) | (1 << MODE_VPN). */
    int getConfiguredModes();

    void registerListener(IUnboundTunnelListener listener);
    void unregisterListener(IUnboundTunnelListener listener);

    // Desde VERSION 2.

    /**
     * Puentes de Tor de la persona, uno por línea, que sustituyen a los
     * anteriores y mandan sobre los del paquete firmado. Devuelve
     * {BRIDGE_*, línea con el error desde 1 o 0}. Con error no cambia nada.
     */
    int[] setTorBridges(String lines);

    /** Deja de usar puentes: borra los propios y permite Tor directo. RESULT_*. */
    int clearTorBridges();

    /** Puentes propios, uno por línea; vacío si no hay o no se pueden leer. */
    String getTorBridges();

    /** {BRIDGES_*, cuántos puentes}. */
    int[] getTorBridgeState();

    // Desde VERSION 3: salida por la malla.

    // Resultados de relayEgress (los mismos números que el protocolo de la malla).
    const int EGRESS_OK = 0;
    const int EGRESS_NOT_RELAY = 2;
    const int EGRESS_UNREACHABLE = 3;
    const int EGRESS_NO_TOR = 4;

    /**
     * Pasarela: conecta fd con el relé de Tor ip:port por la red física y copia
     * bytes. Solo con Tor listo y saliendo por la red, y si el destino es un relé
     * de su consenso. Bloquea hasta unos 10 s. Devuelve EGRESS_*. La llama el
     * servicio de malla por un contacto que pidió salir.
     */
    int relayEgress(in ParcelFileDescriptor fd, String ip, int port);

    /**
     * Sin red propia, en modo Tor, salir por un contacto de la malla que comparte
     * su conexión. Se guarda; con red, no cambia nada.
     */
    void setMeshEgress(boolean enabled);

    /** Si está pedida la salida por la malla. */
    boolean getMeshEgress();

    // Desde VERSION 4.

    /**
     * El servicio de malla avisa de que sus enlaces cambiaron. Si la salida por
     * la malla está pedida, el túnel le pregunta cuántos hay (getEgressJson): sin
     * ninguno, la malla no cuenta como red y el túnel queda «sin red».
     */
    oneway void meshEgressChanged();
}
