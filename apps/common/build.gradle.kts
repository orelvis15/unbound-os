plugins {
    id("com.android.library")
}

android {
    namespace = "com.neomambi.unbound.common"
    compileSdk = 37

    defaultConfig {
        minSdk = rootProject.extra["unboundMinSdk"] as Int
    }

    buildFeatures {
        aidl = true
        buildConfig = false
    }

    testOptions {
        unitTests.isReturnDefaultValues = false
        unitTests.all {
            // Textos de estado que la versión en Rust (rust/apps/settings) debe reproducir.
            it.systemProperty(
                "unbound.statusGolden",
                rootProject.file("../rust/apps/settings/tests/golden/status-text.tsv").absolutePath,
            )
            System.getProperty("unbound.updateGolden")?.let { v -> it.systemProperty("unbound.updateGolden", v) }
        }
    }

    compileOptions {
        // Java 9+ (List.of, Stream.toList, java.time…) en Android 8–13.
        isCoreLibraryDesugaringEnabled = true
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}

dependencies {
    testImplementation("junit:junit:4.13.2")
    coreLibraryDesugaring("com.android.tools:desugar_jdk_libs:" + rootProject.extra["desugarVersion"] as String)
}
