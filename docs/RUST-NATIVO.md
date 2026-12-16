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
| Pantallas | La versión Java de cada app, mientras existe; al retirarla, sus textos quedan fijados (`tests/golden/java-strings.xml` de cada app) y la comparación en vivo sigue contra la referencia en Compose | Mismos datos, mismo contenido visible y semántico; medición A/B |

## Piezas

| Ruta | Crate o módulo | Sustituye a |
|---|---|---|
| `net/policy`, `net/engine` | Control del túnel en Rust (JNI) | `apps/tunnel/.../core/*.java` |
| `net/policy/src/bridges.rs`, `net/engine/src/jni_service.rs` | Puentes de Tor de la persona | Qué líneas se aceptan y cómo sale Tor según lo que se pueda leer; sin original en Android, el oráculo es `core/BridgeRules.java` |
| `net/policy/src/service.rs`, `net/engine/src/jni_service.rs` | Reglas de los servicios Android del túnel | Las decisiones de `ControlService`, `GuardService`, `Lockdown`, `DeviceProfile`, `BootReceiver`, `PrivateDnsDefault`, `TransportStore` y las direcciones de `TunnelService` (Java queda como oráculo en `core/ServiceRules.java`) |
| `rust/mesh` | `unbound-mesh` (GPL-3.0-or-later) | `apps/meshcore` |
| `rust/mesh/src/history.rs`, `rust/mesh/src/service.rs` | Historial de conversaciones y reglas del servicio Android de la malla | `MessageLog` y las decisiones de `MeshService` (quién llama, argumentos de `sendLocal`, batería); Java queda como oráculo |
| `rust/ui/layout` | `unbound-ui-layout` (Apache-2.0, deriva de Compose) | — |
| `rust/ui/core` | `unbound-ui` | — |
| `rust/ui/android` | `unbound-ui-android` (JNI) | — |
| `apps/uihost` | Adaptador Java fijo: actividad, dibujante con vistas, texto, teclado, accesibilidad | — |
| `rust/apps/counter` | UI-1 | — |
| `rust/apps/settings` | APP-1 (estado), APP-6 (modo e importación), APP-8 (asistente de primera ejecución y malla local) y los puentes de Tor: toda la app de Ajustes, empaquetada por `apps/ui-settings` como UnboundSettings | `MainActivity`, `SetupActivity` y `MeshSection` de `apps/settings` (retirada el 2026-12-15) |
| `rust/apps/launcher` | APP-5 (lanzador opcional): orden y búsqueda portados de Launcher3 (`src/l3`, ver `NOTICE`) | — (el lanzador del sistema sigue siendo Launcher3) |
| `apps/ui-launcher` | Fuentes y órdenes del lanzador: `LauncherApps` por perfil, iconos y abrir apps (sin lógica) | — |
| `rust/apps/mesh` | APP-7: pantallas de la malla (contactos, tarjeta y QR, conversación) | `MeshActivity` y `ConversationActivity` de `apps/mesh` (retiradas el 2026-12-15) |
| `apps/mesh/.../ui` | Puente de APP-7 con el servicio de malla (`IUnboundMesh` v2, en el mismo proceso) y decodificación de imágenes a píxeles con el códec del sistema (sin lógica) | — |
| `rust/qr` | `unbound-qr` (Apache-2.0, port del codificador y del lector QR de ZXing 3.5.4, ver `NOTICE`) | `Qr.encode` y `Qr.decode` (ZXing en Java) en la app de malla en Rust |
| `rust/mesh/examples/lab_peer.rs` | Nodo de malla de laboratorio en el anfitrión para las pruebas de extremo a extremo | — |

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
- Las pruebas de la JVM que cargan una biblioteca de Rust la declaran como
  entrada de la tarea (`inputs.file`): si solo cambia el código Rust, Gradle
  las repite en lugar de darlas por al día con el resultado anterior.
- `apps/gradle.properties` desactiva la vigilancia de ficheros de Gradle
  (`org.gradle.vfs.watch=false`): en el volumen de datos del Mac perdió el
  cambio de un `.java` y empaquetó la clase anterior sin recompilar.

## Estado

| Fase | Estado |
|---|---|
| 1. Control del túnel en Rust | **Paridad en la JVM**: 103 pruebas, cada clase contra Java y contra Rust, más diferenciales con semilla (200.000 eventos del controlador, 40.000 configuraciones, 15.945 paquetes alterados). **Predeterminado** en el servicio; la lógica de Java queda con `-Punbound.nativeCore=false`. **Ensayos con captura en el emulador: PASS** en API 35 (0 fugas en 6.025 paquetes) y en Android 8 con 2 GB y perfil ligero (0 fugas en 1.233 paquetes), bloqueo y Tor hasta READY_TOR, con el registro «lógica de control rust» |
| 1. Protocolo de malla en Rust | **Paridad en la JVM**: 77 pruebas, escenarios en las dos implementaciones, redes mixtas Java↔Rust, migración del almacén en los dos sentidos y 10 semillas × 300 operaciones. **Predeterminado** en la app; el protocolo de Java queda con `-Punbound.nativeMesh=false`. **MESH-01 en tres emuladores: PASS** con la red entera en Rust y en las dos redes mixtas (B en Java entre A y C en Rust, y al revés): entrega guardando y reenviando en B, sobre conservado tras reiniciar B, una sola entrega y 0 tramas A–C |
| 1. Reglas de los servicios del túnel en Rust | **Hecho** el 2026-12-15 (ver abajo): los servicios Java del túnel quedan como adaptadores de Android |
| 1. Historial de la malla en Rust | **Hecho** el 2026-12-15 (ver abajo): `NativeMessageLog` con el protocolo en Rust, los mismos ficheros que la app Java |
| 1. Reglas del servicio de la malla en Rust | **Hecho** el 2026-12-15 (ver abajo): `MeshService` queda como adaptador de Android |
| 1. Transporte Bluetooth de la malla en Rust | **Hecho** el 2026-12-15 (ver abajo): `BleTransport` queda como adaptador de Android; probado entre dos emuladores |
| 2. `unbound-ui-layout` contra Compose | **Hecho** (ver abajo) |
| 2. `unbound-ui` y adaptador Android | **Hecho** con el dibujante de vistas |
| 3. UI-1 (contador) | **Hecho en el emulador** |
| 3. APP-1 (estado en solo lectura) | **Hecho en el emulador** |
| 3. APP-2 (preferencias de aspecto) | **Hecho en el emulador** |
| 3. APP-3 (lista de 10 000 pares) | **Hecho en el emulador** (ver abajo) |
| 3. APP-4 (conversación con campo de texto) | **Hecho en el emulador** (ver abajo) |
| 3. APP-5 (lanzador opcional) | **Hecho en el emulador** (ver abajo), también con un perfil de trabajo (R-04) |
| 3. APP-6 (cambio de modo con confirmación e importación de paquetes firmados) | **Hecho en el emulador** (ver abajo) |
| 3. APP-7 (pantallas de la malla: contactos, tarjeta y QR, conversación) | **Hecho en el emulador** (ver abajo), con el adaptador de laboratorio; el transporte Bluetooth se prueba aparte, entre dos emuladores. Falta la radio de teléfonos reales |
| 3. APP-8 (Ajustes completos: asistente de primera ejecución y malla local) | **Hecho en el emulador** (ver abajo). Con APP-1, APP-6 y APP-8 la app de Ajustes en Rust hace todo lo que hace la Java |
| 3. Pantallas en Rust como únicas | **Hecho** el 2026-12-15: UnboundSettings es la app en Rust y UnboundMesh abre las pantallas en Rust; las Java se retiraron (ver abajo) |
| 4. Dibujante propio | Pendiente |
| 5. Servicios de sistema | Pendiente |

### `unbound-ui-layout`

Porta la medida y colocación de Compose `foundation-layout` 1.13.1 (más
`Scroll.kt` de `foundation` y las piezas de `ui`, `ui-unit` y `ui-util`; lista
completa en `rust/ui/layout/NOTICE`).

- **3.225 casos** (1.225 escritos a mano en 16 categorías y 2.000 árboles
  aleatorios), generados por un oráculo que ejecuta Compose real (Compose
  Multiplatform 1.13.0 en la JVM): **0 diferencias** de posición o tamaño.
  130 de ellos son casos en los que Compose lanza una excepción y el motor
  devuelve el error equivalente. Densidades de 1,0 a 3,5, RTL, restricciones
  infinitas, intrínsecos, proporciones, líneas base y desplazamiento.
- **177 pruebas portadas** de androidx (`RowColumnTest`, `BoxTest`,
  `PaddingTest`, `SizeTest`, `SpacerTest`, `IntrinsicTest`,
  `AspectRatioTest`, `OffsetTest`).
- Coste en release (1080×2400 a 2,625): unos 190 ns por nodo; 1.000 nodos en
  0,2 ms de mediana.
- Regenerar el corpus: `rust/ui/layout/oracle/regenerate.sh` (unos 4 min).
- Listas perezosas: `LazyListState` y la medida de `LazyList` de
  `foundation` 1.13 (`lazy.rs`), con su oráculo propio
  (`oracle/corpus/lazy.py`, `LazyOracle.kt`).
- Botones de diálogo: `AlertDialogFlowRow` de Material 3 1.4.0 (separación
  de 8 dp en la línea y 12 dp entre líneas, cada línea alineada al final y la
  primera abajo), comparado con una copia literal del código de material3 en
  el oráculo (`M3AlertDialogFlowRow.kt`): 42 casos, también intrínsecos y
  desbordes.
- Falta: `FlowRow`/`FlowColumn` generales, rejillas, recolocación
  incremental y caché de intrínsecos.

### Núcleo `unbound-ui` y anfitrión Android

- Árbol retenido con claves, identificadores generacionales, reconciliación
  por subárbol con rechazo atómico de claves duplicadas, lotes de parches
  binarios (`UBP1`, con archivo de referencia que leen Rust y Java), efectos
  cancelables y suscripciones a fuentes de la plataforma.
- Entorno y aspecto por app: carpeta de datos, idioma, tema y escala del
  sistema llegan a la app (`Env`); la app declara tema, escala de texto y
  dirección (`App::appearance`) y el anfitrión rehace el tema. Escritura
  atómica con `storage::AtomicFile`, port de `android.util.AtomicFile` con
  los 49 casos de `AtomicFileTest`.
- Opciones de selección única (`Radio`) y grupos (`selectable_group`, como
  `Modifier.selectableGroup()`): el anfitrión publica `CollectionInfo` y
  `CollectionItemInfo` con el algoritmo de `CollectionInfo.kt` de Compose.
- Fuentes de la plataforma abiertas solo con la actividad iniciada, como
  `repeatOnLifecycle(STARTED)`.
