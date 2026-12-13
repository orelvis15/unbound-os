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
