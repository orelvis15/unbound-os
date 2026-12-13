plugins {
    id("com.android.application")
}

android {
    namespace = "com.neomambi.unbound.tunnel"
    compileSdk = 37

    defaultConfig {
        applicationId = "com.neomambi.unbound.tunnel"
        minSdk = 29
        targetSdk = 37
        versionCode = rootProject.extra["unboundVersionCode"] as Int
        versionName = rootProject.extra["unboundVersionName"] as String
        ndk {
            // Mismas ABI que compila net/scripts/build-android.sh.
            abiFilters += listOf("arm64-v8a", "x86_64")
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
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    testOptions {
        unitTests.isReturnDefaultValues = false
    }
}

dependencies {
    implementation(project(":common"))
    testImplementation("junit:junit:4.13.2")
    // org.json real para las pruebas en la JVM (android.jar solo trae stubs).
    testImplementation("org.json:json:20250517")
}
