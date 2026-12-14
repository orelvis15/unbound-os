# Unbound OS en Rust nativo (Parte II)

Plan de trabajo para sustituir de forma progresiva el código Java propio por
Rust, incluidas las aplicaciones, con una interfaz declarativa al estilo de
Compose. Parte de la especificación `Manigua-OS-II.md` (§16–§30; los nombres
Manigua pasan a Unbound) y del análisis del 2026-12-13.

## Objetivo y límite

- **Todo el código de autor en Rust**: lógica, estado, pantallas, protocolo de
  malla y control del túnel.
- **Se conservan** APK, ART, el sistema de ventanas, los controladores y el
  navegador (Vanadium). La rama sin ART (§29 de la Parte II) queda fuera.
- **Queda un adaptador Java fijo, genérico y sin lógica** (`apps/uihost` y los
  servicios mínimos), porque Android solo expone en Java: `VpnService`,
  Bluetooth LE, notificaciones, receptores de arranque, administración de
  dispositivo, petición de permisos, `InputConnection` (teclado) y
  `AccessibilityNodeProvider` (TalkBack). Rust lo controla todo por JNI; el
  adaptador solo reenvía.
- Cada servicio Rust funciona también como biblioteca dentro de su APK: en el
  nivel 3 (`docs/DISPOSITIVOS.md`) no hay servicios de sistema.

## Regla del oráculo

Ninguna pieza sustituye a la anterior hasta coincidir con la implementación de
referencia, en pruebas automáticas y en el emulador:

| Pieza | Referencia | Cómo se compara |
|---|---|---|
| Control del túnel (`TunnelController`, `Backoff`, `ProcNetOwner`, paquetes firmados) | La versión Java actual | Mismos escenarios y secuencias aleatorias contra ambas implementaciones en la JVM (Rust cargado por JNI); registros de efectos idénticos |
| Protocolo de malla | `apps/meshcore` (Java), vectores de freedom-mesh y vectores oficiales de Noise | Vectores byte a byte; interoperabilidad Java ↔ Rust en vivo; almacén persistente legible por ambas versiones |
| Medida y colocación | Jetpack Compose `foundation-layout` (código de androidx, versión fijada) | Mismos árboles en Compose (escritorio, Compose Multiplatform) y en `unbound-ui-layout`; posiciones y tamaños idénticos al píxel |
| Texto, teclado, accesibilidad | Vistas de Android (`TextView`, `EditText`, árbol de accesibilidad) | El primer dibujante usa esas vistas; el árbol semántico se compara con el volcado de UiAutomator |
| Pantallas | La versión Java de cada app | Mismos datos, mismo contenido visible y semántico; medición A/B |

## Piezas

| Ruta | Crate o módulo | Sustituye a |
|---|---|---|
| `net/policy`, `net/engine` | Control del túnel en Rust (JNI) | `apps/tunnel/.../core/*.java` |
| `rust/mesh` | `unbound-mesh` (GPL-3.0-or-later) | `apps/meshcore` |
| `rust/ui/layout` | `unbound-ui-layout` (Apache-2.0, deriva de Compose) | — |
| `rust/ui/core` | `unbound-ui` | — |
| `rust/ui/android` | `unbound-ui-android` (JNI) | — |
| `apps/uihost` | Adaptador Java fijo: actividad, dibujante con vistas, texto, teclado, accesibilidad | — |
| `rust/apps/counter` | UI-1 | — |
| `rust/apps/settings` | APP-1 (estado en solo lectura) | `apps/settings` (vista de estado) |

## Fases

1. **Lógica a Rust sin tocar pantallas**: control del túnel y protocolo de malla.
2. **`unbound-ui`**: árbol con claves e identificadores generacionales, estado
   con versiones, reconciliación por subárbol, efectos cancelables, semántica,
   medida y colocación. Dibujante 1: vistas de Android a través de `apps/uihost`.
3. **UI-1 y APP-1** en el emulador, con R-01 a R-08 donde apliquen.
4. **Dibujante propio** (GPU) solo donde la medición A/B/C lo justifique.
5. **Servicios de sistema** en la ROM (niveles 1 y 2), con los mismos crates.

## Pruebas y mediciones obligatorias

- Unitarias en cada crate; diferenciales contra la referencia; e2e en el
  emulador desde el Mac (primera etapa: solo emulador).
- Medición por variante con el mismo emulador, imagen y orden alternado:
  PSS (`dumpsys meminfo`), arranque en frío hasta el primer cuadro
  (`am start -W`), tiempos de cuadro (`dumpsys gfxinfo … framestats`) y
  tamaño de APK por ABI. Al menos 10 repeticiones por variante en el
  emulador; los resultados crudos se guardan en `tests/perf/results/`.
  El emulador no sirve para energía ni para conclusiones de un teléfono real
  (§27 de la Parte II): solo para detectar regresiones.

## Convenciones

- Comentarios y documentación en español; commits en inglés.
- `unsafe` solo en los módulos de frontera (JNI, FFI), con invariantes escritas.
- Ningún pánico cruza la frontera JNI (`catch_unwind`).
- Bibliotecas nativas alineadas a 16 KiB, igual que `net/`.
- Código derivado de AOSP o de androidx: se cita el archivo y la versión de
  origen, con su licencia Apache-2.0 en `NOTICE`.

## Estado

| Fase | Estado |
|---|---|
| 1. Control del túnel en Rust | En curso |
| 1. Protocolo de malla en Rust | En curso |
| 2. `unbound-ui-layout` contra Compose | En curso |
| 2. `unbound-ui` y adaptador Android | En curso |
| 3. UI-1 y APP-1 en el emulador | Pendiente |
| 4. Dibujante propio | Pendiente |
| 5. Servicios de sistema | Pendiente |
