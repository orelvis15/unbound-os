// Versiones fijadas: Compose Multiplatform 1.13.0, cuyo foundation-layout es
// el de androidx 1.13.0 (fuentes idénticas a Jetpack Compose 1.13.1).
plugins {
    kotlin("jvm") version "2.3.21"
    kotlin("plugin.compose") version "2.3.21"
    id("org.jetbrains.compose") version "1.13.0"
    application
}

dependencies {
    implementation(compose.desktop.currentOs)
    implementation("org.jetbrains.compose.foundation:foundation:1.13.0")
    implementation("org.jetbrains.compose.foundation:foundation-layout:1.13.0")
    implementation("org.jetbrains.compose.ui:ui:1.13.0")
    implementation("org.jetbrains.kotlinx:kotlinx-serialization-json:1.10.0")
}

kotlin {
    jvmToolchain(21)
}

application {
    mainClass.set("unbound.layout.oracle.OracleKt")
    applicationDefaultJvmArgs = listOf("-Djava.awt.headless=true", "-Xss16m")
}
