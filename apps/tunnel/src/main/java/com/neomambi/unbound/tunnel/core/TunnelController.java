package com.neomambi.unbound.tunnel.core;

/**
 * Máquina de estados del túnel (§5). Java puro, sin dependencias de Android,
 * para poder probarla en la JVM.
 *
 * <p>Reglas que garantiza:
 * <ul>
 *   <li>Arranca en BLOCKED y vuelve a BLOCKED ante cualquier fallo, pérdida o
 *       cambio de red, muerte del motor o revocación.</li>
 *   <li>El bloqueo se aplica antes de reemplazar rutas: primero se detiene el
 *       motor anterior y después se instala la interfaz nueva.</li>
 *   <li>Cada intento crea una generación nueva. Solo la generación vigente
 *       puede activar READY (NET-08).</li>
 *   <li>READY solo se acepta si coincide con el modo pedido por el usuario:
 *       nunca hay cambio silencioso entre Tor y VPN (NET-05).</li>
 *   <li>Reintentos con espera exponencial de 1 a 60 s con variación aleatoria.</li>
 * </ul>
 */
public final class TunnelController implements TunnelControl {

    public static final int MODE_BLOCK = 0;
    public static final int MODE_TOR = 1;
    public static final int MODE_VPN = 2;
    public static final int MODE_LOCAL = 3;

    public static final int STATE_BLOCKED = 0;
    public static final int STATE_CONNECTING = 1;
    public static final int STATE_VERIFYING = 2;
    public static final int STATE_READY_TOR = 3;
    public static final int STATE_READY_VPN = 4;
    public static final int STATE_LOCAL_ONLY = 5;

    /** Causa del bloqueo si el modo no está configurado. */
    public static final String NO_CONFIG = "sin configuración";

    /** Entorno de ejecución: lo implementa el servicio VPN, o un doble en pruebas. */
    public interface Env {
        /** Instala la interfaz TUN del modo indicado (MODE_BLOCK = sin salida). */
        boolean establishTun(int mode);

        /** Configuración JSON del motor o null si el modo no está configurado. */
        String engineConfig(int mode, long generation);

        /**
         * Causa del bloqueo cuando {@link #engineConfig} acaba de devolver
         * null; se pide justo después de esa llamada.
         */
        default String noConfigCause() {
            return NO_CONFIG;
        }

        /** Arranca el motor sobre la TUN vigente. Devuelve un identificador > 0. */
        long startEngine(String configJson, long generation);

        /** Detiene el motor; no regresa hasta que soltó la TUN. */
        void stopEngine(long handle);

        /** Programa un reintento. Solo hay uno pendiente a la vez. */
        void scheduleRetry(long delayMillis);

        void cancelRetry();

        /** Publica un cambio de estado verificado. */
        void onStateChanged(int state, String cause, long generation);
    }

    private final Env env;
    private final Backoff backoff;

    private int requestedMode = MODE_BLOCK;
    private int state = STATE_BLOCKED;
    private String cause = "inicio";
    /** Causa del último fallo; se mantiene durante los reintentos (NET-05). */
    private String lastFailure = "";
    private long generation;
    private long engineHandle;
    private boolean networkAvailable;
    private long lateEvents;

    public TunnelController(Env env, Backoff backoff) {
        this.env = env;
        this.backoff = backoff;
    }

    public synchronized int requestedMode() {
        return requestedMode;
    }

    public synchronized int state() {
        return state;
    }

    public synchronized String cause() {
        return cause;
    }

    /** Último fallo desde el último READY o cambio de modo; vacío si no hubo. */
    public synchronized String lastFailure() {
        return lastFailure;
    }

    public synchronized long generation() {
        return generation;
    }

    public synchronized long lateEvents() {
        return lateEvents;
    }

    public synchronized long engineHandle() {
        return engineHandle;
    }

    /** Arranque del servicio: bloqueo inmediato y modo guardado. */
    public synchronized void start(int savedMode, boolean networkUp) {
        requestedMode = sanitize(savedMode);
        networkAvailable = networkUp;
        block("inicio");
        connect();
    }

    /** Cambio de modo por acción explícita del usuario (consentimiento ya validado). */
    public synchronized void setMode(int mode) {
        requestedMode = sanitize(mode);
        backoff.reset();
        lastFailure = "";
        block("cambio de modo");
        connect();
    }

