package com.neomambi.unbound.common;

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
    const int VERSION = 1;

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
}
