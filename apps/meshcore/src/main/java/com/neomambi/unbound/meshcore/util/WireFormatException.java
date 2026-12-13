// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore.util;

/** Datos recibidos que no cumplen el formato o los límites. Nunca se propaga a la red. */
public class WireFormatException extends RuntimeException {
    private static final long serialVersionUID = 1L;

    public WireFormatException(String message) {
        super(message);
    }

    public WireFormatException(String message, Throwable cause) {
        super(message, cause);
    }

    /** Lanza si la condición no se cumple. */
    public static void check(boolean condition, String message) {
        if (!condition) throw new WireFormatException(message);
    }
}
