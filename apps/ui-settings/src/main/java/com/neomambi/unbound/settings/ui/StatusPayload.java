package com.neomambi.unbound.settings.ui;

import com.neomambi.unbound.common.TunnelStatus;

import java.io.ByteArrayOutputStream;
import java.nio.charset.StandardCharsets;

/**
 * Codifica los eventos de {@code unbound.tunnel.status} en el formato que lee
 * {@code rust/apps/settings/src/status.rs} (versión 1, little endian).
 */
final class StatusPayload {

    static final int VERSION = 1;
    static final int KIND_STATUS = 1;
    static final int KIND_LOST = 2;

    private StatusPayload() {}

    /**
     * Instantánea de la vinculación {@code epoch}. Los tamaños ya vienen con el
     * formato del sistema ({@code Formatter.formatShortFileSize}).
     */
    static byte[] status(int epoch, TunnelStatus st, String bytesInText, String bytesOutText) {
        Out o = new Out();
        o.u8(VERSION);
        o.u8(KIND_STATUS);
        o.i32(epoch);
        o.i32(st.requestedMode);
        o.i32(st.state);
        o.string(st.cause);
        o.string(st.lastFailure);
        o.i64(st.generation);
        o.i64(st.bytesIn);
        o.i64(st.bytesOut);
        o.i64(st.droppedPackets);
        o.i64(st.sinceMillis);
        o.u8((st.lockdown ? 1 : 0) | (st.perAppIsolation ? 2 : 0) | (st.engineAvailable ? 4 : 0));
        o.string(bytesInText);
        o.string(bytesOutText);
        return o.toByteArray();
    }

    /** La vinculación {@code epoch} se perdió o no llegó a establecerse. */
    static byte[] lost(int epoch) {
        Out o = new Out();
        o.u8(VERSION);
        o.u8(KIND_LOST);
        o.i32(epoch);
        return o.toByteArray();
    }

    private static final class Out extends ByteArrayOutputStream {
        void u8(int v) {
            write(v & 0xff);
        }

        void i32(int v) {
            for (int i = 0; i < 4; i++) {
                write((v >>> (8 * i)) & 0xff);
            }
        }

        void i64(long v) {
            for (int i = 0; i < 8; i++) {
                write((int) ((v >>> (8 * i)) & 0xff));
            }
        }

        void string(String s) {
            byte[] b = (s == null ? "" : s).getBytes(StandardCharsets.UTF_8);
            i32(b.length);
            write(b, 0, b.length);
        }
    }
}
