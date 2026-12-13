plugins {
    id("com.android.library")
}

android {
    namespace = "com.neomambi.unbound.common"
    compileSdk = 37

    defaultConfig {
        minSdk = rootProject.extra["unboundMinSdk"] as Int
    }

    buildFeatures {
        aidl = true
        buildConfig = false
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
}