- Órdenes de una sola vez (`Ctx::call`, orden 6 de `UBC1`): la app pide algo
  a la plataforma (cambiar el modo del túnel, copiar, mostrar un `Toast`) y
  recibe una respuesta, como mucho una. El anfitrión la ejecuta en el mismo
  turno que el evento que la pidió, así una confirmación no se pierde si la
  actividad se recrea justo después; las respuestas tardías, repetidas o
  desconocidas se descartan y se cuentan. Las órdenes son interfaces Java sin
  lógica (`PlatformAction`): las genéricas en `BuiltinActions` y las de cada
  app en su actividad (`TunnelActions` en `apps/ui-settings`).
- Imágenes (`Ui::image`): la app nombra la imagen con una clave
  (`app:paquete/clase#serie`) y el anfitrión la carga fuera del hilo de
  interfaz con la fuente de esa clave (`ImageSource`), con una caché LRU de
  256 entradas. La medida es la de `Image` de Compose con `ContentScale.Fit`
  (`PainterNode.modifyConstraints` de ui 1.13.0, portada en `ImageMeasure`).
  Sin descripción, decorativa para TalkBack, como `contentDescription = null`.
- Pulsación larga con etiqueta (`on_long_click`, `long_click_label`), como
  `combinedClickable(onLongClickLabel)`: el anfitrión publica
  `ACTION_LONG_CLICK` con esa etiqueta y la vista da la vibración.
- «Atrás» de la app (`App::back`, orden 7 de `UBC1`), como `BackHandler`: el
  anfitrión registra un `OnBackInvokedCallback` (Android 13+) solo mientras
  la app lo atiende, así que sin nada que atender el sistema hace lo suyo y
  la animación predictiva se conserva.
- Desplazamiento pedido por la app (`Ctx::scroll_to_item`, como
  `LazyListState.scrollToItem`) y nueva colocación (orden 8).
- Intents nuevos de la actividad (`platform::NEW_INTENT`, como
  `addOnNewIntentListener`), con `alreadyOnTop` calculado como
  `Launcher.onNewIntent`, y la orden `unbound.focus.clear` (quitar el foco y
  el teclado, como `FocusManager.clearFocus` + `hide()`).
- Selector de documentos (`platform::OPEN_DOCUMENT` y la fuente
  `platform::DOCUMENT`), como `rememberLauncherForActivityResult(OpenDocument())`.
  El anfitrión (`Documents.java`) lee el documento elegido fuera del hilo de
  interfaz, como mucho hasta el límite que pide la app. El resultado no es la
  respuesta de la orden: llega por la fuente, porque con el selector delante
  la actividad puede recrearse y el proceso morir. Como `ActivityResultRegistry`:
  - la petición en curso va al estado guardado de la actividad;
  - el resultado espera en un buzón del proceso hasta que la app se suscribe;
  - un código de petición sin petición pendiente se ignora.
- Diálogos (`Ui::dialog`, como `Dialog` de Compose, y `Ui::alert_dialog`,
  como `AlertDialog` de Material 3 1.4.0 con `TextButton`): el contenido va
  en su propia ventana y su propia pasada de colocación, con la estructura de
  Material (`sizeIn(280..560 dp)`, superficie `surfaceContainerHigh` con
  esquinas de 28 dp, relleno de 24 dp, título `headlineSmall`, texto
  `bodyMedium` con `weight(1, fill = false)` y botones al final). La ventana
  porta `DialogWrapper` y `DialogLayout`: tema translúcido sin título,
  `WRAP_CONTENT` centrado, atrás y Esc piden cerrar, un toque fuera del
  contenido al levantar el dedo pide cerrar, `cancel()` no cierra nada por
  sí solo y el título del panel es la cadena `m3c_dialog` de material3 en sus
  86 idiomas. Los eventos de la propia ventana no llevan el texto del
  contenido, como en Compose: TalkBack anuncia el panel, no lee el diálogo
  entero al abrirse.
- Listas perezosas (`Ui::lazy_column`, como `LazyColumn` con `key`): la app
  solo compone las filas de la ventana que pide la medida. Si a la medida le
  faltan filas, el anfitrión las compone y repite (la subcomposición de
  `LazyLayout`, como mucho 8 vueltas); tras colocar, se descartan las que
  salieron de la vista. La posición se guarda por clave, índice y
  desplazamiento (`LazyListState.Saver`), así que sobrevive a la rotación y a
  la muerte del proceso, y una fila insertada encima no mueve lo que se ve.
- Gestos de desplazamiento portados de Compose 1.13 y comprobados bit a bit
  contra androidx: pendiente táctil y arrastre de `DragGestureNode`, medidor
  de velocidad `Lsq2VelocityTracker` (`VelocityTracker1D`), curva de
  lanzamiento `SplineBasedFloatDecayAnimationSpec` con `FlingCalculator`, y el
  bucle de `DefaultFlingBehavior` (un `scrollBy` por fotograma; se para si
  quedan más de 0,5 px sin consumir). Accesibilidad: `ACTION_SCROLL_FORWARD`
  y `BACKWARD` desplazan una página como `performActionHelper`, con
  `CollectionInfo` de la lista. Valores de referencia en
  `apps/uihost/src/test/resources/*-golden.txt`, generados con
  `tests/reference/tools/scroll-golden.sh`.
- Permisos en tiempo de ejecución (`platform::request_permissions` y la
  fuente `PERMISSION_RESULT`), como
  `rememberLauncherForActivityResult(RequestMultiplePermissions())`: si ya
  están concedidos responde sin preguntar; si no, el sistema pregunta y el
  resultado llega por la fuente, también tras recrear la actividad.
- Abrir otra pantalla y recibir su resultado (`platform::launch` y la fuente
  `ACTIVITY_RESULT`), como
  `rememberLauncherForActivityResult(StartActivityForResult())`. La app no
  construye el `Intent`: elige por nombre uno de los que declara su actividad
  (`UnboundActivity.launchers()`), así la biblioteca nativa no puede abrir
  cualquier pantalla. La petición sobrevive a la recreación y a la muerte del
  proceso, y el resultado espera en un buzón a la primera suscripción.
- Textos de Android que dependen del sistema (`platform::formats`): la hora
  con `DateFormat.getTimeFormat` y los tamaños con
  `Formatter.formatShortFileSize`. Se vuelven a emitir al cambiar la hora, la
  zona, el idioma o el formato de 12/24 h. La app no muestra una línea hasta
  tener todos sus textos, así que nunca se ve a medias.
- Imágenes de un bit (`platform::mono_image`, clave `mono:`) para códigos QR:
  el anfitrión las dibuja con un número entero de píxeles por módulo y
  centradas, como `QRCodeWriter.renderResult` de ZXing.
- Texto monoespaciado (`monospace()`, como `FontFamily.Monospace`), leer el
  portapapeles (`unbound.clipboard.read`), contenido propio en el diálogo
  (`AlertDialog::content`, el `text` de Compose con cualquier contenido), el
  tipo de documento en el selector (`open_document_of`) y el nivel de API en
  `Env::sdk_int`.
- El anfitrión (`apps/uihost`) mide cada hoja como `AndroidViewHolder` de
  Compose, coloca con `unbound-ui-layout`, aplica los márgenes de sistema como
  `safeDrawingPadding`, publica las etiquetas de prueba como
  `testTagsAsResourceId` y dibuja el texto con el interlineado de Compose
  (`LineHeightStyleSpan` de ui-text 1.13.0, el `DefaultLineHeightStyle` de
  Material 3): una línea mide lo mismo que en Compose.

### Orden y búsqueda de Launcher3 (`rust/apps/launcher/src/l3`)

Port a Rust de `StringMatcherUtility` (cortes de palabra y prefijo con
intercalación primaria; subcadena si la consulta lleva caracteres Han),
`LabelComparator`, `AppInfoComparator` y `getTitleMatchResult` con
`isSearchableApp` (como mucho 5 resultados), sobre UTF-16 como `String` de
Java. Intercalación, categorías y minúsculas con ICU4X (datos compilados de
CLDR 49 y Unicode 18). Lo que Android hace distinto de ICU también está
portado:
- el intercalador por defecto no normaliza en la mayoría de idiomas;
- la reordenación del japonés que AOSP cambia en `ja.txt` (kana, Han y
  después latín);
- `String.toLowerCase(Locale)` de libcore, con la sigma final;
- `Utilities.trim` de los títulos.

`tests/reference/launcher-oracle/run.py` ejecuta el Java original de
Launcher3 en el emulador con `app_process` y compara con el port en 8
idiomas (en-US, es-ES, tr-TR, de-DE, lt-LT, zh-CN, ja-JP, ar), con 2.200
nombres y 2.200 consultas generados (2.662 apps):
- 4,84 millones de coincidencias por idioma;
- 2,4 millones de comparaciones de nombres y 7 millones de apps;
- orden completo y búsqueda.

**0 diferencias sin explicar.** Las explicadas son de datos, no de lógica:
- puntos de código que el ICU 75 del dispositivo (Unicode 15.1) aún no
  asigna;
- el orden de los ideogramas Han (raíz «unihan» en Android, «implicithan» en
  ICU4X);
- la tabla de escritura Han de libcore.

En la búsqueda: 3 de 2.200 consultas por idioma, todas con esos puntos de
código. Resumen en `tests/reference/launcher-oracle/results/summary.json`.
La biblioteca del lanzador pesa 2,3 MB con los datos de intercalación de
todos los idiomas.

### Resultados en el emulador (Pixel 7, API 35, arm64)

Variantes: **A** referencia oficial en Jetpack Compose + Material 3
(`tests/reference`), **A'** la pantalla Java a la que sustituye B, mientras
existió (Ajustes y malla hasta el 2026-12-15), **B** `unbound-ui` en Rust.
Informes completos en `tests/ui/results/`.

