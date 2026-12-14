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

// Oráculo de las listas perezosas (LazyOracle.kt), aparte del de árboles:
//   ./gradlew runLazy --args="<fixtures> <goldens>"
tasks.register<JavaExec>("runLazy") {
    group = "application"
    mainClass.set("unbound.layout.oracle.LazyOracleKt")
    classpath = sourceSets["main"].runtimeClasspath
    jvmArgs("-Djava.awt.headless=true", "-Xss16m")
}

// LazyOracle.kt llama al LazyList interno de foundation (el único que acepta
// beyondBoundsItemCount): foundation se declara módulo amigo.
tasks.withType<org.jetbrains.kotlin.gradle.tasks.KotlinCompile>().configureEach {
    friendPaths.from(
        configurations.named("compileClasspath").map { cp -> cp.filter { it.name.startsWith("foundation-desktop") } }
    )
}
