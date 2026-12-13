pluginManagement {
    repositories {
        google()
        mavenCentral()
        gradlePluginPortal()
    }
}

dependencyResolutionManagement {
    repositoriesMode.set(RepositoriesMode.FAIL_ON_PROJECT_REPOS)
    repositories {
        google()
        mavenCentral()
    }
}

rootProject.name = "unbound-apps"

// Contrato AIDL y constantes compartidas entre aplicaciones.
include(":common")
// Núcleo del protocolo de malla, Java puro y probado en la JVM.
include(":meshcore")
// Aplicaciones del sistema.
include(":tunnel")
include(":settings")
include(":mesh")
// Aplicación sonda para la matriz de aceptación (solo laboratorio).
include(":probe")
