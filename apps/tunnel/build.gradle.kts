plugins {
    id("com.android.application")
}

// Mismas ABI que compila net/scripts/build-android.sh.
val unboundAbis = listOf("arm64-v8a", "armeabi-v7a", "x86_64")
// -Punbound.abiSplits=true: un APK por ABI (≈ 7–11 MB en vez de ≈ 28 MB) para
// repartir las apps a teléfonos antiguos (docs/DISPOSITIVOS.md). La ROM usa el
// APK único (scripts/build-apks.sh).
val abiSplits = (findProperty("unbound.abiSplits") as String?).toBoolean()

android {
    namespace = "com.neomambi.unbound.tunnel"
    compileSdk = 37

    defaultConfig {
        applicationId = "com.neomambi.unbound.tunnel"
        minSdk = rootProject.extra["unboundMinSdk"] as Int
        targetSdk = 37
        versionCode = rootProject.extra["unboundVersionCode"] as Int
        versionName = rootProject.extra["unboundVersionName"] as String
        // Lógica de control en Rust (libunboundnet), validada con captura en
        // el emulador (API 35 y Android 8): es la predeterminada. La de Java
        // sigue disponible con -Punbound.nativeCore=false.
        buildConfigField(
            "boolean",
            "NATIVE_CORE",
            (project.findProperty("unbound.nativeCore")?.toString() != "false").toString(),
        )
        if (!abiSplits) {
            ndk {
                abiFilters += unboundAbis
            }
        }
    }

    if (abiSplits) {
        splits {
            abi {
                isEnable = true
                reset()
                include(*unboundAbis.toTypedArray())
                isUniversalApk = false
            }
        }
    }

    buildFeatures {
        buildConfig = true
    }

    buildTypes {
        release {
            isMinifyEnabled = false
        }
    }

    packaging {
        jniLibs {
            // Bibliotecas sin comprimir y alineadas a 16 KB.
            useLegacyPackaging = false
        }
    }

    compileOptions {
        // Java 9+ (List.of, Stream.toList, java.time…) en Android 8–13.
        isCoreLibraryDesugaringEnabled = true
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    testOptions {
        unitTests.isReturnDefaultValues = false
    }
}

// Pruebas de paridad Java/Rust en la JVM: cada prueba de core/ corre contra la
// versión Java y contra la de Rust (libunboundnet compilada para el anfitrión,
// con las funciones de diagnóstico). Propiedades:
//   -Punbound.nativeLib=<ruta>  usar esa biblioteca y no compilar nada
//   -Punbound.skipNative=true   solo Java (sin Rust instalado)
//   -Punbound.bench=true        medir Java frente a Rust (compila en release)
val netDir = rootProject.projectDir.resolve("../net").canonicalFile
val skipNative = (findProperty("unbound.skipNative") as String?).toBoolean()
val benchNative = (findProperty("unbound.bench") as String?).toBoolean()
val nativeLibOverride = findProperty("unbound.nativeLib") as String?
val hostLibName = System.getProperty("os.name").lowercase().let {
    when {
        it.contains("mac") -> "libunboundnet.dylib"
        it.contains("win") -> "unboundnet.dll"
        else -> "libunboundnet.so"
    }
}
val hostLib = nativeLibOverride
    ?: netDir.resolve("target/${if (benchNative) "release" else "debug"}/$hostLibName").path

val buildHostNative by tasks.registering(Exec::class) {
    description = "Compila libunboundnet para el anfitrión (pruebas de paridad en la JVM)."
    workingDir = netDir
    val cargoHome = System.getenv("CARGO_HOME") ?: (System.getProperty("user.home") + "/.cargo")
    val cargo = System.getenv("CARGO") ?: File(cargoHome, "bin/cargo").takeIf { it.exists() }?.path ?: "cargo"
    commandLine(
        listOfNotNull(
            cargo, "build", "-p", "unbound-net", "--lib", "--features", "diagnostics",
            if (benchNative) "--release" else null,
        ),
    )
    onlyIf { !skipNative && nativeLibOverride == null }
}

tasks.withType<Test>().configureEach {
    if (!skipNative) {
        dependsOn(buildHostNative)
        // Entrada de la tarea: si solo cambia Rust, las pruebas de paridad se
        // repiten (si no, Gradle las daría por al día).
        inputs.file(hostLib).withPropertyName("hostNative").withPathSensitivity(PathSensitivity.NONE)
    }
    systemProperty("unbound.nativeLib", if (skipNative) "" else hostLib)
    systemProperty("unbound.skipNative", skipNative.toString())
    systemProperty("unbound.bench", benchNative.toString())
    systemProperty("unbound.vectors", netDir.resolve("config/tests/vectors").path)
    // Las secuencias aleatorias y la medición necesitan algo más de memoria.
    maxHeapSize = "1g"
    testLogging {
        events("skipped", "failed")
        showStandardStreams = benchNative
    }
}

dependencies {
    coreLibraryDesugaring("com.android.tools:desugar_jdk_libs:" + rootProject.extra["desugarVersion"] as String)
    implementation(project(":common"))
    testImplementation("junit:junit:4.13.2")
    // org.json real para las pruebas en la JVM (android.jar solo trae stubs).
    testImplementation("org.json:json:20250517")
}
