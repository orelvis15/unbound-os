// Apps de referencia (variante A de docs/RUST-NATIVO.md): la misma pantalla
// escrita con las herramientas oficiales de Google, para comparar
// comportamiento, semántica y medidas con la versión en Rust (variante B).
// Proyecto aparte: Kotlin y Compose no entran en la compilación del sistema.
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

rootProject.name = "unbound-reference"

include(":counter-compose")
include(":status-compose")
include(":appearance-compose")
include(":peers-compose")
include(":chat-compose")
include(":launcher-compose")
include(":launcher-corpus")
include(":mesh-compose")
// Agente de pruebas por accesibilidad (UiAutomation), solo laboratorio.
include(":uidriver")
include(":uireader")
include(":uiime")
include(":intruder")
