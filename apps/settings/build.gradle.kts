plugins {
    id("com.android.application")
}

android {
    namespace = "com.neomambi.unbound.settings"
    compileSdk = 37

    defaultConfig {
        applicationId = "com.neomambi.unbound.settings"
        minSdk = 29
        targetSdk = 37
        versionCode = rootProject.extra["unboundVersionCode"] as Int
        versionName = rootProject.extra["unboundVersionName"] as String
    }

    buildTypes {
        release {
            isMinifyEnabled = false
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}

dependencies {
    implementation(project(":common"))
}
