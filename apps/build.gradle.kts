plugins {
    id("com.android.application") version "9.5.0" apply false
    id("com.android.library") version "9.5.0" apply false
}

// Versión única de Unbound OS para todas las aplicaciones.
extra["unboundVersionName"] = "0.2.0"
extra["unboundVersionCode"] = 2
