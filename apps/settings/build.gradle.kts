plugins {
    id("com.android.application")
}

android {
    namespace = "com.neomambi.unbound.settings"
    compileSdk = 37

    defaultConfig {
        applicationId = "com.neomambi.unbound.settings"
        minSdk = rootProject.extra["unboundMinSdk"] as Int
        targetSdk = 37
        versionCode = rootProject.extra["unboundVersionCode"] as Int
        versionName = rootProject.extra["unboundVersionName"] as String
    }

    buildTypes {
        release {
            isMinifyEnabled = false
            // Laboratorio: firma de depuración para medir la versión release en
            // el emulador (tests/perf). La ROM firma con sus propias claves.
            signingConfig = signingConfigs.getByName("debug")
        }
    }

    compileOptions {
        // Java 9+ (List.of, Stream.toList, java.time…) en Android 8–13.
        isCoreLibraryDesugaringEnabled = true
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}

dependencies {
    coreLibraryDesugaring("com.android.tools:desugar_jdk_libs:" + rootProject.extra["desugarVersion"] as String)
    implementation(project(":common"))
}
