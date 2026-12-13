plugins {
    id("com.android.application")
}

// Mismas ABI que compila net/scripts/build-android.sh.
val unboundAbis = listOf("arm64-v8a", "armeabi-v7a", "x86_64")
// -Punbound.abiSplits=true: un APK por ABI (≈ 7–11 MB en vez de ≈ 28 MB) para
// repartir las apps a teléfonos antiguos (docs/DISPOSITIVOS.md). La ROM usa el
// APK único (scripts/build-apks.sh).
val abiSplits = (findProperty("unbound.abiSplits") as String?).toBoolean()

android {
    namespace = "com.neomambi.unbound.tunnel"
    compileSdk = 37

    defaultConfig {
        applicationId = "com.neomambi.unbound.tunnel"
        minSdk = rootProject.extra["unboundMinSdk"] as Int
        targetSdk = 37
        versionCode = rootProject.extra["unboundVersionCode"] as Int
        versionName = rootProject.extra["unboundVersionName"] as String
        if (!abiSplits) {
            ndk {
                abiFilters += unboundAbis
            }
        }
    }

    if (abiSplits) {
        splits {
            abi {
                isEnable = true
                reset()
                include(*unboundAbis.toTypedArray())
                isUniversalApk = false
            }
        }
    }

    buildFeatures {
        buildConfig = true
    }

    buildTypes {
        release {
            isMinifyEnabled = false
        }
    }

    packaging {
        jniLibs {
            // Bibliotecas sin comprimir y alineadas a 16 KB.
            useLegacyPackaging = false
        }
    }

    compileOptions {
        // Java 9+ (List.of, Stream.toList, java.time…) en Android 8–13.
        isCoreLibraryDesugaringEnabled = true
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    testOptions {
        unitTests.isReturnDefaultValues = false
    }
}

dependencies {
    coreLibraryDesugaring("com.android.tools:desugar_jdk_libs:" + rootProject.extra["desugarVersion"] as String)
    implementation(project(":common"))
    testImplementation("junit:junit:4.13.2")
    // org.json real para las pruebas en la JVM (android.jar solo trae stubs).
    testImplementation("org.json:json:20250517")
}
