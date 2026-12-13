// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore;

/** Operación rechazada por la política local (contacto desconocido, cola llena...). */
public class MeshException extends Exception {
    private static final long serialVersionUID = 1L;

    public enum Reason { UNKNOWN_CONTACT, IDENTITY_CHANGED, INVALID_ARGUMENT, QUEUE_FULL, STORAGE }

    public final Reason reason;

    public MeshException(Reason reason, String message) {
        super(message);
        this.reason = reason;
    }

    public MeshException(Reason reason, String message, Throwable cause) {
        super(message, cause);
        this.reason = reason;
    }
}
