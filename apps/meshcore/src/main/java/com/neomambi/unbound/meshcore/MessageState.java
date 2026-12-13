// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore;

/**
 * Estados de un mensaje propio (§6 paso 5). Un recibo de relé (RELAY_ACCEPTED) no
 * equivale a entrega final: solo DELIVERED procede de un recibo autenticado del destinatario.
 */
public final class MessageState {
    private MessageState() {}

    public static final int UNKNOWN = 0;
    /** En cola: ningún vecino lo ha aceptado todavía. */
    public static final int QUEUED = 1;
    /** Aceptado por al menos un relé (o vecino). No es entrega final. */
    public static final int RELAY_ACCEPTED = 2;
    /** Recibo autenticado del destinatario. */
    public static final int DELIVERED = 3;
    /** Caducó sin recibo; sus datos se han borrado. */
    public static final int EXPIRED = 4;
    /** Cancelado por política: contacto revocado, identidad cambiada o cola purgada. */
    public static final int REJECTED = 5;

    public static String name(int s) {
        switch (s) {
            case QUEUED: return "QUEUED";
            case RELAY_ACCEPTED: return "RELAY_ACCEPTED";
            case DELIVERED: return "DELIVERED";
            case EXPIRED: return "EXPIRED";
            case REJECTED: return "REJECTED";
            default: return "UNKNOWN";
        }
    }

    /** Texto para el usuario. */
    public static String label(int s) {
        switch (s) {
            case QUEUED: return "En cola";
            case RELAY_ACCEPTED: return "Aceptado por relé";
            case DELIVERED: return "Entregado";
            case EXPIRED: return "Caducado";
            case REJECTED: return "Cancelado";
            default: return "Desconocido";
        }
    }
}
