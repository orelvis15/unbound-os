/*
 * Copyright 2026 The Unbound OS Authors
 * SPDX-License-Identifier: Apache-2.0
 */
package androidx.annotation;

import java.lang.annotation.ElementType;
import java.lang.annotation.Retention;
import java.lang.annotation.RetentionPolicy;
import java.lang.annotation.Target;

/**
 * Sustituto mínimo de androidx.annotation.Nullable para compilar las fuentes
 * de Launcher3 copiadas sin modificar (StringMatcherUtility.java la importa).
 * Solo documenta; no cambia el comportamiento.
 */
@Retention(RetentionPolicy.CLASS)
@Target({ElementType.METHOD, ElementType.PARAMETER, ElementType.FIELD,
        ElementType.LOCAL_VARIABLE})
public @interface Nullable {
}
