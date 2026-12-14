plugins {
    id("com.android.library")
}

// Anfitrión de unbound-ui: dibuja con vistas de Android lo que decide el
// núcleo en Rust (rust/ui). Sin lógica de aplicación: decodifica parches,
// mide hojas y reenvía eventos (docs/RUST-NATIVO.md).
android {
    namespace = "com.neomambi.unbound.ui"
    compileSdk = 37

    defaultConfig {
        minSdk = rootProject.extra["unboundMinSdk"] as Int
        consumerProguardFiles("consumer-rules.pro")
    }

    buildFeatures {
        buildConfig = false
    }

    compileOptions {
        isCoreLibraryDesugaringEnabled = true
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    testOptions {
        unitTests.isReturnDefaultValues = false
        unitTests.all {
            // Lote de referencia compartido con rust/ui/core (patch.rs).
            it.systemProperty(
                "unbound.patchGolden",
                rootProject.file("../rust/ui/core/tests/golden/patch-batch-v1.hex").absolutePath,
            )
        }
    }
}

dependencies {
    coreLibraryDesugaring("com.android.tools:desugar_jdk_libs:" + rootProject.extra["desugarVersion"] as String)
    implementation(project(":common"))
    testImplementation("junit:junit:4.13.2")
}