| Prueba | Resultado |
|---|---|
| UI-1 (`tests/ui/e2e.py`): tocar, activar por accesibilidad, rotar, recomponer sin cambios sin dibujar, matar el proceso y restaurar, reiniciar | **40/40**, 0 diferencias de comportamiento A/B; geometría idéntica en títulos y valor, botones a ≤ 0,4 dp |
| APP-1 (`tests/ui/e2e_status.py`) contra el túnel real | **34/34**: mismos textos que A' campo a campo; semántica y anchos de texto iguales a A; tras `SIGKILL` del túnel, pérdida registrada y reconexión con época nueva; con el servicio inhabilitado queda «Sin verificar» sin cifras; rotación, muerte del proceso y vuelta desde segundo plano; con un lector de pantalla activo, A, A' y B anuncian la misma secuencia («Sin verificar», «Bloqueado») |
| APP-2 (`tests/ui/e2e.py --app appearance`): tema, tamaño e idioma; toque físico y activación por accesibilidad; árabe de derecha a izquierda; rotación, muerte del proceso y cierre forzado | Comprobaciones de cada variante en verde, **0 diferencias A/B** de comportamiento y **0 de geometría** (> 2 dp) en las siete instantáneas, también en árabe con texto «Muy grande» |
| APP-3 (`tests/ui/e2e.py --app peers`): lista de 10 000 pares; arrastre lento, accesibilidad adelante y atrás, mensaje y par nuevo insertados arriba, fila leída al tocarla, rotación, muerte del proceso, lanzamientos y cierre forzado | **34/34 en cada variante, 0 diferencias A/B de comportamiento.** El arrastre desplaza exactamente lo arrastrado menos la pendiente táctil (979 px), una página de accesibilidad son los 2.033 px visibles, y la primera fila y su desplazamiento coinciden al píxel tras rotar y tras matar el proceso. Con el foco de accesibilidad en una fila (lector con exploración táctil), un mensaje que la inserta otra por encima no le quita el foco (R-01). Lanzamientos con `input swipe`: medianas de 4.771 px (A) y 4.728 px (B), un 0,9 % de diferencia, dentro de la variación del propio A |
| APP-4 (`tests/ui/e2e.py --app chat`): campo de texto controlado como `BasicTextField(String)` con el aspecto de `OutlinedTextField`, con el teclado de pruebas (`tests/reference/uiime`); composición, acentos, emoji con ZWJ, borrado por puntos de código, árabe, selección y reemplazo, Intro, tecla Enviar del teclado, botón y `ACTION_CLICK`, `ACTION_SET_TEXT` y `ACTION_IME_ENTER`, recibos duplicados y desordenados, rotación, muerte del proceso con recibos pendientes y cierre forzado | **86/86 (43 por variante), 0 diferencias A/B de comportamiento y 0 de geometría** (> 2 dp) en 19 instantáneas, y el mismo estado del editor visto por el teclado en los 27 pasos: texto, selección, composición, `inputType` (`0x2c001`: texto, varias líneas, mayúscula al empezar frase, autocorrección) e `imeOptions` (`0x2000004`: Enviar, sin pantalla completa), sin pista en `EditorInfo` y un reinicio del teclado al vaciar el campo tras enviar. Única diferencia aceptada y anotada: la tecla Borrar tras un emoji de familia (ver abajo) |
| APP-5 (`tests/ui/e2e_launcher.py`) como lanzador del sistema (rol HOME), con la app de 319 etiquetas difíciles (`tests/reference/launcher-corpus`: mayúsculas internas, siglas, cifras, signos, acentos compuestos y descompuestos, ñ, ß, i turca, sigma final, griego, cirílico, árabe, hebreo, CJK y emoji) y las apps del emulador: lista entera, 67 búsquedas, tecla Buscar, atrás, Inicio, favoritas por accesibilidad y por toque largo, muerte del proceso, desinstalar y reinstalar, rotación, iconos y dos caídas seguidas | **58/58, 0 diferencias A/B de comportamiento y 0 de geometría** (> 2 dp). La lista son exactamente las 349 actividades de `cmd package query-activities … LAUNCHER`, en el **mismo orden que Launcher3** (A usa sus clases sin cambios); **67/67 búsquedas iguales**, como mucho 5 resultados y el texto de «sin resultados» de Launcher3. Buscar abre el primer resultado; atrás con búsqueda la vacía y sin ella no cierra nada; Inicio vacía, quita el foco y el teclado y vuelve arriba; las favoritas sobreviven a la muerte del proceso y una desinstalada se oculta y vuelve al reinstalar, sin reiniciar el lanzador. **Alternativa si falla**: tras dos caídas seguidas Android deja de abrir el lanzador con Inicio (`AppErrors` borra su actividad preferida; el rol no cambia) y muestra «Select a Home app» con los demás. Diferencia esperada: el campo de B anuncia un máximo de 5000 caracteres, el límite de todo `EditText` de una línea (`TextView`, b/145128646), que también tiene el buscador de Launcher3; Compose no limita |
| APP-6 (`tests/ui/e2e_mode.py`) contra el túnel real: opciones de modo, clave del equipo y botón de ajustes VPN; diálogo de confirmación en su ventana; cerrar con «Cancelar», atrás y un toque fuera; rotación y muerte del proceso con el diálogo abierto; confirmar sin consentimiento (se abre la petición del sistema), con consentimiento, con dos toques seguidos y hacia VPN sin configurar; copiar la clave | **B pasa todas sus comprobaciones**: pantalla y diálogo con la semántica de A y **0 diferencias de geometría** (> 2 dp), ventana del diálogo con los límites de la de Compose, el mismo título de panel y los mismos anuncios del lector; exactamente **un `setMode` por confirmación** (contado en el registro de auditoría del túnel, con el uid de la app) y ninguno al cerrar; los mismos avisos que A'. **84/84** con las tres variantes, también con la pantalla desplazada hasta el final (botón de importar y clave del equipo). El orden del aviso de panel frente a los de la ventana cambia de una ejecución a otra en A y en B, así que se comparan los anuncios sin su orden |
| APP-6, importar un paquete firmado (`tests/ui/e2e_import.py`) contra el túnel real y el selector del sistema (DocumentsUI): paquete válido, firma alterada, vencido, un texto, 64 KiB justos y 64 KiB + 1; cerrar el selector; rotar, matar el proceso y inhabilitar el túnel con el selector delante | **112/112 con las tres variantes**: botón con la semántica de A y 0 diferencias de geometría (> 2 dp); en cada caso el aviso de A' y exactamente las llamadas `importConfig` esperadas (registro de auditoría del túnel, con el uid y los bytes): una por documento leído, ninguna por encima de 64 KiB ni al cerrar. Tras rotar y tras la muerte del proceso (proceso nuevo comprobado), el documento se importa una vez; sin túnel, «El servicio de túnel no está disponible.» sin llamadas. De volver a la pantalla al aviso: entre 20 y 70 ms de mediana en las tres variantes, sin diferencia estable entre ellas en tres tandas |
| APP-7 (`tests/ui/e2e_mesh.py`) contra el servicio de malla real y un segundo nodo en el Mac (`lab_peer`, unidos por `mesh_linksim.py`), con identidad nueva en cada variante: textos y semántica de la pantalla principal; copiar y pegar la propia tarjeta; el QR en pantalla leído con ZXing (recortado al código, como lo encuadra una cámara); añadir al vecino pegando su tarjeta; conversación (enviar, «Entregado», respuesta, caducidad, mensaje demasiado largo); otra tarjeta con el mismo nombre y otras claves; aceptar claves nuevas; reenviar, visibilidad y borrar la cola; revocar con pulsación larga; añadir leyendo el QR de una imagen con el selector del sistema, una imagen sin QR y una foto de la tarjeta (girada 17°, en JPEG, sobre fondo gris); rotación con borrador y con el diálogo abierto | **147/147 con las tres variantes, 0 diferencias de geometría** (> 2 dp) con A en la pantalla principal. El QR de las tres se lee y es exactamente la tarjeta; en B la imagen la lee el lector en Rust (`unbound-qr`) y da los mismos avisos que ZXing en A y A', foto incluida; el vecino recibe el mismo texto y la fila pasa a «Entregado» en las tres; los mismos avisos, diálogos y filas que A' y A. Diferencias conocidas con A', anotadas abajo |
| APP-8 (`tests/ui/e2e_setup.py`) contra el túnel y el servicio de malla reales, con el asistente sin hacer en cada variante: textos, opción marcada, semántica y geometría del asistente; la elección tras rotar ida y vuelta; dos toques en «Continuar» con el túnel sin permiso VPN (`appops`): cuántos consentimientos del sistema se abren; rechazarlo; aceptarlo (un `setMode` del modo elegido con el uid de la variante, registro del túnel); reabrir sin asistente; resumen de la malla y abrir la app de mensajes | **64/64 con las tres variantes, 0 diferencias de geometría** (> 2 dp) con A. Los mismos textos, avisos y resumen de malla que A' (el mismo servicio). Encontró que A' abría dos consentimientos con dos toques (corregido) |
| Ensayo de red con captura cambiando el modo desde B (`UI=rust tests/lab/trial-protected.sh`): bloqueo, NET-01, Tor hasta `READY_TOR`, sonda por Tor y vuelta al bloqueo | **PASS, 0 fugas en 16.511 paquetes**; cada cambio, un `setMode` aceptado pedido por B; con los puentes inalcanzables de NET-05 aún configurados, 0 fugas en 1.021 paquetes |
| Textos de estado | 228 casos generados por `TunnelStatus.java` e idénticos en Rust (`rust/apps/settings/tests/golden/status-text.tsv`) |
| Formato `unbound.tunnel.status` | Bytes del codificador Java decodificados en Rust campo a campo (`status-payload-v1.hex`) |

### Defectos encontrados al comparar con los originales

Cada uno tiene ahora una prueba que lo detecta.

