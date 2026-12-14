package com.neomambi.unbound.tunnel.core;

/**
 * Contrato de la máquina de estados del túnel. Lo cumplen
 * {@link TunnelController} (Java, el oráculo) y {@link NativeTunnelController}
 * (la misma lógica en Rust por JNI); {@link Core} elige cuál se usa.
 *
 * <p>Todos los métodos se comportan como los de {@link TunnelController}:
 * mismo orden de llamadas al {@link TunnelController.Env}, mismos estados,
 * causas, generaciones y reintentos.
 */
public interface TunnelControl {

    int requestedMode();

    int state();

    String cause();

    /** Último fallo desde el último READY o cambio de modo; vacío si no hubo. */
    String lastFailure();

    long generation();

    long lateEvents();

    long engineHandle();

    /** Arranque del servicio: bloqueo inmediato y modo guardado. */
    void start(int savedMode, boolean networkUp);

    /** Cambio de modo por acción explícita del usuario (consentimiento ya validado). */
    void setMode(int mode);

    void onNetworkAvailable();

    void onNetworkLost();

    /** La red subyacente cambió (otra red, otra SIM, otra familia IP). */
    void onNetworkChanged();

    /** El sistema revocó la VPN o el servicio se detiene. */
    void onRevoked();

    /** Reintento programado por la espera exponencial. */
    void onRetry();

    /** Evento del motor. Los de generaciones anteriores se descartan. */
    void onEngineState(long eventGeneration, int engineState, String engineCause);

    /** El proceso del motor murió o la instancia nativa falló. */
    void onEngineDied();
}
