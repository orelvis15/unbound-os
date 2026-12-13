// SPDX-License-Identifier: GPL-3.0-or-later
// UnboundMesh: servicio y aplicación de mensajes locales P2P (BLE), compatible
// con Neo Mambí Mesh Chat. GPL-3.0-or-later por derivar de freedom-mesh.

plugins {
    id("com.android.application")
}

android {
    namespace = "com.neomambi.unbound.mesh"
    compileSdk = 37

    defaultConfig {
        applicationId = "com.neomambi.unbound.mesh"
        minSdk = 29
        targetSdk = 37
        versionCode = rootProject.extra["unboundVersionCode"] as Int
        versionName = rootProject.extra["unboundVersionName"] as String
    }

    buildFeatures {
        buildConfig = true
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

    packaging {
        resources {
            excludes += setOf("META-INF/versions/9/OSGI-INF/MANIFEST.MF", "META-INF/DEPENDENCIES")
        }
    }
}

dependencies {
    implementation(project(":common"))
    implementation(project(":meshcore"))
    // Solo codificación y lectura de QR (Apache-2.0, Java puro, sin red).
    implementation("com.google.zxing:core:3.5.4")
}
