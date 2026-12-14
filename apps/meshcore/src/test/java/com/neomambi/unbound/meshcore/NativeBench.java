// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Neo Mambi, LLC
package com.neomambi.unbound.meshcore;

/**
 * Bucles de referencia de rust/mesh (src/jni_api/bench.rs) para {@link MeshBenchmark}:
 * una sola llamada JNI por medición, así el tiempo es el del núcleo Rust.
 */
final class NativeBench {
    static {
        NativeMeshNode.loadLibrary();
    }

    private NativeBench() {}

    /** Repite {@code op} {@code iterations} veces y devuelve una suma de control. */
    static native long run(String op, int iterations, String dir);
}
