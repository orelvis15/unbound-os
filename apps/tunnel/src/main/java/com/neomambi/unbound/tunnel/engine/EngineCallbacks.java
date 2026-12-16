package com.neomambi.unbound.tunnel.engine;

/**
 * Llamadas del motor nativo (libunboundnet) hacia el servicio VPN.
 *
 * <p>Se invocan desde hilos nativos. Las implementaciones deben ser rápidas,
 * no bloquear más de unos milisegundos (salvo {@link #resolve}) y no lanzar
 * excepciones.
 */
public interface EngineCallbacks {

    /**
     * Protege un socket de transporte del motor (WireGuard UDP o conexión TCP
     * de Tor) para que salga por la red subyacente y no vuelva al túnel.
     * La implementación llama a {@code VpnService.protect(fd)} y lo liga a la
     * red física seleccionada. Devuelve false si no pudo; el motor debe
     * entonces cerrar el socket sin usarlo.
     */
    boolean protect(int fd);

    /**
     * Direcciones IP de un servidor de un puente webtunnel o snowflake, separadas por
     * espacios, o null. Se resuelve por la red física: es la única consulta DNS
     * que sale fuera del túnel, y la red ya ve ese nombre en el saludo TLS.
     * Puede tardar lo que tarde el DNS del sistema. El nombre no se registra.
     */
    String resolve(String host);

    /**
     * UID propietario de una conexión vista en la interfaz TUN, o -1 si no se
     * puede atribuir de forma fiable. {@code ipProtocol} es 6 (TCP) o 17 (UDP).
     * Las direcciones son literales IPv4 o IPv6.
     */
    int ownerUid(int ipProtocol, String srcAddr, int srcPort, String dstAddr, int dstPort);

    /**
     * Conexión con un relé de Tor a través de un contacto de la malla que
     * comparte su conexión (docs/SALIDA-MALLA.md), solo con
     * {@code "egress":"mesh"} en la configuración. Devuelve un descriptor de
     * socket local ya unido con la pasarela, cuya propiedad pasa al motor
     * ({@code ParcelFileDescriptor.detachFd}), o -1. Puede tardar unos 15 s.
     * {@code addr} es una IP literal.
     */
    default int egressDial(String addr, int port) {
        return -1;
    }

    /**
     * Cambio de estado del motor para la generación indicada. El servicio
     * descarta eventos de generaciones anteriores (NET-08).
     *
     * @param state uno de {@link NativeEngine#STATE_BLOCKED} ...
     *              {@link NativeEngine#STATE_LOCAL_ONLY}
     * @param cause texto corto sin identificadores (p. ej. "handshake",
     *              "bootstrap 45%", "udp-blocked")
     */
    void onState(long generation, int state, String cause);
}
