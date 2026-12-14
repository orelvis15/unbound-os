plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.plugin.compose")
}

// Referencia de APP-1: rust/apps/settings con Jetpack Compose + Material 3,
// leyendo el mismo servicio de túnel por el mismo AIDL de apps/common.
android {
    namespace = "com.neomambi.unbound.ref.status"
    // Compose 1.13 exige compilar contra 37.1.
    compileSdk {
        version = release(37) { minorApiLevel = 1 }
    }

    defaultConfig {
        applicationId = "com.neomambi.unbound.ref.status"
        minSdk = 26
        targetSdk = 37
        versionCode = 1
        versionName = "1.0"
    }

    sourceSets {
        getByName("main") {
            // Contrato y textos oficiales de la pantalla Java (los mismos bytes).
            aidl.directories.add("../../../apps/common/src/main/aidl")
            java.directories.add("../../../apps/common/src/main/java")
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"))
            // Misma clave que el túnel de laboratorio: el permiso CONTROL es de firma.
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
}
