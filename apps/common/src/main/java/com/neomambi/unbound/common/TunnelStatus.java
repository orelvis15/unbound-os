package com.neomambi.unbound.common;

import android.os.Parcel;
import android.os.Parcelable;

/** Estado verificado del túnel tal como lo ve el usuario. */
public final class TunnelStatus implements Parcelable {

    public static final int STATE_BLOCKED = 0;
    public static final int STATE_CONNECTING = 1;
    public static final int STATE_VERIFYING = 2;
    public static final int STATE_READY_TOR = 3;
    public static final int STATE_READY_VPN = 4;
    public static final int STATE_LOCAL_ONLY = 5;

    public int requestedMode;
    public int state;
    public String cause = "";
    /** Último fallo mientras se reintenta; vacío tras READY o cambio de modo. */
    public String lastFailure = "";
    public long generation;
    public long bytesIn;
    public long bytesOut;
    public long droppedPackets;
    public long sinceMillis;
    /** true si el sistema impone VPN permanente con bloqueo sin VPN. */
    public boolean lockdown;
    /** true si Tor separa circuitos por aplicación de forma fiable. */
    public boolean perAppIsolation;
    public boolean engineAvailable;

    public TunnelStatus() {}

    private TunnelStatus(Parcel in) {
        requestedMode = in.readInt();
        state = in.readInt();
        cause = in.readString();
        generation = in.readLong();
        bytesIn = in.readLong();
        bytesOut = in.readLong();
        droppedPackets = in.readLong();
        sinceMillis = in.readLong();
        lockdown = in.readInt() != 0;
        perAppIsolation = in.readInt() != 0;
        engineAvailable = in.readInt() != 0;
        lastFailure = in.readString();
    }

    @Override
    public void writeToParcel(Parcel out, int flags) {
        out.writeInt(requestedMode);
        out.writeInt(state);
        out.writeString(cause);
        out.writeLong(generation);
        out.writeLong(bytesIn);
        out.writeLong(bytesOut);
        out.writeLong(droppedPackets);
        out.writeLong(sinceMillis);
        out.writeInt(lockdown ? 1 : 0);
        out.writeInt(perAppIsolation ? 1 : 0);
        out.writeInt(engineAvailable ? 1 : 0);
        out.writeString(lastFailure);
    }

    @Override
    public int describeContents() {
        return 0;
    }

    public TunnelStatus copy() {
        Parcel p = Parcel.obtain();
        try {
            writeToParcel(p, 0);
            p.setDataPosition(0);
            return CREATOR.createFromParcel(p);
        } finally {
            p.recycle();
        }
    }

    /** Texto para el usuario según el estado verificado (§5). */
    /**
     * Texto para la persona usuaria a partir de la causa del estado. Las causas
     * del motor son códigos (ver net/engine/README.md): se traducen y se deja el
     * código entre paréntesis para soporte. Las del servicio ya son texto y se
     * devuelven tal cual, igual que un código desconocido.
     */
    public static String describeCause(String cause) {
        if (cause == null || cause.isEmpty()) {
            return "";
        }
        String text = causeText(cause);
        return text == null ? cause : text + " (" + cause + ")";
    }

    /**
     * Causa actual y, si aún no hay conexión y el último fallo es otro, ese
     * fallo en una segunda línea: el aviso no desaparece al empezar el reintento.
     */
    public static String describeWithLastFailure(int state, String cause, String lastFailure) {
        String now = describeCause(cause);
        boolean ready = state == STATE_READY_TOR || state == STATE_READY_VPN;
        if (ready || lastFailure == null || lastFailure.isEmpty() || lastFailure.equals(cause)) {
            return now;
        }
        return now + "\nÚltimo fallo: " + describeCause(lastFailure);
    }

    private static String causeText(String c) {
        if (c.startsWith("invalid-config:")) {
            return "Configuración no válida. Importa otra configuración firmada.";
        }
        if (c.startsWith("bootstrap ")) {
            return "Conectando con Tor…";
        }
        switch (c) {
            case "mode-block":
                return "Bloqueo elegido: no sale tráfico.";
            case "stale-generation":
            case "superseded":
            case "network-changed":
                return "Reconectando…";
            case "handshake":
                return "Conectando con el servidor VPN…";
            case "dns-probe":
            case "tor-probe":
                return "Comprobando la conexión…";
            case "verified":
                return "Conexión comprobada.";
            case "handshake-timeout":
                return "El servidor VPN no responde; puede que la red lo bloquee. Se reintentará.";
            case "wg-expired":
            case "wg-no-reply":
                return "El servidor VPN dejó de responder; puede que la red lo bloquee. Se reintentará.";
            case "bootstrap-timeout":
            case "bootstrap-failed":
                return "No se pudo conectar con Tor; puede que la red lo bloquee. "
                        + "Se reintentará. Si sigue igual, prueba con otros puentes.";
            case "tor-clock":
                return "La fecha y la hora del teléfono no son correctas y Tor no puede conectar así. "
                        + "Corrígelas en los ajustes del sistema.";
            case "verify-timeout":
            case "verify-failed":
                return "No se pudo comprobar la conexión. Se reintentará.";
            case "bridges-locked":
                return "Desbloquea el teléfono: los puentes de Tor están cifrados y Tor no sale sin ellos.";
            case "bridges-expired":
                return "Los puentes de Tor venían en una configuración que ya no está vigente. "
                        + "Añade otros en Ajustes o importa otra configuración.";
            case "bridges-lost":
                return "Los puentes de Tor que usabas ya no están. Añade otros en Ajustes o elige dejar de usar puentes.";
            case "pt-unsupported":
                return "Este tipo de puente aún no está soportado. Usa puentes webtunnel, obfs4 o snowflake.";
            case "pt-unavailable":
                return "Esta versión solo admite puentes directos.";
            case "pt-start":
            case "pt-config":
            case "pt-random":
                return "No arrancó el transporte de los puentes. Se reintentará.";
            case "verify-config":
            case "tor-init":
            case "tor-config":
            case "tor-storage":
            case "tor-runtime":
            case "protect-failed":
            case "socket-error":
            case "tun-error":
                return "Error interno. Se reintentará.";
            default:
                return null;
        }
    }

    public static String label(int state) {
        switch (state) {
            case STATE_CONNECTING:
            case STATE_VERIFYING:
                return "Conectando";
            case STATE_READY_TOR:
                return "Protegido por Tor";
            case STATE_READY_VPN:
                return "Protegido por VPN";
            case STATE_LOCAL_ONLY:
                return "Solo malla";
            case STATE_BLOCKED:
            default:
                return "Bloqueado";
        }
    }

    public static String stateName(int state) {
        switch (state) {
            case STATE_CONNECTING: return "CONNECTING";
            case STATE_VERIFYING: return "VERIFYING";
            case STATE_READY_TOR: return "READY_TOR";
            case STATE_READY_VPN: return "READY_VPN";
            case STATE_LOCAL_ONLY: return "LOCAL_ONLY";
            case STATE_BLOCKED:
            default: return "BLOCKED";
        }
    }

    public static final Creator<TunnelStatus> CREATOR = new Creator<>() {
        @Override
        public TunnelStatus createFromParcel(Parcel in) {
            return new TunnelStatus(in);
        }

        @Override
        public TunnelStatus[] newArray(int size) {
            return new TunnelStatus[size];
        }
    };
}
