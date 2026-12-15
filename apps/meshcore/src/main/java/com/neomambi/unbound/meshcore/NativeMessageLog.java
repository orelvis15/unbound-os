// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore;

import java.io.File;
import java.io.IOException;
import java.util.Objects;

/**
 * {@link MessageHistory} en Rust (rust/mesh/src/history.rs, por
 * rust/mesh/src/jni_api/history.rs): lee y escribe los mismos ficheros que
 * {@code MessageLog}, así que se puede cambiar de una a otra sin perder
 * nada. Hay que llamar a {@link #close()} para liberarlo.
 *
 * <p>Los métodos que escriben devuelven si cambió algo (las pruebas lo usan);
 * la interfaz los trata como {@code void}.
 */
public final class NativeMessageLog implements MessageHistory {

    private long handle;

    /** Abre (y crea si falta) el directorio del historial. */
    public NativeMessageLog(File dir) throws IOException {
        NativeMeshNode.loadLibrary();
        handle = nOpen(dir.getPath());
    }

    @Override
    public synchronized String json(String contactId) {
        return nJson(live(), contactId);
    }

    @Override
    public void incoming(String contactId, String messageId, byte[] body, long sentAt) {
        addIncoming(contactId, messageId, body, sentAt);
    }

    /** {@link #incoming}; {@code false} si el mensaje ya estaba. */
    public synchronized boolean addIncoming(String contactId, String messageId, byte[] body, long sentAt) {
        return nIncoming(live(), Objects.requireNonNull(contactId), Objects.requireNonNull(messageId),
                Objects.requireNonNull(body), sentAt);
    }

    @Override
    public void outgoing(String contactId, String messageId, byte[] body, long at) {
        addOutgoing(contactId, messageId, body, at);
    }

    /** {@link #outgoing}; {@code false} si el mensaje ya estaba. */
    public synchronized boolean addOutgoing(String contactId, String messageId, byte[] body, long at) {
        return nOutgoing(live(), Objects.requireNonNull(contactId), Objects.requireNonNull(messageId),
                Objects.requireNonNull(body), at);
    }

    @Override
    public void state(String messageId, int state) {
        setState(messageId, state);
    }

    /** {@link #state}; {@code false} si el mensaje no es de ningún contacto conocido. */
    public synchronized boolean setState(String messageId, int state) {
        return nState(live(), Objects.requireNonNull(messageId), state);
    }

    @Override
    public synchronized void forget(String contactId) {
        nForget(live(), Objects.requireNonNull(contactId));
    }

    @Override
    public synchronized void close() {
        if (handle != 0) {
            nClose(handle);
            handle = 0;
        }
    }

    private long live() {
        if (handle == 0) {
            throw new IllegalStateException("NativeMessageLog cerrado");
        }
        return handle;
    }

    private static native long nOpen(String dir) throws IOException;

    private static native void nClose(long handle);

    private static native String nJson(long handle, String contactId);

    private static native boolean nIncoming(long handle, String contactId, String messageId, byte[] body, long at);

    private static native boolean nOutgoing(long handle, String contactId, String messageId, byte[] body, long at);

    private static native boolean nState(long handle, String messageId, int state);

    private static native void nForget(long handle, String contactId);
}