| Defecto | Dónde | Corrección |
|---|---|---|
| Un texto conservaba el ancho del texto anterior (un texto más largo se habría recortado) | anfitrión | Los parámetros de la hoja guardan el tamaño asignado, así que `TextView.setText` no pide medir si el alto no cambia; se pide al cambiar texto, estilo o líneas |
| Una pantalla vuelta del segundo plano seguía «Sin verificar» aunque el servicio hubiera vuelto | pantalla Java, referencia y anfitrión | Vinculación solo con la pantalla iniciada (`onStart`/`onStop`, `LifecycleStartEffect`, fuentes con `repeatOnLifecycle(STARTED)`) |
| La pantalla Java mantenía el último estado tras morir el túnel | pantalla Java | Épocas por vinculación, `linkToDeath`, revinculación tras `onBindingDied` |
| Lectura del archivo de preferencias durante una escritura (borra el `.new` a medias, como en AOSP) | APP-2 | Un cerrojo de proceso para leer y escribir |
| La prueba de lector de pantalla no veía los eventos de Compose | banco de pruebas | Compose solo los emite con un servicio de accesibilidad activo; lector de pruebas en su propio APK y `FLAG_DONT_SUPPRESS_ACCESSIBILITY_SERVICES` |
| La comparación de papeles marcaba los botones de Compose como grupos | banco de pruebas | Compose pone el papel en un nodo hijo «falso» (`emitFakeNodes`); se lee como TalkBack |
| La escala de texto de la app se aplicaba lineal (24 sp ×1,3 = 31,2 dp; Compose da 26,4 dp) | anfitrión | Port de `FontScaleConverterFactory` de androidx, comprobado bit a bit contra el original en 340 valores; interlineado con la regla de `resolveLineHeightInPx` |
| El texto árabe quedaba recortado al interlineado (Compose lo deja crecer) | anfitrión | Port de los rellenos de `TextLayout` (`getLineHeightPaddings`, `getVerticalPaddings`) dentro del `LineHeightStyleSpan` |
| Los grupos de opciones se anunciaban como selección única; Compose dice «ninguna» | anfitrión | `SELECTION_MODE_NONE`, como `CollectionInfo.kt` |
| La opción ya elegida se ofrecía para pulsar | anfitrión | Como Compose: una opción o pestaña seleccionada no es pulsable ni tiene `ACTION_CLICK` |
| La comparación contaba nodos fuera de la ventana que Compose no publica | banco de pruebas | Solo nodos visibles, los que recorre TalkBack |
| Con fuente grande, los botones medían 8 dp más que en Compose (51,4 frente a 48 dp a 1,3; 61,7 frente a 53,3 a 2,0) | anfitrión | El fondo del botón dejaba un margen fijo de 4 dp arriba y abajo. Ahora es como `minimumInteractiveComponentSize`: el contenedor mide lo que pide el contenido (al menos 40 dp) y queda centrado en un área táctil de al menos 48 dp, con el relleno de `ButtonDefaults.ContentPadding` (8 dp vertical) |
| Con fuente grande, el texto con espaciado entre letras quedaba 3 dp más estrecho (`bodyLarge` a 2,0) | anfitrión | Compose divide `letterSpacing.toPx()` entre el tamaño del texto, y `toPx()` pasa por la misma escala no lineal: a 2,0 son 1 dp entre 28 dp, no 0,5 entre 16 |
| La prueba de pantalla medía las APK que hubiera en el emulador | prueba | `e2e_display.py` instala antes las APK que compara |
| La lista de pares arrancaba vacía | APP-3 | `PeerList` derivaba `Default` (lista sin pares); ahora es la lista inicial de 10 000, con prueba |
| El mismo evento táctil podía llegar dos veces al detector de arrastre si ningún hijo tomaba el toque | anfitrión | Android lo pasa por `onInterceptTouchEvent` y luego por `onTouchEvent`; se descarta el repetido |
| Tras desplazar, las filas quedaban colocadas con tamaño 0 y la lista se veía vacía | motor de colocación | El desplazamiento de `LazyListState` puede mover lo ya medido sin volver a medirlo (como Compose), pero aquí cada subárbol se mide en la pasada que lo coloca: ahora se miden de nuevo las filas visibles, que es reutilizar sus `Placeable`. Prueba con un lanzamiento simulado fotograma a fotograma |
| Un lote de descartes de la lista podía aplicarse después de otro posterior y reordenarla con hijos ajenos | anfitrión | El lote se lee de Rust después de la pasada, no antes de encolarlo: todos se aplican en el orden en que se produjeron |
| El foco de accesibilidad no se podía poner en ninguna variante | banco de pruebas | Las vistas y Compose solo lo aceptan con la exploración táctil activa; el lector de pruebas tiene un segundo servicio que la pide, como TalkBack |
| El teclado de pruebas tapaba la pantalla entera: una `View` sin más se mide `AT_MOST` a todo el alto | banco de pruebas | Alto fijo de 260 dp, como un teclado real |
| Con el teclado abierto, la referencia de Compose perdía el título: sin modo declarado, el sistema desplazaba la ventana (`adjustPan`) y además `safeDrawingPadding` restaba el teclado | referencia y anfitrión | `adjustResize`, como pide la guía de Compose para `imePadding`; el anfitrión lo fija cuando el manifiesto no declara otro |
| El campo no crecía al pasar a dos líneas hasta recolocar la pantalla | anfitrión | El texto lo cambia el teclado sin pasar por el anfitrión y `TextView` no pide nueva medida con tamaño fijo: `View.measure` devolvía la medida en caché. Se fuerza la medida del campo |
| Intro en un campo de varias líneas enviaba el mensaje | anfitrión | `TextView` llama al oyente de acciones con `IME_NULL` también para Intro; como `KeyCommand.NEW_LINE` de Compose, solo es acción en una línea y en varias es salto de línea |
| Al ganar el foco, el cursor saltaba al final | anfitrión | `ArrowKeyMovementMethod.onTakeFocus` lo mueve; `BasicTextField` conserva la selección de su `TextFieldValue` (0 al recrear). Se mantiene la selección |
| `ACTION_IME_ENTER` solo existía con el foco, y la accesibilidad publicaba varias líneas y tipo de entrada | anfitrión | Como Compose: la acción siempre que el campo está habilitado, por el mismo camino que la tecla del teclado, y sin `isMultiLine` ni `inputType` en el nodo |
| Al abrirse el diálogo, la ventana enviaba en su evento el texto de todas sus vistas y TalkBack lo habría leído entero como título; Compose solo anuncia el panel | anfitrión | `UnboundDialog.dispatchPopulateAccessibilityEvent` rellena el evento como `Dialog` pero sin el texto del contenido, igual que una `AndroidComposeView` |
| Los botones del diálogo con desborde medían en el oráculo menos de lo que mide Compose: la caja de prueba ocultaba el desborde del hijo | banco de pruebas | El `modifier` va directamente al `Layout` de la copia de `AlertDialogFlowRow` |
| Las etiquetas de prueba no se veían dentro del diálogo de Compose: es otra composición y `testTagsAsResourceId` no pasa a su ventana | referencia | La propiedad se pone también en el `modifier` del `AlertDialog` |
| La prueba tocaba «fuera» del diálogo en la barra de estado (otra ventana) o en el margen transparente de la ventana de `AlertDialog`, que cuenta como dentro | banco de pruebas | El punto se calcula fuera de los límites de la ventana del diálogo |
| La petición de consentimiento VPN del sistema no se cierra con atrás y se apilaba entre ejecuciones | banco de pruebas | Se rechaza con su botón «Cancelar» |
| Una pantalla suscrita con el servicio de túnel parado no se enteraba de nada al arrancarlo: la lista de suscriptores era del servicio y la suscripción se perdía. La pantalla Java lo tapaba volviendo a leer tras cada cambio | túnel | Lista de suscriptores del proceso (`StatusListeners`), que sobrevive a parar y arrancar el servicio; al pararse se avisa del estado «detenido» |
| Con dos toques seguidos sobre «Cambiar», la pantalla Java y la referencia en Compose cambiaban el modo dos veces: el diálogo aún no se había cerrado al llegar el segundo toque (`AlertDialog` se cierra en un mensaje posterior al clic; el `onClick` de Compose usaba el modo capturado al componer) | pantalla Java y referencia | Java: una bandera por diálogo; Compose: se lee el estado al pulsar (`pending?.let`). B ya lo hacía (`pending.take()`) y la prueba lo exige a las tres variantes |
| En la pantalla Java, el primer toque sobre la clave del equipo no la copiaba: el texto era seleccionable y ese toque solo le daba el foco | pantalla Java | Sin `textIsSelectable`: un toque copia, como en A y B |
| La prueba tocaba una opción con coordenadas viejas cuando la pantalla Java se recolocaba tras un cambio de estado, y caía en otra | banco de pruebas | Se toca cuando el nodo deja de moverse y se comprueba que el diálogo pregunta por ese modo |
| La barra del portapapeles de Android 13+ se quedaba con el toque de la variante siguiente | banco de pruebas | Espera a que desaparezca entre variantes |
| Cada vista con onda (`RippleDrawable`) se redibujaba unos fotogramas cuando su ventana ganaba o perdía el foco. Desde Android 12, cada cambio de estado arranca una animación de fondo de 80 ms hacia la opacidad 0 aunque ya esté en 0. Al abrir el diálogo de modo, su ventana dibujaba 11 fotogramas, frente a 2 en Compose; al cerrarlo, la pantalla dibujaba 8, frente a 0. Se vio con `atrace`: cuatro dibujos de iconos de opción por fotograma tras `MSG_WINDOW_FOCUS_CHANGED` | anfitrión | `StableRipple` ignora `state_window_focused`, como `RippleHostView` de Compose, que no deja a la vista pasarle su estado. Ahora: de 3 a 6 al abrir y 2 al cerrar. Queda un fotograma de la pantalla al recuperar el foco, que Compose no dibuja |
| Con el selector de documentos delante, si el sistema mataba el proceso, la pantalla Java decía «Archivo no válido.» con un paquete bueno y no lo importaba: el resultado llega antes de que conecte el servicio. Sin túnel decía lo mismo en vez de «El servicio de túnel no está disponible.» (comprobado en el emulador con la versión anterior) | pantalla Java | El paquete leído espera a la conexión, como mucho 10 s; sin vinculación, el aviso de servicio ausente |
| Al vaciar la búsqueda, la lista se quedaba en la fila del primer resultado en vez de volver arriba, en A y en B: `LazyColumn` busca por clave la fila que estaba arriba | APP-5 y su referencia | Claves propias para los resultados (Launcher3 los muestra en otra lista) |
| Los iconos adaptativos traen dos capas de 108 dp: con 256 en la caché, el lanzador en Rust llegaba a 106 MB de montón nativo, frente a 62 MB en Compose, que descarta las cargas de filas ya salidas | APP-5 | Cada icono se dibuja una vez en un mapa de bits de 48 dp, como `BaseIconFactory` de Launcher3: 32 MB |
| Sin recortar los títulos, «␠Espacio» se ordenaba entre los signos | APP-5 y su referencia | `Utilities.trim` de Launcher3 (`IconCache.applyCacheEntry`), portado y con pruebas |
| Una acción de accesibilidad con texto vacío no llegaba al driver: `-e b64` sin valor se comía el argumento siguiente | banco de pruebas | El texto vacío no se pasa; el driver lo toma por omisión |
| Al enviar con un vecino al alcance, la conversación Java se cerraba con `NetworkOnMainThreadException`: llama a `sendLocal` en el hilo principal y el nodo entrega la trama en el acto. El adaptador de laboratorio escribía en el socket desde quien enviaba; BLE en cambio encola | adaptador de laboratorio de `apps/mesh` | Las tramas se encolan y se escriben en un hilo propio, en orden, como `BleTransport`. B no lo sufría: su puente llama al servicio fuera del hilo principal |
| La prueba leía el QR del diálogo en la captura de la pantalla entera: con algunas tarjetas el texto de alrededor despistaba al detector y la de A fallaba (ZXing y el lector en Rust fallan igual con esa captura, y los dos la leen recortada) | `tests/ui/e2e_mesh.py` | Se recorta la captura al recuadro del QR, como lo encuadra una cámara |
| Ningún lanzador (B ni la referencia A) anunciaba el perfil: una app de trabajo sonaba igual que la propia y, con el perfil en pausa, solo «desactivado». Launcher3 pone `contentDescription = getUserBadgedLabel(título, perfil)` (BaseIconCache) y, si está desactivada, `disabled_app_label` («Se inhabilitó …», BubbleTextView.applyLabel) | `rust/apps/launcher`, `tests/reference/launcher-compose` | Las dos lo hacen igual que Launcher3; R-04 lo comprueba con la etiqueta que da el sistema. Compose 1.13 publica la descripción de `Modifier.semantics` en un nodo interior con los límites de la fila, las vistas (Launcher3, B) en la propia fila; la prueba compara la descripción, no dónde queda |
| Si el proceso del túnel moría de golpe (SIGKILL, como hace el sistema sin memoria), Android 15 no volvía a arrancar el servicio de VPN pese a `START_STICKY`: el bloqueo seguía, pero el teléfono quedaba sin red hasta que algo lo arrancase. Es un fallo de AOSP: `Vpn.interfaceRemoved` desvincula el servicio con el proceso ya muerto y `ActiveServices` lo deja huérfano (`app=null`, nunca reprogramado) | `TunnelService` (NET-02, R-10) | `GuardService` en su propio proceso (`:guard`, unos 18 MB de PSS) vigila al túnel con `linkToDeath` y lo rearranca; si muere más de tres veces en un minuto, espera 30 s entre intentos con una alarma. `trial-kill.sh` lo comprueba con captura |
| Con la fecha del teléfono mal, Tor no arrancaba y la causa era `bootstrap-timeout`, que la persona no puede arreglar. Con el reloj atrasado Arti no lo puede saber (los certificados de los relés solo caducan); con el adelantado lo declara, pero el motor no lo preguntaba hasta agotar el plazo | motor (`tor`, NET-07) | Causa `tor-clock` con su texto en las tres implementaciones: suelo del reloj (`tor::clock`) para el atrasado y `BlockageKind::ClockSkewed` de Arti para el adelantado, cortando el arranque en cuanto Arti lo declara. `trial-clock.sh` lo comprueba con ±730 días |
| Las direcciones internas del túnel eran fijas (`10.111.0.53`, `fd75:6e62:6f75::53`, «nbou» en ASCII) y, al caer la VPN, el resolvedor del sistema les manda SYN de DNS sobre TLS por la red física: identificaban Unbound OS | `TunnelService`, `EngineConfig` (Java y Rust) | `TunAddresses`: al azar en cada proceso, solo en memoria (ULA de RFC 4193 y una `10.A.B.0/24`); la prueba diferencial Java↔Rust cubre direcciones al azar y nulas. Después, los SYN dejan de salir: el DNS privado queda desactivado por defecto (`PrivateDnsDefault`, `tests/lab/trial-privdns.sh`) |
| Las marcas de tiempo de `-tcpdump` del emulador van desplazadas por la zona horaria (21.600 s por delante en UTC-6), así que `leakcheck.py --since`, con la hora del Mac, no recortaba nada y analizaba la captura entera | banco de pruebas | `--since` en hora del Mac; el desfase se deduce de la captura (último paquete frente a la fecha del fichero, a cuartos de hora) y queda en la evidencia; `--clock-offset` para copias. Ningún ensayo anterior usaba `--since` |
| Como propietario del dispositivo (canal «aplicación complementaria») el túnel solo impone la VPN permanente en el usuario principal, porque Android la guarda por usuario y perfil, y no impedía crear otros: un usuario secundario creado después salía directo por la red física (control con captura: 14 fugas, la etiqueta de la sonda en DNS en claro a `10.0.2.3` y `8.8.8.8`) | `Lockdown` (NET-06) | Prohíbe además crear usuarios, perfiles de trabajo, perfiles clonados (Android 14+) y el espacio privado (Android 15+), cada restricción por separado para que una que falle no quite la VPN permanente. En la ROM cada usuario tiene su propia instancia del túnel. `trial-users.sh` lo comprueba con captura |
| Con la VPN en READY y el servidor bloqueado en un solo sentido (lo del teléfono no llega; lo que el servidor tenía en curso sí), el túnel seguía en READY_VPN («Protegido») 291 s sin que saliera nada: cada paquete recibido reinicia la señal de WireGuard «envié y no recibí» y la sesión solo caducaba al final (`wg-expired`) | motor (`vpn.rs`, NET-05) | Vigilancia en READY_VPN como la comprobación de conectividad de Mullvad sobre gotatun (`talpid-wireguard`): enviando sin recibir nada 5 s, o con tráfico y la última prueba de vida de hace más de 30 s, sonda DNS por el túnel cada 3 s; sin respuesta en 15 s, `wg-no-reply`. En el emulador sale a los 20,6 s; tres pruebas del motor (bloqueo en los dos sentidos, en uno solo y sin falsos positivos), que fallan sin el arreglo |
| Cuando el servidor VPN dejaba de responder (`wg-expired`) el aviso decía «La configuración VPN caducó. Importa una nueva.», que manda hacer algo que no lo arregla | textos de estado (motor, pantalla en Rust y Java) | «El servidor VPN dejó de responder; puede que la red lo bloquee. Se reintentará.», también para `wg-no-reply`; prueba de oro común regenerada |
| El receptor de arranque del túnel está exportado (lo exigen las difusiones del sistema) y atendía cualquier intent explícito: una app ajena podía hacerle imponer el bloqueo y arrancar el túnel cuando quisiera. No filtraba nada, pero era una entrada sin autenticar | `BootReceiver` de `apps/tunnel` (R-05) | Solo atiende sus tres acciones, difusiones protegidas que únicamente envía el sistema (como pide lint `UnsafeProtectedBroadcastReceiver`) |
| La pulsación larga para revocar un contacto fallaba a veces en la app Java: la pantalla vaciaba y rehacía la lista cada 2 s y, si coincidía, quitaba la fila bajo el dedo | `MeshActivity` de `apps/mesh` | La lista solo se rehace si cambia, como en A y B. La prueba lo daba por bueno porque tomaba como éxito la espera agotada (`poll` devuelve `False`, no `None`); corregido en cinco comprobaciones de `e2e_mesh.py` |
| Dos toques seguidos en «Continuar» del asistente Java abrían dos peticiones de consentimiento VPN; al rechazarlas avisaba dos veces | `SetupActivity` de `apps/settings` | Un toque mientras el consentimiento está abierto no hace nada, como en A y B |
| El asistente Java no guarda la opción elegida: si el proceso muere con el consentimiento delante, al volver pide Tor aunque se eligiera otra cosa | `SetupActivity` de `apps/settings` | Sin corregir en A' (se reproduce solo con el diálogo del sistema abierto y el proceso muerto). A y B guardan la elección (`rememberSaveable` y `App::save`); prueba unitaria `the_choice_survives_recreation_and_process_death` |
| La pantalla Java perdía al rotar la hora hasta la que el teléfono es visible y volvía a «Hacerme visible 10 minutos» | pantalla Java de la malla | La hora límite la guarda el servicio y la leen las tres variantes (`getStatusJson`, AIDL v2) |
| Cada orden nueva del driver de pruebas reinicia su proceso y cortaba la captura de eventos en curso | banco de pruebas | Las posiciones se calculan antes de capturar; durante la captura solo se toca la pantalla |

