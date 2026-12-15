plugins {
    id("com.android.application")
}

// UnboundSettings, la app de Ajustes de la ROM (APP-1, APP-6 y APP-8 en
// docs/RUST-NATIVO.md): las pantallas y la lógica están en rust/apps/settings;
// este módulo empaqueta la biblioteca (rust/scripts/build-ui-apps.sh settings),
// el anfitrión fijo :uihost y los adaptadores del túnel y de la malla. Sustituye
// a la app Java del mismo paquete.
val unboundAbis = listOf("arm64-v8a", "armeabi-v7a", "x86_64")

android {
    namespace = "com.neomambi.unbound.settings.ui"
    compileSdk = 37

    defaultConfig {
        applicationId = "com.neomambi.unbound.settings"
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

    testOptions {
        unitTests.all {
            // Bytes de referencia que la app en Rust decodifica (status.rs).
            it.systemProperty(
                "unbound.statusPayloadGolden",
                rootProject.file("../rust/apps/settings/tests/golden/status-payload-v1.hex").absolutePath,
            )
            System.getProperty("unbound.updateGolden")?.let { v -> it.systemProperty("unbound.updateGolden", v) }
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
    implementation(project(":common"))
    testImplementation("junit:junit:4.13.2")
}
