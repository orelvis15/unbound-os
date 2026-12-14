# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Neo Mambi, LLC
#
# Reglas para R8/ProGuard que viajan dentro del jar de meshcore (META-INF/proguard).
# libunbound_mesh (rust/mesh, src/jni_api) busca por nombre y firma estas clases y
# métodos: si R8 los renombra o los quita, NativeMeshNode falla en tiempo de ejecución.

# Exportaciones JNI: Java_com_neomambi_unbound_meshcore_NativeMeshNode_n*.
-keepclasseswithmembernames,includedescriptorclasses class com.neomambi.unbound.meshcore.NativeMeshNode {
    native <methods>;
}

# Construcción de MeshException desde Rust.
-keep class com.neomambi.unbound.meshcore.NativeMeshNode {
    static com.neomambi.unbound.meshcore.MeshException meshException(java.lang.String, java.lang.String, java.lang.Throwable);
}

# Reloj, azar, almacén y oyentes que Rust llama de vuelta.
-keep class com.neomambi.unbound.meshcore.NativeMeshNode$Bridge {
    long now();
    byte[] randomBytes(int);
    byte[] read(java.lang.String);
    void write(java.lang.String, byte[]);
    void delete(java.lang.String);
    java.lang.String list(java.lang.String);
    void onMessage(java.lang.String, java.lang.String, byte[], long);
    void onMessageState(java.lang.String, int);
    void onIdentityChanged(java.lang.String);
    void onPublicMessage(java.lang.String, java.lang.String, java.lang.String);
}

# Enlaces de los transportes: Rust llama a maxFrameSize() y send(byte[]) en el
# objeto Link (las implementaciones conservan el nombre del método de la interfaz).
-keep interface com.neomambi.unbound.meshcore.transport.Link {
    int maxFrameSize();
    boolean send(byte[]);
}
