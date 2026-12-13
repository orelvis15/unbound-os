plugins {
    id("com.android.application") version "9.5.0" apply false
    id("com.android.library") version "9.5.0" apply false
}

// Versión única de Unbound OS para todas las aplicaciones.
extra["unboundVersionName"] = "0.2.0"
extra["unboundVersionCode"] = 2
// Android 8.0: nivel "apps sobre el sistema" para teléfonos antiguos (docs/DISPOSITIVOS.md).
extra["unboundMinSdk"] = 26
extra["desugarVersion"] = "2.1.5"