    public synchronized void onNetworkAvailable() {
        networkAvailable = true;
        if (state == STATE_BLOCKED) {
            backoff.reset();
            connect();
        }
    }

    public synchronized void onNetworkLost() {
        networkAvailable = false;
        block("sin red");
    }

    /** La red subyacente cambió (otra red, otra SIM, otra familia IP). */
    public synchronized void onNetworkChanged() {
        block("cambio de red");
        connect();
    }

    /** El sistema revocó la VPN o el servicio se detiene. */
    public synchronized void onRevoked() {
        env.cancelRetry();
        block("revocada");
    }

    /** Reintento programado por la espera exponencial. */
    public synchronized void onRetry() {
        if (state == STATE_BLOCKED) {
            connect();
        }
    }

    /** Evento del motor. Los de generaciones anteriores se descartan. */
    public synchronized void onEngineState(long eventGeneration, int engineState, String engineCause) {
        if (eventGeneration != generation || engineHandle == 0) {
            lateEvents++;
            return;
        }
        String c = engineCause == null ? "" : engineCause;
        switch (engineState) {
            case STATE_CONNECTING:
            case STATE_VERIFYING:
                setState(engineState, c);
                break;
            case STATE_READY_TOR:
                if (requestedMode == MODE_TOR) {
                    backoff.reset();
                    lastFailure = "";
                    setState(STATE_READY_TOR, c);
                } else {
                    failAndRetry("modo inesperado");
                }
                break;
            case STATE_READY_VPN:
                if (requestedMode == MODE_VPN) {
                    backoff.reset();
                    lastFailure = "";
                    setState(STATE_READY_VPN, c);
                } else {
                    failAndRetry("modo inesperado");
                }
                break;
            case STATE_BLOCKED:
            default:
                failAndRetry(c.isEmpty() ? "fallo del motor" : c);
                break;
        }
    }

    /** El proceso del motor murió o la instancia nativa falló. */
    public synchronized void onEngineDied() {
        failAndRetry("motor detenido");
    }

    private void connect() {
        env.cancelRetry();
        if (requestedMode == MODE_BLOCK) {
            setState(STATE_BLOCKED, "bloqueo elegido");
            return;
        }
        if (requestedMode == MODE_LOCAL) {
            setState(STATE_LOCAL_ONLY, "solo malla");
            return;
        }
        if (!networkAvailable) {
            setState(STATE_BLOCKED, "sin red");
            return;
        }
        long next = generation + 1;
        String config = env.engineConfig(requestedMode, next);
        if (config == null) {
            generation = next;
            String why = env.noConfigCause();
            setState(STATE_BLOCKED, why == null ? NO_CONFIG : why);
            return;
        }
        generation = next;
        if (!env.establishTun(requestedMode)) {
            env.establishTun(MODE_BLOCK);
            failAndRetry("interfaz no disponible");
            return;
        }
        long handle = env.startEngine(config, generation);
        if (handle <= 0) {
            env.establishTun(MODE_BLOCK);
            failAndRetry("motor no disponible");
            return;
        }
        engineHandle = handle;
        setState(STATE_CONNECTING, "arrancando");
    }

    /** Detiene el motor e instala la interfaz de bloqueo antes de cualquier ruta nueva. */
    private void block(String why) {
        if (engineHandle != 0) {
            long h = engineHandle;
            engineHandle = 0;
            env.stopEngine(h);
        }
        env.establishTun(MODE_BLOCK);
        setState(STATE_BLOCKED, why);
    }

    private void failAndRetry(String why) {
        lastFailure = why;
        block(why);
        if (requestedMode == MODE_TOR || requestedMode == MODE_VPN) {
            if (networkAvailable) {
                env.scheduleRetry(backoff.nextDelayMillis());
            }
        }
    }

    private void setState(int newState, String newCause) {
        boolean changed = newState != state || !newCause.equals(cause);
        state = newState;
        cause = newCause;
        if (changed) {
            env.onStateChanged(state, cause, generation);
        }
    }

    private static int sanitize(int mode) {
        switch (mode) {
            case MODE_TOR:
            case MODE_VPN:
            case MODE_LOCAL:
                return mode;
            default:
                return MODE_BLOCK;
        }
    }
}