### Pantallas en Rust como únicas (2026-12-15)

Con APP-1, APP-6, APP-7 y APP-8 en verde frente a A y A', las pantallas en
Rust pasan a ser las de la ROM y las Java se borran:

- **UnboundSettings** es `apps/ui-settings` (biblioteca de `rust/apps/settings`)
  con el paquete de la app Java, `com.neomambi.unbound.settings`, su nombre e
  icono. La entrada del lanzador conserva el componente Java
  (`.MainActivity`, ahora `activity-alias` de la pantalla en Rust) y la acción
  `OPEN_SETTINGS` con la que la notificación del túnel abre Ajustes, en
  `singleTop` como antes. El asistente usa el mismo fichero (`ui.xml`,
  `setup_done`), así que quien ya lo hizo en la app Java no lo repite.
- **UnboundMesh** abre `MeshUiActivity` desde el lanzador (alias
  `.MeshActivity`) y desde su notificación. Se borran `MeshActivity`,
  `ConversationActivity`, `Qr` y sus recursos, y ZXing queda solo en las
  pruebas como referencia de `rust/qr`.
- **APK de la ROM**: `scripts/build-apks.sh` no compilaba el protocolo de
  malla en Rust ni las bibliotecas de las pantallas, y la malla habría usado
  el protocolo Java sin avisar. Ahora los compila
  (`rust/scripts/build-android.sh` copia `libunbound_mesh.so` en `apps/mesh`)
  y falla si a una APK le falta una biblioteca en alguna de las tres ABI.
- **Oráculo**: los textos de las apps Java quedan en
  `rust/apps/{settings,mesh}/tests/golden/java-strings.xml` y
  `tests/java_texts.rs` comprueba que cada uno sigue en el código de la app
  (falla si cambia un carácter). Las pruebas del emulador comparan con la
  referencia en Compose y con esos textos.

Resultados en el emulador `UnboundUi35` (pixel_7, API 35):

