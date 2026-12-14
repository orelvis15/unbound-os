plugins {
    id("com.android.application")
}

// Lector de pantalla de pruebas: un servicio de accesibilidad sin efectos que,
// activo, hace que las apps se comporten como con TalkBack. Solo laboratorio.
android {
    namespace = "com.neomambi.unbound.uireader"
    compileSdk = 37

    defaultConfig {
        applicationId = "com.neomambi.unbound.uireader"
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
