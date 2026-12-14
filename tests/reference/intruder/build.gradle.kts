plugins {
    id("com.android.application")
}

// R-05: una app cualquiera que intenta administrar Unbound. Se compila sin
// firmar; tests/ui/e2e_r05.py la firma con una clave nueva, distinta de la
// de Unbound, como la de cualquier app instalada por el usuario.
android {
    namespace = "com.neomambi.unbound.ref.intruder"
    compileSdk = 37

    defaultConfig {
        applicationId = "com.neomambi.unbound.ref.intruder"
        minSdk = 26
        targetSdk = 37
        versionCode = 1
        versionName = "1.0"
    }

    flavorDimensions += "kind"
    productFlavors {
        // Pide el permiso CONTROL y prueba cada entrada de Unbound.
        create("plain") {
            dimension = "kind"
        }
        // Además declara CONTROL como permiso normal (ocupación del nombre):
        // Android debe negarse a instalarla.
        create("squat") {
            dimension = "kind"
            applicationIdSuffix = ".squat"
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}
