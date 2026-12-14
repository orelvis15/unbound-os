plugins {
    id("com.android.application")
}

// APP-5: app de prueba con una actividad de inicio por etiqueta difícil
// (labels.py genera el manifiesto). Sirve para comparar en el emulador el
// orden y la búsqueda del lanzador en Rust con los de Launcher3.
android {
    namespace = "com.neomambi.unbound.ref.corpus"
    compileSdk = 36

    defaultConfig {
        applicationId = "com.neomambi.unbound.ref.corpus"
        minSdk = 26
        targetSdk = 36
        versionCode = 1
        versionName = "1.0"
    }

    buildTypes {
        release {
            isMinifyEnabled = false
            signingConfig = signingConfigs.getByName("debug")
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}
