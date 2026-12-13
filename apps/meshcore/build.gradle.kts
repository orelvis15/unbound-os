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

tasks.test {
    useJUnit()
    testLogging {
        events("failed")
        exceptionFormat = org.gradle.api.tasks.testing.logging.TestExceptionFormat.FULL
    }
}
