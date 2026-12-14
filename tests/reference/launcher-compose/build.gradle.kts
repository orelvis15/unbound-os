plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.plugin.compose")
}

// Referencia de APP-5: rust/apps/launcher con Jetpack Compose + Material 3. El orden
// y la búsqueda usan el código de Launcher3 sin cambios (src/main/java/com/android/launcher3).
android {
    namespace = "com.neomambi.unbound.ref.launcher"
    // Compose 1.13 exige compilar contra 37.1.
    compileSdk {
        version = release(37) { minorApiLevel = 1 }
    }

    defaultConfig {
        applicationId = "com.neomambi.unbound.ref.launcher"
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
    implementation("androidx.activity:activity-compose:1.13.0")
    implementation("androidx.compose.foundation:foundation:1.13.0")
    implementation("androidx.compose.ui:ui:1.13.0")
    implementation("androidx.compose.material3:material3:1.4.0")
    // @Nullable de StringMatcherUtility (Launcher3).
    implementation("androidx.annotation:annotation:1.9.1")
}