| Prueba | Resultado |
|---|---|
| Actualización desde las apps Java del commit 85fadd25 (`tests/ui/e2e_upgrade.py`) | **13/13**: entradas del lanzador idénticas antes y después; Ajustes abre en Rust sin asistente; `OPEN_SETTINGS` con Ajustes delante no apila otra pantalla; la malla muestra la misma huella y el contacto añadido con la app Java, y el servicio usa el protocolo en Rust |
| APP-1 (`e2e_status.py`) | **31/31** (las 3 comprobaciones de A' se retiran con ella) |
| APP-6 (`e2e_mode.py`, `e2e_import.py`) | **62/62** y **75/75** |
| APP-8 (`e2e_setup.py`) | **41/41** |
| APP-7 (`e2e_mesh.py`) | **90/90** |

Tamaños de las APK release de la ROM, con las tres ABI: UnboundSettings
2,5 MB (0,67 MB la Java; la biblioteca de Ajustes ocupa 0,88 MB en arm64) y
UnboundMesh 9,6 MB, de los que 8 MB son el `classes.dex` con el protocolo
Java de respaldo y BouncyCastle (sin R8). Memoria (informativa, una tanda):
asistente 17,4 MB en B frente a 18,9 MB en A; diálogo de modo abierto
20,9 MB frente a 22,2 MB; la malla con su servicio y las pantallas en un
solo proceso, 46,3 MB, frente a 49,4 MB entre el servicio (28,9 MB) y la
referencia en Compose (20,5 MB) en procesos separados.

### Reglas de los servicios del túnel en Rust (2026-12-15)

Las decisiones que quedaban en los servicios Android del túnel pasan a
`net/policy/src/service.rs` (sin dependencias ni `unsafe`) y se llaman por
`net/engine/src/jni_service.rs` desde `Core.rules()`. Los servicios Java solo
reúnen los datos de Android y aplican el resultado:

| Regla | Antes en | Qué decide |
|---|---|---|
| Quién puede llamar al servicio de control | `ControlService` | Mismo usuario (uid / 100000) y, si lo es, misma firma |
| Nonce del cambio de modo | `ControlService` | Nunca 0, caduca a los 120 s, sirve una sola vez y cualquier intento lo borra |
| Cambio de modo | `ControlService` | Orden: nonce, modo válido, consentimiento VPN, configuración, aplicar |
| Resultado de importar un paquete | `ControlService` | Firma incorrecta, caducado o inválido |
| Rearranque tras una muerte | `GuardService` | 3 rearranques en 60 s y después esperas de 30 s |
| Direcciones internas del túnel | `TunnelService` | ULA y 10/8 al azar en cada arranque |
| Restricciones del propietario del dispositivo | `Lockdown` | VPN, anclaje y usuarios; clonados desde Android 14 y espacio privado desde 15 |
| Perfil de poca memoria | `DeviceProfile` | Perfil `lite`, `isLowRamDevice` o ≤ 3 GiB |
| Arranque del sistema | `BootReceiver` | Solo las tres acciones protegidas |
| DNS privado por defecto | `PrivateDnsDefault` | `off`, sin tocar la elección del usuario |
| Clave de laboratorio | `TransportStore` | Solo en debug |

`core/ServiceRules.java` es el oráculo. `ServiceRulesTest` pasa los 24 casos
de las cuatro pruebas Java que sustituye (y los nuevos) a las dos
implementaciones: 48/48. `ServiceRulesDifferentialTest` compara las dos con
semilla: 50.000 llamantes, 2.000 secuencias de 20 operaciones del nonce,
30.000 cambios de modo, secuencias de muertes, 40.000 semillas de direcciones
y las reglas pequeñas con todas sus entradas. Con el nonce válido hasta su
caducidad incluida (`<=` en lugar de `<`) fallan 2 pruebas.

Ensayos con captura en `UnboundLab35_0` (API 35), con el registro «lógica de
control rust»:

| Ensayo | Resultado |
|---|---|
| NET-02 (`trial-kill.sh`) | **PASS**, 0 fugas en 9.716 paquetes. Tras `kill -9`, el vigía rearranca el túnel en 0 ms y vuelve a READY_TOR en 3,0 s; `force-stop` se rechaza y la VPN sigue siendo del túnel |
| NET-06 (`trial-users.sh`) | **PASS**, 0 fugas en 296 paquetes. Se rechazan el usuario secundario, el perfil de trabajo, el clonado y el espacio privado; el usuario principal tiene las cuatro restricciones |
| DNS privado (`trial-privdns.sh`) | **PASS**: 13 paquetes al puerto 853 sin el permiso y 0 con él, 0 otras fugas, la elección del usuario intacta |

En `UnboundUi35`, con el túnel nuevo: APP-1 31/31, APP-6 62/62 y 75/75, y en
`LOCAL_ONLY` la interfaz `tun0` recibe direcciones elegidas por Rust
(10.89.24.2/32 y fd25:e77a:85a7::2/128).

Las bibliotecas de armeabi-v7a y x86_64 se habían quedado con 19 funciones
de `NativeCore` mientras Java declaraba más: la app habría fallado al llamar
a una que faltaba. `net/scripts/build-android.sh` y `scripts/build-apks.sh`
exigen ahora en cada ABI exactamente una función por cada método nativo de
`NativeCore.java` (33), y `rust/scripts/build-android.sh` lo mismo para
`NativeMeshNode` (24) y `NativeMessageLog` (7).

### Historial de la malla en Rust (2026-12-15)

El historial de las conversaciones (`MessageLog`, un fichero JSON por
contacto) pasa a `rust/mesh/src/history.rs`, con `NativeMessageLog` en
`meshcore`. `MeshService` lo usa cuando el protocolo es el de Rust; los dos
leen y escriben los mismos ficheros, así que se puede volver a Java sin
perder nada. Reglas: sin duplicados por identificador, los últimos 500 por
contacto, nombres de fichero solo para identificadores hexadecimales,
escritura atómica y un fichero dañado se lee como vacío. El JSON sale con el
mismo escapado que `JSONStringer` de Android, carácter a carácter.

**Fallo de privacidad corregido en las dos.** Al revocar un contacto, el
historial borraba su fichero pero recordaba a quién pertenecían sus mensajes
enviados. Un acuse de entrega que llegaba después volvía a crear el fichero
del contacto revocado. Ahora revocar también olvida esos mensajes.

Pruebas: 8 en Rust y 4 en la JVM (`MessageHistoryDifferentialTest`): 60
secuencias de 120 operaciones al azar comparando el JSON de cada contacto y
los ficheros en disco, cada implementación leyendo lo que escribió la otra,
el límite de 500 y la revocación con acuses tardíos. Si se quita el olvido
al revocar en Rust, fallan 2.

En `UnboundUi35`: actualización desde las apps Java de 85fadd25
(`e2e_upgrade.py`) **17/17**: un mensaje enviado con la app Java sigue en el
servicio, que ya usa el historial en Rust, y aparece en la conversación en
Rust; APP-7 (`e2e_mesh.py`) **90/90**.

### Reglas del servicio de la malla en Rust (2026-12-15)

Las tres decisiones que quedaban en `MeshService` pasan a
`rust/mesh/src/service.rs`, en la misma biblioteca que el protocolo, con
`NativeServiceRules` en `meshcore`. El servicio las usa cuando el protocolo
es el de Rust y lo registra («reglas del servicio rust»):

| Regla | Qué decide |
|---|---|
| Quién llama | El propio proceso; si no, alguien del mismo usuario con la misma firma (§4), y la firma solo se consulta si hace falta |
| Argumentos de `sendLocal` | Contacto presente, cuerpo de 1 a 16.275 octetos y vida en (0, 24 h] |
| Batería | Porcentaje (`nivel * 100 / escala`, con el mismo desbordamiento de `int` que Java), y si carga o está llena; un aviso sin nivel se ignora |

`ServiceRules.java` es el oráculo. `ServiceRulesTest` (meshcore) pasa 7
grupos de casos a las dos implementaciones (14/14), incluidos los uids
negativos, la excepción del gestor de paquetes y el proveedor nulo;
`ServiceRulesDifferentialTest` compara 50.000 llamantes (también cuántas
veces se consulta la firma), 100.000 argumentos y 100.000 avisos de batería.
Con el límite del cuerpo en `<` en lugar de `<=` fallan 2.
`ServiceRulesConstantsTest` (app) comprueba que las constantes que copia
meshcore siguen iguales a las de `IUnboundMesh` y `BatteryManager`.

En `UnboundUi35`:

| Prueba | Resultado |
|---|---|
| Batería (`e2e_mesh_battery.py`) | **11/11**: reenvía al 80, 20 y 100 %, y al 5 % cargando o con la batería llena; no al 5, 19 y 1 % descargando ni enchufado sin cargar |
| R-05 (`e2e_r05.py`) | **24/24**. Con el binder de la malla filtrado, la app intrusa (otra clave) obtiene la versión, pero `getFingerprint` y `sendLocal` lanzan SecurityException. El driver (misma firma, otro paquete) obtiene la huella, y `sendLocal` con el cuerpo vacío o con más de 24 h de vida lanza IllegalArgumentException |
| APP-7 (`e2e_mesh.py`) y APP-8 (`e2e_setup.py`) | **90/90** y **41/41**. El asistente falló primero (10/17) por un fallo del túnel ajeno a la malla: tras R-05, sin consentimiento VPN, el túnel se cerraba en bucle al rearrancarlo Android (ver `docs/ESTADO.md`). Corregido, R-05 seguido del asistente da 24/24 y 41/41 |

### Transporte Bluetooth de la malla en Rust (2026-12-15)

`BleTransport` mezclaba las llamadas a Android con las decisiones. Las
decisiones pasan a `rust/mesh/src/ble.rs`: cada aviso de Android entra como un
evento, con la hora como argumento, y salen órdenes («conecta», «escribe»,
«enlace disponible») y el plazo siguiente. `BleTransport` traduce avisos a
eventos y ejecuta órdenes; ya no guarda colas, plazos ni pasos. Va con el
protocolo: en Rust si el nodo es el de Rust («transporte Bluetooth rust»).

| Decisión | Regla |
|---|---|
| A quién conectarse | Vecinos con el servicio de la malla, hasta 7 a la vez y uno por dirección |
| Pasos de una conexión | Conectar, descubrir, pedir MTU 512, suscribirse; 8 s en total. Un aviso de una conexión ya cerrada no hace nada |
| Reintentos | 1, 2, 4 y 5 s; la cuenta se borra al enlazar o tras un minuto. Se recuerdan 256 direcciones como mucho |
| Envío | Una escritura en curso por conexión y una notificación para todo el servidor, 3 s de espera. Cola de 512 KiB por enlace; los centrales se turnan |
| Tamaño de trama | MTU − 3, nunca más de 512 octetos (`GATT_MAX_ATTR_LEN`; desde Android 14 la MTU es siempre 517) |
| Escaneo | Se reinicia cada 30 s |
| Bluetooth apagado y encendido | Cierra todo al apagarse y vuelve a abrir al encenderse; si el servidor GATT no abre, lo intenta cada 5 s |

`BleLinkTable.java` es el oráculo. `BleLinksTest` pasa 22 casos a cada
implementación (44/44). `BleLinksDifferentialTest` compara órdenes y plazos en
60 sesiones de 2.000 eventos cualesquiera, en 60 de 3.000 pasos con un Android
simulado que contesta bien o mal a cada orden, y con 600 vecinos que fallan sin
parar. Seis cambios a propósito en Rust (límite de la cola, espera, turno, tamaño
de trama, encendido, cuenta de reintentos) hacen fallar entre 2 y 14 pruebas.

**Dos emuladores se ven por Bluetooth** (netsim, la radio virtual de Android
Emulator), así que el transporte real se prueba de extremo a extremo sin
teléfonos: `tests/ui/e2e_mesh_ble.py`. La primera pasada, con el transporte Java
anterior, encontró tres fallos, corregidos en las dos implementaciones:

| Fallo del transporte anterior | Ahora |
|---|---|
| Al apagar y encender Bluetooth (o con el modo avión), o si el servicio arrancaba con Bluetooth apagado, la malla no volvía hasta reiniciar el proceso | Vuelve sola: el mensaje pendiente llega en 1,3–1,7 s |
| La cola del central admitía 64 tramas y descartaba el resto sin avisar. Un mensaje de 16 KB son más de 100: con un solo enlace (un teléfono que no puede anunciarse) no llegaba nunca. Con dos enlaces lo tapaba el otro | Llega en unos 3 s |
| Al terminar el servicio con enlaces abiertos, la app se cerraba: los enlaces caían después de cerrar el nodo | El nodo se cierra en el hilo de la malla, después de los enlaces |

La misma lectura mostró otro que no se ha reproducido: un aviso de MTU no
pedido (el vecino la negocia en el otro sentido) se tomaba por la respuesta
propia. Antes de descubrir los servicios habría dado una excepción; con el
enlace en uso, podía cerrarlo. Ahora solo cambia el tamaño de trama.

`e2e_mesh_ble.py` da **38/38** con Rust y 38/38 con Java
(`-Punbound.nativeMesh=false`); el transporte anterior, 30/36
(`e2e-mesh-ble-20261215-190719.json`; dos de esos fallos son solo la línea del
registro que aún no existía, y la parada del servicio se comprobó aparte).
Regresión: APP-7 90/90, batería 11/11, R-05 24/24.

Tiempo hasta el acuse, alternando las dos APK (`tests/perf/mesh_ble.py`, 15
envíos por caso; mediana y máximo, en segundos):

| Mensaje | Transporte anterior | Núcleo en Rust |
|---|---|---|
| Corto, A → B | 0,32 (0,46) | 0,35 (0,42) |
| Corto, B → A | 0,36 (0,61) | 0,31 (1,63) |
| 16.000 octetos, A → B | 1,14 (2,08) | 1,28 (2,08) |
| 16.000 octetos, B → A | 0,81 (3,14) | 0,83 (2,65) |

Sin diferencias claras: las medianas cambian menos que la dispersión de cada
serie. El tiempo incluye consultar el estado por `adb`. La prueba no mide
alcance, interferencias ni las pilas Bluetooth de los fabricantes: eso sigue
pidiendo teléfonos.

### Puentes de Tor en Ajustes (2026-12-15)

Hasta ahora los puentes solo llegaban en un paquete firmado, así que quien
estaba en una red censurada no podía configurarlos por su cuenta. La pantalla
«Puentes de Tor» (`rust/apps/settings/src/bridges.rs`) acepta las líneas tal
como las reparte el Proyecto Tor, también desde el asistente.

Aquí no hay original de Android que portar. La regla se escribió dos veces,
en Rust (`net/policy/src/bridges.rs`) y en Java (`core/BridgeRules.java`), y
la pantalla, en Rust y en Compose (`tests/reference/status-compose`).

| Prueba | Resultado |
|---|---|
| `BridgeRulesTest` (cada caso en las dos implementaciones) y `BridgeRulesDifferentialTest` (200.000 textos y todas las entradas del plan) | Sin diferencias. Diez cambios a propósito en las reglas, uno por uno: los diez hacen fallar pruebas |
| Del campo de texto a Arti (`lines_accepted_from_the_person_reach_arti`) | Todo lo que la regla acepta lo entienden el motor y Arti |
| `tests/ui/e2e_bridges.py`, B frente a A, con el túnel real | **67/67**, con la lógica del túnel en Rust y toda en Java |
| Los puentes obfs4 públicos de Tor, pegados en la pantalla | READY_TOR en 15 s; todas las conexiones del túnel, a esos puentes |
| `tests/lab/trial-bridges.sh`, con captura | **PASS**, 0 paquetes fuera de los puentes; la versión anterior, FAIL |

El ensayo con captura encontró dos fallos anteriores a la pantalla, que
también afectaban a los puentes del paquete firmado. Están en
`docs/ESTADO.md`.

### Puentes webtunnel (2026-12-15)

obfs4 parece ruido sin forma, y hay redes que bloquean justo eso. webtunnel
va dentro de HTTPS a un sitio web normal. El transporte es el cliente oficial
(`net/pt`); lo propio es la regla que acepta la línea, en Rust y en Java, y
el paso del nombre del sitio de Go a Rust y a Java para resolverlo.

| Prueba | Resultado |
|---|---|
| `BridgeRulesTest` y `BridgeRulesDifferentialTest` (200.000 textos; 10.665 aceptados, 2.937 con webtunnel) | Sin diferencias entre Rust y Java |
| `net/pt/shim`, contra el servidor oficial de webtunnel, con `-race` | Pasa |
| Dieciocho cambios a propósito en la regla, en Go y en el relevo entre motores | Los dieciocho hacen fallar pruebas; cinco no lo hacían y se añadieron casos |
| `tests/ui/e2e_bridges.py`, B frente a A, con el túnel real | **69/69**, con la lógica del túnel en Rust y toda en Java |
| Un puente público del servicio de Tor, pegado en la pantalla | READY_TOR en 8 s, una sola conexión exterior |
| `tests/lab/trial-webtunnel.sh`, con captura y un puente propio | **PASS**: una conexión por fase, al puente; el DNS solo ve el nombre de su sitio, ninguno con `addr=`, y nada sale antes de desbloquear |

Las pruebas encontraron tres fallos:

- uTLS 1.8.2 aborta una de cada siete conexiones con su huella aleatoria: ofrece
  una curva sin enviar su clave. Solo ese error se reintenta.
- Parar Tor esperaba a que vencieran las conexiones a medio abrir. Ya las
  cancela.
- Un motor que terminaba tarde podía parar los transportes del siguiente. Ahora
  cada uno solo para los suyos. Este y el anterior ya estaban con obfs4.

### Puentes snowflake (2026-12-16)

Tercer transporte, para cuando la red bloquea también obfs4 y webtunnel. Cómo
funciona y por qué nada sale sin `protect()`: `net/engine/README.md`.

| Prueba | Resultado |
|---|---|
| `BridgeRulesTest` y `BridgeRulesDifferentialTest` (200.000 textos; 8.801 aceptados, 2.681 con webtunnel y 1.327 con snowflake) | Sin diferencias entre Rust y Java |
| `net/pt/shim`, con una red snowflake completa dentro del proceso, con `-race` | 36/36; sin `protect()` no sale ni un paquete |
| Veintiséis cambios a propósito en la regla, en el proxy y en la espera | Los veintiséis hacen fallar pruebas; dos no lo hacían y se añadió un caso |
| `tests/ui/e2e_bridges.py`, B frente a A, con el túnel real | **71/71** |
| Red pública de snowflake, desde el Mac y con estado nuevo | 13 de 14 arranques en 19–147 s; el otro seguía al 15 % a los 150 s |
| `tests/lab/trial-snowflake.sh`, con captura y la red pública | **PASS**: READY_TOR dos veces; solo salen la web, STUN y DTLS, y nada antes de desbloquear |

Las pruebas con la red real encontraron dos fallos que la red de pruebas no
enseñaba:

- El proxy tiraba las respuestas DNS de su propio proceso: para saber de quién
  era un socket listaba los descriptores con `os.ReadDir`, que falla si uno se
  cierra mientras tanto. Ahora lee solo los nombres.
- Arti abandona un puente a los 10 s y encontrar un voluntario puede costar más,
  así que cada intento empezaba de cero. La búsqueda sigue entre intentos.

Diferencia conocida con Compose: de un botón que asoma a medias por el borde de
la zona desplazable, Compose comunica al lector de pantalla su zona táctil
mínima (48 dp) y unbound-ui solo la parte visible. El dibujo es el mismo.
Pendiente de igualar; la prueba lo aparta y lo dice.

### Salida a Tor por la malla en Ajustes (2026-12-16)

Los dos interruptores de [SALIDA-MALLA.md](SALIDA-MALLA.md), en la sección de la
malla (`rust/apps/settings/src/egress.rs`) y en la referencia en Compose
(`MeshEgress.kt`):

- «Sin red, salir a Tor por un contacto» es del túnel (`setMeshEgress`);
- «Compartir mi conexión con mis contactos» es del servicio de malla
  (`allowEgress`).

Compartir pregunta antes y da 24 horas y 200 MB. El anfitrión Java solo pasa
las llamadas, igual que en el resto de la pantalla.

| Prueba | Resultado |
|---|---|
| `cargo test -p unbound-app-settings` (lectura por vínculo, una petición por toque, aviso antes de compartir, cola tardía de un vínculo perdido, bytes de Java) | 47 pasan (45 y 2 de textos Java). Siete cambios a propósito en la lógica: los siete hacen fallar pruebas; tres no lo hacían y se añadieron casos |
| `tests/ui/e2e_egress.py`, B frente a A, con el túnel y el servicio de malla reales | **56/56**, dos veces |
| `e2e_status`, `e2e_mode` y `e2e_setup` con la sección nueva | 31/31, 62/62 (dos veces seguidas) y 41/41. Antes, `e2e_mode` falló dos veces en pasos distintos: tras un toque no se abrió el diálogo (paso 5 en B, paso 9 en A). A mano no se reproduce; sin explicar todavía |

Diferencia aceptada: la fila `toggleable` de Compose publica
`android.view.View` sin papel en el árbol de accesibilidad, y la de unbound-ui
es un `Switch` de Android. La prueba compara sin el papel y exige aparte que en
B sean interruptores. La página es más larga: `e2e_mode` abre el diálogo
desde arriba porque el paso anterior la deja desplazada hasta el final.

### Mediciones (emulador API 35 arm64, Mac cargado)

`tests/perf/measure.py`: arranques en frío intercalados, memoria con
`dumpsys meminfo` tras arrancar. Los tiempos dependen de la carga del Mac y
solo se comparan dentro de una misma tanda; la memoria y el tamaño sí.
Informes en `tests/perf/results/`.

| Pantalla | Variante | PSS | Montón Java | Código | Arranque (mediana) |
|---|---|---:|---:|---:|---:|
| Contador | Compose (A) | 21.342 kB | 1.912 kB | 5.332 kB | 94 ms |
| Contador | Rust (B) | **15.117 kB** | 1.024 kB | 912 kB | 89,5 ms |
| Estado | Java (A') | 19.184 kB | 1.528 kB | 1.536 kB | 149 ms |
| Estado | Rust (B) | **16.315 kB** | 1.064 kB | 996 kB | 102 ms |
| Pares (10 000) | Compose (A) | 23.487 kB | 3.004 kB | 6.364 kB | 117,5 ms |
| Pares (10 000) | Rust (B) | **16.988 kB** | 1.464 kB | 1.148 kB | 91,5 ms |
| Conversación | Compose (A) | 24.729 kB | 2.544 kB | 8.324 kB | 96,5 ms |
| Conversación | Rust (B) | **15.494 kB** | 1.296 kB | 1.116 kB | 84,5 ms |

Desplazamiento de la lista de pares (`--flings`: 20 lanzamientos, `dumpsys
gfxinfo`): Compose 1.710 fotogramas, 30 lentos, p50/p90/p99 de
17/17/20 ms y 28.134 kB de PSS después; Rust 1.692 fotogramas, 27 lentos,
17/17/20 ms y **20.034 kB**. APK para un teléfono arm64 (`apk_bytes_device_abi`,
sin las bibliotecas de otras arquitecturas): 893 KB en Rust frente a 943 KB
en Compose.

Lanzador (APP-5, `tests/ui/e2e_launcher.py`, tras cinco lanzamientos de la
lista de 349 apps con iconos): Compose 424 fotogramas, 3 lentos,
p50/p90/p99 de 21/28/40 ms y 102.944 kB de PSS (65.388 kB de montón
nativo); Rust 403 fotogramas, 2 lentos, 17/22/24 ms y **40.903 kB** (31.828 kB
nativo). La diferencia viene de los iconos: B los dibuja una vez a 48 dp como
Launcher3 y A guarda el dibujo adaptativo con sus capas de 108 dp. Arranque
en frío (`am start -S -W`, 12 alternados por variante): mediana de 118,5 ms
en Compose y 122,5 ms en Rust; APK arm64 de 2,4 MB en Rust, por los datos de
intercalación de ICU4X.

APK (release, arm64): contador Rust 775 KB frente a 838 KB en Compose;
estado Rust 800 KB frente a 670 KB en Java (la biblioteca nativa pesa unos
740 KB y es casi toda común a las apps; en la ROM irá una sola vez).

Escritura en la conversación (`--app chat`: 120 letras de una en una con el
teclado de pruebas y 10 mensajes enviados con su tecla): Compose 322
fotogramas, p50/p90/p99 de 17/18/20 ms y 26.513 kB de PSS después; Rust 254
fotogramas, 17/18/18 ms y **18.877 kB**. APK para arm64: 918 KB en Rust frente
a 1.185 KB en Compose.

Diálogo de confirmación (`e2e_mode.py`, paso 9: cinco veces abrir y cerrar
con «Cancelar», y memoria con el diálogo abierto): Compose 271 fotogramas,
25 lentos, p50/p90/p99 de 17/25/61 ms; Rust 281 fotogramas, 35 lentos,
17/18/200 ms (un solo fotograma largo). Con el diálogo abierto las dos
variantes pagan una segunda ventana con su propia superficie y la memoria
queda pareja: 21.719 kB en Compose y 23.361 kB en Rust en esta tanda (en la
anterior, 24.509 y 23.879 kB).

Antes de `StableRipple`, Rust dibujaba 334–365 fotogramas frente a 277–279
de Compose. El exceso eran las ondas de todas las vistas, que se animaban al
cambiar el foco de la ventana (ver defectos). Por fases, contando con
`dumpsys gfxinfo` por ventana:

| | Compose | Rust antes | Rust ahora |
|---|---:|---:|---:|
| Ventana del diálogo al abrirse | 2 | 11 | 3–6 |
| Pantalla al cerrar el diálogo | 0 | 8 | 2 |
| Pantalla quieta durante 10 s | 0 | 0 | 0 |

Pantallas de la malla (APP-7, `e2e_mesh.py`, paso 8, una tanda). En A la
pantalla es otra app y el servicio vive en el proceso de la malla; en A' y B
pantalla y servicio comparten proceso, así que se compara la suma:

| | Compose (A) | Java (A') | Rust (B) |
|---|---:|---:|---:|
| PSS con la pantalla principal | 19.745 + 29.432 = 49.177 kB | 45.150 kB | 47.833 kB |
| Arranque en frío de la actividad (`am start -W`, una muestra) | 147 ms | 354 ms | 383 ms |
| Abrir y cerrar el QR cinco veces: fotogramas / lentos | 279 / 15 | 544 / 38 | 303 / 22 (334 / 25 antes de corregir la onda del interruptor) |
| p50 / p90 / p99 | 17 / 17 / 34 ms | 17 / 18 / 38 ms | 17 / 18 / 32 ms |

El arranque de A es menor porque su proceso no levanta el servicio: se
vincula después. B dibujaba un 20 % más de fotogramas que A con el QR. Por
ventana (`dumpsys gfxinfo framestats`), al cerrar el diálogo la pantalla
principal de B redibujaba 8 fotogramas y la de A ninguno: era la onda táctil
del interruptor de reenvío (un `Switch` con la onda del tema, que se anima
cuando la ventana recupera el foco). Con la onda estable de las demás vistas
quedan 2. Al abrirlo, la pantalla principal dibuja 5 fotogramas en B y 1 en
A; sin explicar todavía.

Diferencia aceptada en APP-4: la tecla Borrar justo después de un emoji de
familia (👩‍👩‍👧, cinco puntos de código unidos por ZWJ). Compose 1.13
(`KeyCommand.DELETE_PREV_CHAR`, `findCodePointOrEmojiStartBefore`) borra el
emoji entero si EmojiCompat está cargado y, si no, un solo punto de código. En
el emulador no se carga, y en Unbound OS, sin servicios de Google, tampoco: el
campo se queda con «👩‍👩‍». `unbound-ui` borra el grafema entero, como
`EditText` y como Compose con EmojiCompat. La prueba anota cuántas unidades
borra cada variante (2 y 8) y vuelve al mismo texto en las dos antes de
seguir. El borrado del teclado por puntos de código
(`deleteSurroundingTextInCodePoints`) es igual en las dos.

Diferencias conocidas de APP-7 con la app Java (A'), que A y B no tienen:
la barra de acción con el nombre de la app; los diálogos se pierden al rotar
(`AlertDialog.Builder` sin estado guardado); la caducidad es un `Spinner`
desplegable, que en A y B es un diálogo de opción única de Material 3 con las
mismas tres opciones; mientras conecta con el servicio muestra «Servicio de
malla no disponible.»; el interruptor de reenvío cambia aunque no haya
servicio; la huella se puede seleccionar. La conversación Java llama al nodo
en el hilo principal (también con el almacén); B y A lo hacen en otro hilo.

Asistente y malla de Ajustes (APP-8, `e2e_setup.py`, una tanda): arranque
en frío con el asistente (`am start -W`) de 107 ms en Compose, 110 ms en
Java y 100 ms en Rust; PSS con el asistente en pantalla de 18.220, 16.973 y
16.765 kB. La sección de malla de B lee el servicio fuera del hilo
principal; la de A' lo lee en el principal cada 3 s.

Diferencia conocida en APP-3, solo de geometría: cuando una fila queda medio
oculta bajo la cabecera, Compose publica para accesibilidad la fila con sus
límites sin recortar por la lista y le resta esa zona a lo que hay debajo
(`getAllUncoveredSemanticsNodesToIntObjectMap`). Por eso los botones de la
cabecera salen hasta 16 dp más bajos y la fila cortada solo anuncia los
textos de su parte inferior. Las vistas publican la fila recortada por la
lista y la cabecera entera. Las filas completas anuncian lo mismo en las dos
variantes; la prueba compara solo esas y mide la posición desde el borde
inferior de la primera fila.

### Cobertura de los casos R (Parte II §26)

| Caso | Estado |
|---|---|
| R-01 claves duplicadas, movimientos, ID retirado | PASS en pruebas del núcleo (rechazo atómico, evento a nodo retirado descartado) y en el emulador (APP-3: el foco de accesibilidad sigue en su fila al insertar otra encima, en A y en B) |
| R-02 mil actualizaciones | PASS (`rust/ui/core/tests/stress.rs`): estado final idéntico a componer desde cero, arena acotada; ~59 µs por actualización de una lista de ~150 filas en release |
| R-03 muerte del servicio | PASS en el emulador (APP-1) y en pruebas del reductor (evento atrasado tras un reintento fallido) |
| R-04 cambio de perfil | PASS en el emulador (`tests/ui/e2e_profiles.py`, 28/28, 0 diferencias A/B) con un perfil de trabajo real creado con el lanzador abierto: aparecen sus apps, anunciadas con el perfil (`getUserBadgedLabel`, como Launcher3); en pausa siguen en la lista, desactivadas, anunciadas con `disabled_app_label` y fuera de la búsqueda; reanudado vuelven; abrir una la lanza en el perfil de trabajo; al quitar el perfil desaparecen |
| R-05 llamante de otra app | PASS en el emulador (`tests/ui/e2e_r05.py`, 16/16) con la lógica de control del túnel en Rust. Una app firmada con otra clave no obtiene `CONTROL`; enlazar el control del túnel o de la malla y abrir el consentimiento VPN dan `SecurityException`; no puede enviar `BOOT_COMPLETED` y un intent explícito con otra acción no arranca nada; con el binder del túnel filtrado por una app de Unbound, `setMode` da `SecurityException` y la orden no llega a la lógica de control (la comprobación por llamada coincide en firma y usuario); y una app que declara `CONTROL` como permiso normal no se instala (`INSTALL_FAILED_DUPLICATE_PERMISSION`). La frontera sigue siendo el binder Java del servicio (fase 5) |
| R-06 rotación y superficie | PASS de rotación en UI-1 y APP-1; la pérdida de superficie aplica al dibujante propio |
| R-07 IME, RTL, escala, TalkBack | `tests/ui/e2e_display.py` (escala 1,0–2,0 y árabe) — ver resultados abajo. IME y emoji: PASS en APP-4 (composición, acentos, ZWJ, árabe, selección, acción del teclado, reinicio del teclado al cambiar el texto desde la app); el único cambio frente a Compose es Borrar tras un emoji sin EmojiCompat |
| R-08 presión de memoria | PASS: proceso destruido y restaurado en UI-1 (estado) y APP-1 (nada verificado se guarda) |
| R-09 | NOT_RUN (OTA) |
| R-10 servicio detenido con VPN y malla activas | PASS en el emulador con captura (`tests/lab/trial-kill.sh`, 0 fugas) con la lógica de control en Rust: con la malla en marcha y tráfico continuo, se mata el proceso del túnel; el bloqueo sigue activo y la malla no se interrumpe. El ensayo destapó que Android 15 no rearranca el servicio (queda huérfano en `ActiveServices`): lo hace el vigía `GuardService`, y vuelve a READY_TOR en 4 s (16,9 s cuando la primera verificación por Tor falla). Falta como servicio de sistema (fase 5) |
| R-11 y R-12 | NOT_RUN (APK de referencia sin recompilar en la ROM y hardware) |
