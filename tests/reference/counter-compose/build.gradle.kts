plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.plugin.compose")
}

// Referencia de UI-1: rust/apps/counter con Jetpack Compose + Material 3.
android {
    namespace = "com.neomambi.unbound.ref.counter"
    // Compose 1.13 exige compilar contra 37.1.
    compileSdk {
        version = release(37) { minorApiLevel = 1 }
    }

    defaultConfig {
        applicationId = "com.neomambi.unbound.ref.counter"
        minSdk = 26
        targetSdk = 37
        versionCode = 1
        versionName = "1.0"
    }

    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"))
            signingConfig = signingConfigs.getByName("debug")
        }
    }

    buildFeatures {
        compose = true
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}

dependencies {
    // Versiones estables fijadas (las mismas que usa el oráculo de colocación).
    implementation("androidx.activity:activity-compose:1.13.0")
    implementation("androidx.compose.foundation:foundation-layout:1.13.0")
    implementation("androidx.compose.ui:ui:1.13.0")
    implementation("androidx.compose.material3:material3:1.4.0")
}
