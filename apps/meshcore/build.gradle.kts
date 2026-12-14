// SPDX-License-Identifier: GPL-3.0-or-later
// Núcleo del protocolo de malla de Unbound OS (UnboundMesh), Java puro.
// Se compila con el JDK disponible apuntando a la API de Java 17 (--release 17),
// así no hace falta tener instalado un JDK 17 concreto.

plugins {
    `java-library`
}

java {
    sourceCompatibility = JavaVersion.VERSION_17
    targetCompatibility = JavaVersion.VERSION_17
}

tasks.withType<JavaCompile>().configureEach {
    options.release.set(17)
    options.encoding = "UTF-8"
    options.compilerArgs.addAll(listOf("-Xlint:all", "-Xlint:-serial", "-Xlint:-options"))
}

dependencies {
    // Primitivas criptográficas: API ligera de BouncyCastle (X25519, Ed25519,
    // ChaCha20-Poly1305, SHA-256, HMAC, HKDF). Nunca primitivas propias.
    implementation("org.bouncycastle:bcprov-jdk18on:1.87")
    testImplementation("junit:junit:4.13.2")
}

// ---------------------------------------------------------------------------
// Implementación Rust (rust/mesh) para las pruebas diferenciales Java ↔ Rust.
// La biblioteca anfitriona (libunbound_mesh.dylib / .so) se compila con cargo y se
// pasa a la JVM de pruebas con -Dunbound.mesh.native=<ruta>. Con -PskipMeshNative
// no se compila y las variantes RUST de las pruebas se omiten si no está.
// Equivale a: (cd rust && cargo build --release -p unbound-mesh --features jni --lib)
val rustWorkspace: File = rootDir.resolve("../rust").canonicalFile
val meshNativeLib: File = rustWorkspace.resolve("target/release/" + System.mapLibraryName("unbound_mesh"))
val cargoExecutable: String = System.getenv("CARGO")
    ?: File(System.getProperty("user.home"), ".cargo/bin/cargo").takeIf { it.canExecute() }?.path
    ?: "cargo"
val skipMeshNative = providers.gradleProperty("skipMeshNative").isPresent

val buildMeshNative by tasks.registering(Exec::class) {
    description = "Compila libunbound_mesh (rust/mesh, características jni y bench) para la JVM anfitriona."
    group = "verification"
    onlyIf { !skipMeshNative }
    workingDir = rustWorkspace
    // opt-level 3 solo para unbound-mesh (raíz del LTO): el perfil del espacio de trabajo
    // es "s" y deja ChaCha20-Poly1305 3,5 veces más lento (rust/mesh/README.md).
    commandLine(
        cargoExecutable, "build", "--release", "-p", "unbound-mesh", "--features", "jni,bench", "--lib",
        "--config", "profile.release.package.unbound-mesh.opt-level=3",
        "--target-dir", rustWorkspace.resolve("target").path,
    )
    inputs.dir(rustWorkspace.resolve("mesh/src")).withPropertyName("sources")
    inputs.files(rustWorkspace.resolve("mesh/Cargo.toml"), rustWorkspace.resolve("Cargo.lock"))
        .withPropertyName("manifests")
    outputs.file(meshNativeLib).withPropertyName("library")
}

tasks.test {
    useJUnit()
    dependsOn(buildMeshNative)
    inputs.files(meshNativeLib).withPropertyName("meshNative").withPathSensitivity(PathSensitivity.NONE)
    systemProperty("unbound.mesh.native", if (skipMeshNative) "" else meshNativeLib.path)
    // Pruebas de rendimiento Java ↔ Rust (MeshBenchmark): solo con -PmeshBench.
    if (providers.gradleProperty("meshBench").isPresent) systemProperty("unbound.mesh.bench", "true")
    testLogging {
        events("failed")
        exceptionFormat = org.gradle.api.tasks.testing.logging.TestExceptionFormat.FULL
    }
}
