plugins {
    id("com.android.application")
}

// APP-5 (docs/RUST-NATIVO.md): lanzador opcional en rust/apps/launcher;
// este módulo empaqueta la biblioteca (build-ui-apps.sh launcher), el
// anfitrión fijo :uihost y la traducción de LauncherApps a bytes (sin lógica).
val unboundAbis = listOf("arm64-v8a", "armeabi-v7a", "x86_64")

android {
    namespace = "com.neomambi.unbound.launcher.ui"
    compileSdk = 37

    defaultConfig {
        applicationId = "com.neomambi.unbound.launcherui"
        minSdk = rootProject.extra["unboundMinSdk"] as Int
        targetSdk = 37
        versionCode = rootProject.extra["unboundVersionCode"] as Int
        versionName = rootProject.extra["unboundVersionName"] as String
        ndk {
            abiFilters += unboundAbis
        }
    }

    buildFeatures {
        buildConfig = false
    }

    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
            // Laboratorio: firma de depuración para instalar en el emulador.
            signingConfig = signingConfigs.getByName("debug")
        }
    }

    packaging {
        jniLibs {
            useLegacyPackaging = false
        }
    }


    compileOptions {
        isCoreLibraryDesugaringEnabled = true
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}

dependencies {
    coreLibraryDesugaring("com.android.tools:desugar_jdk_libs:" + rootProject.extra["desugarVersion"] as String)
    implementation(project(":uihost"))
}
