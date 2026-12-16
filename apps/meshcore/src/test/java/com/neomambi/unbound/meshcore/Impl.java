// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore;

import com.neomambi.unbound.meshcore.crypto.RandomSource;
import com.neomambi.unbound.meshcore.store.PersistentStore;
import com.neomambi.unbound.meshcore.util.Clock;
import java.io.IOException;
import java.util.ArrayList;
import java.util.List;
import org.junit.Assume;

/**
 * Implementación de {@link MeshNodeApi} bajo prueba: la Java (el oráculo) o la de
 * Rust por JNI. Las pruebas de escenario se ejecutan con las dos y comparan sus
 * transcripciones (ver {@link Transcripts}).
 */
enum Impl {
    JAVA,
    RUST;

    MeshNodeApi open(MeshConfig cfg, PersistentStore store, Clock clock, RandomSource random) throws IOException {
        if (this == JAVA) return new MeshNode(cfg, store, clock, random);
        assumeNative();
        return new NativeMeshNode(cfg, store, clock, random);
    }

    /**
     * Sin la propiedad {@value NativeMeshNode#LIBRARY_PROPERTY} (p. ej. desde un IDE) y
     * sin biblioteca en java.library.path, las variantes RUST se omiten. Con la
     * propiedad (Gradle la pone) un fallo de carga es un error.
     */
    static void assumeNative() {
        String path = System.getProperty(NativeMeshNode.LIBRARY_PROPERTY);
        if (path != null && !path.isEmpty()) {
            NativeMeshNode.loadLibrary();
            return;
        }
        Assume.assumeTrue("libunbound_mesh no disponible", NativeMeshNode.isAvailable());
    }

    /** Reglas de {@code MeshService} de esta implementación. */
    ServiceRuleSet rules() {
        if (this == JAVA) return ServiceRules.JAVA;
        assumeNative();
        return NativeServiceRules.RUST;
    }

    /** Enlaces Bluetooth LE de esta implementación. */
    BleLinks bleLinks() {
        if (this == JAVA) return new BleLinkTable();
        assumeNative();
        return new NativeBleLinks();
    }

    /** Parámetros de JUnit (Parameterized): una ejecución por implementación. */
    static List<Object[]> parameters() {
        List<Object[]> out = new ArrayList<>();
        for (Impl i : values()) out.add(new Object[] {i});
        return out;
    }
}
