plugins {
    id("com.android.application")
}

// Teclado de pruebas: hace por órdenes de adb lo mismo que un teclado real
// sobre la InputConnection del campo enfocado (componer, confirmar, borrar,
// mover la selección, acción del editor) y devuelve lo que el editor le
// informa. Sirve para comparar campos de texto de Compose y de unbound-ui.
// Solo laboratorio.
android {
    namespace = "com.neomambi.unbound.uiime"
    compileSdk = 37

    defaultConfig {
        applicationId = "com.neomambi.unbound.uiime"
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
