// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore;

import java.util.function.BooleanSupplier;

/**
 * Reglas del servicio Android de la malla ({@code MeshService}): el servicio
 * reúne los datos de Android y aplica lo que deciden. {@link ServiceRules} es
 * el oráculo en Java y {@link NativeServiceRules} la implementación en Rust
 * ({@code rust/mesh/src/service.rs}).
 */
public interface ServiceRuleSet {

    /** El llamante puede usar el servicio. */
    int CALLER_OK = 0;
    /** El llamante es de otro usuario o perfil. */
    int CALLER_OTHER_USER = 1;
    /** El llamante es del mismo usuario pero con otra firma. */
    int CALLER_BAD_SIGNATURE = 2;

    /**
     * Quién puede llamar al servicio (§4): el propio proceso o alguien del
     * mismo usuario con la misma firma. {@code sameSignature} solo se consulta
     * si hace falta; si lanza, la excepción llega al llamante.
     */
    int callerVerdict(int callerUid, int myUid, BooleanSupplier sameSignature);

    /**
     * Argumentos de {@code sendLocal}: contacto presente, cuerpo de 1 a
     * {@link ServiceRules#MAX_BODY_BYTES} octetos ({@code bodyLength} -1 si es
     * nulo) y vida en (0, {@link ServiceRules#MAX_TTL_MILLIS}].
     */
    boolean sendArgsValid(boolean hasContact, int bodyLength, long ttlMillis);

    /**
     * Nivel para el nodo a partir de los extras de {@code ACTION_BATTERY_CHANGED}:
     * {@code {porcentaje, 1 si carga}}, o {@code null} si el aviso no trae nivel.
     */
    int[] battery(int level, int scale, int status);
}
