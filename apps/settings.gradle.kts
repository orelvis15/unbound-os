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
// Anfitrión de unbound-ui (interfaz declarativa en Rust, docs/RUST-NATIVO.md).
include(":uihost")
// Apps escritas en Rust sobre unbound-ui (rust/apps/*).
include(":ui-counter")
include(":ui-settings")
include(":ui-appearance")
include(":ui-peers")
include(":ui-chat")
include(":ui-launcher")
// Aplicaciones del sistema.
include(":tunnel")
include(":settings")
include(":mesh")
// Aplicación sonda para la matriz de aceptación (solo laboratorio).
include(":probe")
