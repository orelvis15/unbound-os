plugins {
    id("com.android.application")
}

// Agente de pruebas: lee el árbol de accesibilidad de la ventana activa y
// activa nodos como lo haría TalkBack (ACTION_CLICK). Solo laboratorio.
android {
    namespace = "com.neomambi.unbound.uidriver"
    compileSdk = 37

    defaultConfig {
        applicationId = "com.neomambi.unbound.uidriver"
        minSdk = 26
        targetSdk = 37
        versionCode = 1
        versionName = "1.0"
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}
