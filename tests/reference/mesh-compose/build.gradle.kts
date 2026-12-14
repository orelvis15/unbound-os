plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.plugin.compose")
}

// Referencia de APP-7: las pantallas de la malla (rust/apps/mesh) con Jetpack
// Compose + Material 3, contra el mismo servicio de malla por el mismo AIDL
// de apps/common, y el QR con la misma biblioteca que la app Java (ZXing).
android {
    namespace = "com.neomambi.unbound.ref.mesh"
    // Compose 1.13 exige compilar contra 37.1.
    compileSdk {
        version = release(37) { minorApiLevel = 1 }
    }

    defaultConfig {
        applicationId = "com.neomambi.unbound.ref.mesh"
        minSdk = 26
        targetSdk = 37
        versionCode = 1
        versionName = "1.0"
    }

    sourceSets {
        getByName("main") {
            aidl.directories.add("../../../apps/common/src/main/aidl")
            java.directories.add("../../../apps/common/src/main/java")
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"))
            // Misma clave que la malla de laboratorio: el servicio solo
            // atiende a apps con su firma.
            signingConfig = signingConfigs.getByName("debug")
        }
    }

    buildFeatures {
        compose = true
        aidl = true
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}

dependencies {
    implementation("androidx.activity:activity-compose:1.13.0")
    implementation("androidx.compose.foundation:foundation:1.13.0")
    implementation("androidx.compose.ui:ui:1.13.0")
    implementation("androidx.compose.material3:material3:1.4.0")
    implementation("androidx.lifecycle:lifecycle-runtime-compose:2.10.0")
    implementation("com.google.zxing:core:3.5.4")
}
