// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore;

import com.neomambi.unbound.meshcore.util.ByteReader;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;

/**
 * {@link BleLinks} en Rust ({@code rust/mesh/src/ble.rs}, por
 * {@code rust/mesh/src/jni_api/ble.rs}), en la misma biblioteca que
 * {@link NativeMeshNode}. Hay que llamar a {@link #close()} para liberarlo.
 */
public final class NativeBleLinks implements BleLinks {

    private long handle;
    private long deadline = -1;

    public NativeBleLinks() {
        NativeMeshNode.loadLibrary();
        handle = nOpen();
    }

    @Override
    public List<BleCommand> on(BleEvent e, long now) {
        if (handle == 0) throw new IllegalStateException("NativeBleLinks cerrado");
        // deadline i64 || n u32 || n × (op u8 || conn u64 || value u32 || id || frame),
        // con id y frame como longitud u32 + 1 (0: no hay) y octetos.
        ByteReader r = new ByteReader(nEvent(handle, e.kind, e.conn, e.addr, e.value, e.ok, e.frame, now));
        deadline = r.u64();
        int n = (int) r.u32();
        List<BleCommand> out = new ArrayList<>(n);
        for (int i = 0; i < n; i++) {
            int op = r.u8();
            long conn = r.u64();
            int value = (int) r.u32();
            byte[] id = optional(r);
            out.add(new BleCommand(op, conn, id == null ? null : new String(id, StandardCharsets.UTF_8), value,
                    optional(r)));
        }
        return out;
    }

    private static byte[] optional(ByteReader r) {
        int n = (int) r.u32();
        return n == 0 ? null : r.bytes(n - 1);
    }

    @Override
    public long deadline() {
        return deadline;
    }

    @Override
    public void close() {
        if (handle != 0) {
            nClose(handle);
            handle = 0;
        }
    }

    private static native long nOpen();

    private static native void nClose(long handle);

    private static native byte[] nEvent(long handle, int kind, long conn, String addr, int value, boolean ok,
                                        byte[] frame, long now);
}
