// SPDX-License-Identifier: GPL-3.0-or-later
// UnboundMesh: servicio y aplicación de mensajes locales P2P (BLE), compatible
// con Neo Mambí Mesh Chat. GPL-3.0-or-later por derivar de freedom-mesh.

plugins {
    id("com.android.application")
}

android {
    namespace = "com.neomambi.unbound.mesh"
    compileSdk = 37

    defaultConfig {
        applicationId = "com.neomambi.unbound.mesh"
        minSdk = rootProject.extra["unboundMinSdk"] as Int
        targetSdk = 37
        versionCode = rootProject.extra["unboundVersionCode"] as Int
        versionName = rootProject.extra["unboundVersionName"] as String
        // Protocolo de malla en Rust (rust/mesh, libunbound_mesh), validado en
        // MESH-01 con redes enteras en Rust y mixtas: es el predeterminado. El
        // de Java sigue disponible con -Punbound.nativeMesh=false.
        buildConfigField(
            "boolean",
            "NATIVE_MESH",
            (project.findProperty("unbound.nativeMesh")?.toString() != "false").toString(),
        )
    }

    buildFeatures {
        buildConfig = true
    }

    buildTypes {
        release {
            isMinifyEnabled = false
        }
    }

    compileOptions {
        // Java 9+ (List.of, Stream.toList, java.time…) en Android 8–13.
        isCoreLibraryDesugaringEnabled = true
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    packaging {
        resources {
            excludes += setOf("META-INF/versions/9/OSGI-INF/MANIFEST.MF", "META-INF/DEPENDENCIES")
        }
    }

    testOptions {
        unitTests.all {
            // Matrices del codificador QR en Rust (rust/qr) que QrGoldenTest
            // compara con ZXing. Entrada de la tarea: si cambia, se repite.
            val qrGolden = rootProject.file("../rust/qr/tests/golden/zxing-matrices.txt")
            it.inputs.file(qrGolden)
            it.systemProperty("unbound.qrGolden", qrGolden.absolutePath)
            // Historial en Rust (NativeMessageLog) frente a MessageLog: la
            // biblioteca anfitriona que compila :meshcore (-PskipMeshNative la omite).
            if (!providers.gradleProperty("skipMeshNative").isPresent) {
                val meshLib = rootProject.file("../rust/target/release/" + System.mapLibraryName("unbound_mesh"))
                it.dependsOn(":meshcore:buildMeshNative")
                // Entrada de la tarea: si la biblioteca cambia, las pruebas se repiten.
                it.inputs.file(meshLib).withPropertyName("meshNative").withPathSensitivity(PathSensitivity.NONE)
                it.systemProperty("unbound.mesh.native", meshLib.absolutePath)
            }
        }
    }
}

dependencies {
    coreLibraryDesugaring("com.android.tools:desugar_jdk_libs:" + rootProject.extra["desugarVersion"] as String)
    implementation(project(":common"))
    implementation(project(":meshcore"))
    // Anfitrión de las pantallas en Rust (rust/apps/mesh).
    implementation(project(":uihost"))
    // ZXing (Apache-2.0) solo en las pruebas: referencia del codificador QR en
    // Rust (QrGoldenTest). Las pantallas leen y dibujan el QR con rust/qr.
    testImplementation("com.google.zxing:core:3.5.4")
    testImplementation("junit:junit:4.13.2")
    // org.json real para MessageLog en la JVM (android.jar solo trae stubs).
    testImplementation("org.json:json:20250517")
}
