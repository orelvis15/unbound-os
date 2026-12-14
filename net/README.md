# net/: motor de red nativo de Unbound OS

Este espacio de trabajo Cargo es el «external/freednet» de la
especificación (`FreedOS.md`, §4, §5, §8 y §13). Produce
`libunboundnet.so`, que carga la app `apps/tunnel`
(`com.neomambi.unbound.tunnel.engine.NativeEngine`) y que hace que **todo**
el tráfico de las apps salga por Tor o por WireGuard. Si eso no es posible,
el tráfico no sale («fallar cerrado»).

```
net/
├── Cargo.toml             espacio de trabajo (perfil release: LTO, opt-level "s", sin símbolos)
├── policy/                unbound-policy: política pura, sin dependencias, #![forbid(unsafe_code)]
│   ├── Android.bp         libunbound_policy + unbound_policy_test_host (Soong)
│   ├── fuzz/              cargo-fuzz: objetivo `classify`
│   ├── src/tunnel.rs      TunnelController (con el trait Env), src/procnet.rs, src/cause.rs, src/jlang.rs
│   └── tests/             las 7 pruebas del modelo de referencia (§10)
├── config/                unbound-config: paquetes firmados y JSON del motor (ring), #![forbid(unsafe_code)]
│   └── tests/             verificación de paquetes; vectors/ con paquetes de make_bundle.py
├── engine/                unbound-net → libunboundnet.so (cdylib + rlib)
│   ├── README.md          contrato JNI, esquema de configJson, estados, estadísticas
│   ├── src/jni_core.rs    JNI de la lógica de control portada (NativeCore)
│   ├── src/jni_diag.rs    primitivas de Java para las pruebas de paridad (feature `diagnostics`)
│   └── tests/             integración en el anfitrión (BLOCK, Tor simulado, WireGuard, Tor real)
└── scripts/build-android.sh
```

## Arquitectura

```
 apps ──► TUN fd ──► hilo tun-rx ──► canal ──► modo activo ──► canal ──► hilo tun-tx ──► TUN fd
                                                 │
                     BLOCK: clasificar, contar, descartar
                     VPN:   política ─► NAT ─► gotatun ─► socket UDP protegido ─► servidor WG
                     TOR:   política ─► DNS virtual | ipstack (TCP) ─► Arti (sockets TCP protegidos)
```

- **Política** (`unbound-policy`): `Mode`/`State`/`Proto`/`Route` con los
  códigos de `NativeEngine.java`; `route()` idéntica al modelo de §10;
  `Controller` con la tabla de transiciones de §5 y rechazo de READY de
  generaciones antiguas (NET-08); `Backoff` 1–60 s con jitter (fuente
  aleatoria inyectada); clasificador IPv4/IPv6 con comprobación de límites
  (DNS al resolvedor virtual, QUIC UDP/443, STUN UDP 3478/5349/19302, ICMP,
  cabeceras de extensión IPv6 y fragmentos). Cada paquete de la TUN pasa por
  `route(requested, active, verified, proto)` antes de reenviarse.
- **E/S**: el trait `PacketIo` separa el camino de paquetes del descriptor
  real. `TunFd` envuelve el descriptor **sin poseerlo** (no lo cierra; pone
  `O_NONBLOCK` y restaura los indicadores al terminar). Solo dos hilos lo
  tocan, con `poll` de 100 ms; `stop` los espera antes de volver (≤ 5 s).
  `MemoryIo` es la implementación en memoria para las pruebas.
- **Generaciones**: cada `start` declara una generación. Un registro del
  proceso guarda la más reciente; un READY de otra generación se convierte en
  `BLOCKED superseded`, y un `start` con generación antigua arranca en BLOCK.
- **VPN**: gotatun 0.11 (fork mantenido de boringtun, de Mullvad) usado al
  nivel del protocolo Noise; el motor lleva el socket, los temporizadores y la
  traducción de direcciones TUN ⇄ WireGuard. READY_VPN exige handshake y una
  respuesta DNS válida por el túnel.
- **TOR**: Arti 0.49 en proceso sobre un runtime compuesto cuyo proveedor TCP
  llama a `protect(fd)` antes de cada `connect`; `ipstack` convierte los
  flujos TCP de la TUN en flujos Tor; DNS virtual con IP ficticias de
  198.18.0.0/15 y resolución remota; UDP/QUIC/STUN/ICMP descartados;
  un `IsolationToken` por UID (o uno compartido si no se puede atribuir).
- **JNI**: `jni 0.22`; ningún pánico cruza la frontera; las callbacks se
  invocan desde hilos nativos adjuntados a la JVM; `stop`/`stats`/
  `networkChanged` toleran identificadores desconocidos o ya detenidos.

Detalles (esquema de `configJson`, causas, estadísticas) en
[`engine/README.md`](engine/README.md).

## Lógica de control del túnel en Rust

La lógica pura de `apps/tunnel/.../core/` tiene una versión Rust que
reproduce la Java paso a paso (regla del oráculo, `docs/RUST-NATIVO.md`).
**En el teléfono sigue corriendo la Java**: `Core.USE_NATIVE` es `false`
hasta que la prueba de extremo a extremo en el emulador confirme la Rust.

| Java (oráculo) | Rust | JNI (`NativeCore`) | Clase Java sobre Rust |
|---|---|---|---|
| `TunnelController` + `Env` | `unbound_policy::tunnel` (trait `Env`) | `ctlNew/ctlFree/ctlStart/ctlSetMode/ctlEvent/ctlEngineState/ctlLong/ctlText` | `NativeTunnelController` (`TunnelControl`) |
| `Backoff` | `unbound_policy::Backoff` | `backoffDelay` | `NativeBackoff` (`RetryDelay`) |
| `EngineConfig` | `unbound_config::engine_config` | `engineConfigTor`, `engineConfigVpn` | `NativeEngineConfig` |
| `ConfigBundle` | `unbound_config::bundle` (+ `json`, `jnum`, `base64`) | `bundleVerify`, `bundleParseTrustedKeys` | `NativeConfigBundle` |
| `ProcNetOwner` | `unbound_policy::procnet` | `procNetFind`, `procNetLookup`, `procNetAddress`, `procNetPort` | `NativeProcNetOwner` |
| `TunnelStatus.describe*` (texto de causa) | `unbound_policy::cause` | `describeCause`, `describeWithLastFailure` | `NativeCauseText` |

`DeviceProfile` se queda en Java: no es lógica pura (lee `ActivityManager`).

- **Por qué un crate nuevo.** `unbound-policy` sigue sin dependencias para
  compilar con Soong; la verificación de firmas necesita ECDSA P-256
  (`ring`, que ya estaba en el árbol por gotatun y rustls) y un analizador
  JSON idéntico al de Java, así que va en `unbound-config`.
- **Qué se reproduce.** El orden de cada llamada al `Env`, los
  desbordamientos de `int`/`long`, las cadenas UTF-16 exactas (sustitutos
  sueltos incluidos), `org.json` 20250517 (análisis permisivo, tipos de los
  números, `toString`, orden de `HashMap`), `Double.toString`/`valueOf`,
  `Character.digit`, `String.trim`/`split`, el decodificador UTF-8 de la JDK,
  `Base64.getDecoder()` y las reglas de SunEC para claves y firmas (DER
  estricto, `s` alta aceptada, clave validada antes que la firma).
- **JNI.** Sin `unsafe` en `jni_core.rs`; cada entrada pasa por la política
  de errores de `jni` y por `catch_unwind` (un pánico es una excepción Java);
  un argumento nulo es `NullPointerException`, como en Java. El controlador
  vive en un registro de identificadores; el `Env` y la fuente aleatoria de
  Java se pasan en cada llamada y se invocan en el mismo hilo (no se guarda
  ninguna referencia ni `JNIEnv` entre llamadas). El cerrojo es reentrante:
  el `Env` puede leer el estado desde `onStateChanged`, como hace
  `TunnelService`. Los identificadores se liberan con `PhantomReference`
  (`Cleaner` no existe antes de la API 33).

### Pruebas de paridad en la JVM

```sh
cd apps && ANDROID_HOME=$HOME/Library/Android/sdk ./gradlew :tunnel:testDebugUnitTest
```

Gradle compila antes `libunboundnet` para el anfitrión con la feature
`diagnostics` (`.dylib` en macOS) y pasa su ruta a las pruebas en
`unbound.nativeLib`. Propiedades: `-Punbound.nativeLib=<ruta>` (usar esa
biblioteca sin compilar), `-Punbound.skipNative=true` (solo Java, sin Rust
instalado), `-Punbound.bench=true` (medición, compila en release).

- Las seis clases de prueba de `core/` (`TunnelControllerTest`,
  `BackoffTest`, `ConfigBundleTest`, `EngineConfigTest`, `ProcNetOwnerTest`,
  `CauseTextTest`) están parametrizadas: 36 casos contra Java y los mismos 36
  contra Rust.
- Diferenciales con semilla (30 pruebas), resultado idéntico paso a paso:
  - controlador: 5 000 secuencias de 40 eventos (200 000 eventos; 173 212
    cambios de estado; 3 140 excepciones lanzadas por el `Env`) con `Env`
    que registran cada llamada y fallan al azar (sin TUN, sin
    configuración, identificadores de motor raros, excepciones en cualquier
    callback, aleatorios fuera de [0, 1)) y leen el estado de forma
    reentrante; se comparan registro, estado, causa, último fallo,
    generación, eventos tardíos, motor y excepción tras cada paso;
  - espera exponencial: 3 000 secuencias (81 020 esperas) con la misma
    fuente, y 40 040 casos en los bordes del redondeo;
  - JSON del motor: 40 000 entradas Tor y VPN al azar, octeto a octeto;
  - paquetes firmados: los vectores de `make_bundle.py` en los límites de
    vigencia, 15 945 alteraciones (cada octeto, cada truncamiento,
    inserciones), 6 000 catálogos firmados de verdad (2 569 aceptados; todos
    los motivos de rechazo aparecen), 5 100 codificaciones de firma, mapas
    y entradas de claves raros (3 000 conjuntos), 4 000 envoltorios;
  - `/proc/net`: 24 000 consultas sobre ficheros tcp/tcp6/udp/udp6 con el
    formato real y líneas alteradas (10 370 aciertos), 30 000 campos
    dirección:puerto, 4 000 búsquedas en ficheros reales y argumentos nulos;
  - primitivas de Java (vía `NativeDiagnostics`): `Character.digit` para
    los 65 536 caracteres, 240 000 `parseInt`/`parseLong`, 100 000
    `Double.toString` y `Math.round`, 100 000 `Double.valueOf`, 60 000
    UTF-8 y Base64, 100 000 `stringToValue`, 60 000 textos JSON y 20 000
    órdenes de `HashMap`.
- En Rust, 69 pruebas nuevas portadas de las de Java (37 en
  `unbound-policy`, 29 en `unbound-config`, 3 en `jni_core`).

### Diferencias encontradas y cómo se resolvieron

- **`Backoff`**: las dos cumplían el contrato (1–60 s, ±20 %), pero con la
  misma fuente aleatoria daban esperas distintas (Rust: desplazamiento
  entero uniforme sobre un `u64`; Java: `Math.round(base · (0,8 + 0,4·r))`).
  Lo que se distribuye es la Java, así que Rust la sigue al bit.
- **Claves que no son P-256**: Java aceptaba en el mapa de confianza
  cualquier curva que admitiera SunEC; solo se firma con P-256 y es lo
  único que Rust verifica. Ahora las dos descartan esas entradas al leer
  las claves de confianza (el paquete queda con «clave de firma no
  reconocida»), y una clave de otra curva en el mapa da «firma no
  verificable» (fallar cerrado).
- **Empates de `Double.toString`**: con un valor justo en medio de dos
  decimales, la JDK elige la cifra par y Rust redondeaba hacia arriba;
  corregido (afecta a `optString` de un número en un paquete firmado).
- Diferencias que quedan, todas sin efecto en producción:
  - más de 512 niveles de anidamiento JSON: Rust lo rechaza («paquete mal
    formado»); en Java depende de la pila. Solo en un paquete firmado por
    una clave de confianza;
  - orden de `HashMap` con cubetas convertidas en árbol (≥ 8 claves en la
    misma cubeta de una tabla de ≥ 64): solo cuenta cuando un campo de
    texto (`name`, `lab_private_key`…) trae un objeto JSON, cuyo
    `toString()` sería el valor. Rust no lo reproduce y rechaza el paquete
    en vez de adivinar. Solo en un paquete firmado;
  - `/proc/net` con un error de lectura a mitad de fichero: Rust descarta
    el fichero; Java usaría las líneas leídas antes. No ocurre en `procfs`;
  - argumentos nulos en métodos internos: la `NullPointerException` puede
    llegar antes (al construir el controlador sin `Env`) o donde Java
    devolvería un resultado (`find` sin dirección); nunca en las llamadas
    que hacen `TunnelService` y `TransportStore`.
- **Android no es la JVM.** El oráculo es la JVM con `org.json` 20250517 y
  SunEC. En el teléfono, `ConfigBundle.java` usa el `org.json` de Android y
  Conscrypt, que difieren en casos que solo un firmante puede producir
  (claves duplicadas: gana la última; `getString` convierte números;
  comentarios; números como `long`/`double`). Los paquetes de
  `make_bundle.py` se leen igual en los tres. La prueba en el emulador debe
  repetir los vectores con la versión Java de Android antes de cambiar el
  interruptor.

### Medición (JVM del anfitrión)

Apple M5 Pro, OpenJDK 21.0.12, `libunboundnet` en release. Coste por
operación: mediana de 21 lotes tras calentar el JIT, y mediana de 3
ejecuciones (`-Punbound.bench=true`, `NativeBenchmarkTest`).

| Operación | Java | Rust por JNI | Rust/Java |
|---|---:|---:|---:|
| Controlador: cambio de red (bloquear + reconectar, 8 llamadas al `Env`) | 7 ns | 4 269 ns | ×610 |
| Controlador: evento tardío (sin llamadas al `Env`) | 5 ns | 152 ns | ×30 |
| Controlador: `state()` | 6 ns | 35 ns | ×5,8 |
| Verificar `full.unbound` (ECDSA P-256 + JSON) | 256 603 ns | 50 692 ns | ×0,20 |
| `/proc/net`: buscar en 1 000 líneas (texto en memoria) | 745 113 ns | 394 325 ns | ×0,53 |
| `/proc/net`: `lookup` leyendo `tcp` + `tcp6` (1 000 líneas) | 800 948 ns | 347 466 ns | ×0,43 |

En el controlador manda la frontera: cada llamada al `Env` es una vuelta a
Java por JNI (≈ 0,5 µs), frente a un `Env` trivial que el JIT de la JVM
inlinea. Son microsegundos por evento de red, que llegan como mucho unas
pocas veces por minuto. Verificar un paquete y leer `/proc/net` son de 2 a
5 veces más rápidos en Rust. En ART las proporciones pueden cambiar.

## Versiones

| Crate | Versión | Notas |
|---|---|---|
| gotatun | 0.11.0 | `default-features = false`, `ring` |
| arti-client / tor-rtcompat | 0.49.0 | tokio, rustls, static-sqlite, compression, onion-service-client, bridge-client |
| rustls | 0.23 | proveedor `ring` (sin aws-lc-rs: necesitaría cmake para Android) |
| ipstack | 1.1.1 | pila TCP/IP de usuario |
| jni | 0.22.4 | |
| ring | 0.17.14 | ECDSA P-256 de `unbound-config` (el mismo que usan gotatun y rustls) |
| parking_lot | 0.12 | cerrojo reentrante del controlador en `jni_core` |
| tokio | 1.54 | runtime por motor: 2 hilos de trabajo |
| socket2 | 0.6 | sockets creados antes de `protect` |

En el árbol de dependencias no hay `aws-lc-rs` ni `openssl-sys`
(`cargo tree -i` no los encuentra).

## Compilar y probar

```sh
cd net
cargo test --workspace                                   # anfitrión
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p unbound-net --test tor_live -- --ignored --nocapture   # red Tor real
(cd policy && cargo +nightly fuzz run classify -- -max_total_time=60) # fuzzing

bash net/scripts/build-android.sh            # desde la raíz del repo: arm64-v8a y x86_64
```

`build-android.sh` usa `ANDROID_NDK_HOME` (o `ANDROID_NDK_ROOT`) o el NDK
más reciente de `$ANDROID_HOME/ndk`, `$ANDROID_SDK_ROOT/ndk` o
`~/Library/Android/sdk/ndk`; API 29; enlaza con
`-z max-page-size=16384` (páginas de 16 KB); quita símbolos con
`llvm-strip`; comprueba que se exportan los 8 símbolos
`Java_com_neomambi_unbound_tunnel_engine_NativeEngine_*` y los 19
`Java_com_neomambi_unbound_tunnel_core_NativeCore_*`, que no se cuelan las
funciones de diagnóstico, y que los segmentos
LOAD están alineados a 16 KB; copia el resultado en
`apps/tunnel/src/main/jniLibs/<abi>/libunboundnet.so`. No necesita
`cargo-ndk`.

## Qué está verificado

En el anfitrión (macOS, Apple Silicon):

- `cargo test --workspace`: 175 pruebas. Política (74 unitarias + las 7 del
  modelo de referencia), `unbound-config` (17 unitarias + 12 de
  integración) y motor (39 unitarias + 26 de integración; 3 más marcadas
  `#[ignore]`); `cargo clippy --workspace --all-targets [--all-features] -D
  warnings` sin avisos.
- Paridad de la lógica de control con Java en la JVM: 102 pruebas (36 casos
  contra cada implementación y 30 diferenciales; arriba, «Lógica de control
  del túnel en Rust»).
- BLOCK descarta y cuenta todo y no crea sockets; configuración inválida →
  BLOCK con `invalid-config:<campo>`; generación antigua → BLOCK sin
  sockets; READY tardío de una generación sustituida → `superseded`.
- Descriptor real (socketpair): el motor no lo cierra, restaura sus
  indicadores y `stop` vuelve en menos de 5 s sin dejar lectores.
- Tor con motor simulado: nada pasa antes de READY; DNS virtual (A con IP
  ficticia estable, AAAA vacío `NOERROR`, IPv4 e IPv6); QUIC, STUN, UDP e
  ICMP descartados; TCP por nombre a través de la pila de usuario, con datos
  de ida y vuelta; aislamiento por UID, token compartido y
  `per_app_isolation:false` si la atribución falla; `pt-unavailable` sin
  arrancar Tor cuando falta la biblioteca de transportes; cambio de red; `stats()` llamado desde `onState` sin
  interbloqueo.
- WireGuard de extremo a extremo contra un par gotatun en proceso sobre UDP
  de loopback: handshake, sonda DNS real respondida por un resolvedor detrás
  del par, READY_VPN, ida y vuelta de un paquete UDP con NAT y sumas
  correctas, DNS de apps por el túnel; ningún paquete de app antes de READY
  ni tras fallar la verificación; `protect` falso → ningún datagrama
  enviado; tiempo de handshake agotado; `networkChanged` crea y protege un
  socket nuevo; IPv6 descartado sin dirección IPv6 en WireGuard.
- Red Tor real (`tor_live`, `#[ignore]`, ejecutado una vez): arranque,
  flujo de verificación a `check.torproject.org:443` y flujo de app, con
  todos los sockets pasando por `protect`; con `protect` falso no arranca.
- Transportes conectables (`net/pt`, `go test -race`): ida y vuelta por un
  servidor obfs4 real de lyrebird a través del SOCKS local, con `protect`
  en cada socket saliente; rechazo con secreto equivocado, puente
  inexistente, argumentos de más, sin autenticación o hacia un destino que
  no es el puente; conexiones mudas que no bloquean a Arti; `protect` falso
  que impide conectar; `Close` que corta un apretón pendiente; nombres de
  dominio rechazados sin consultar DNS. En Rust: reescritura de líneas
  (los argumentos reales no llegan a Arti), transportes no soportados y
  líneas mal formadas, y la llamada real por FFI a la biblioteca compilada
  para el anfitrión (`UNBOUND_PT_LIB`), con `protect` llamado desde los
  hilos de Go.
- Fuzzing del clasificador: unos 10,5 millones de entradas en 60 s, sin
  fallos.
- Compilación cruzada (NDK 30, API 29) para `aarch64-linux-android`,
  `armv7-linux-androideabi` y `x86_64-linux-android`: 27 símbolos JNI
  exportados (8 de `NativeEngine` y 19 de `NativeCore`, ninguno de
  diagnóstico), segmentos LOAD alineados a 16 KB, solo depende de `libc`,
  `libm` y `libdl`. Tamaño sin símbolos con la lógica de control incluida:
  arm64-v8a 10 732 784 octetos (10,2 MiB), armeabi-v7a 7 150 088 (6,8 MiB),
  x86_64 11 677 624 (11,1 MiB).

## Qué no está verificado

- **Nada se ha ejecutado en Android**: ni `VpnService.protect` real, ni ART
  (el JNI del motor solo se ha compilado; el de `NativeCore` se ha probado
  en la JVM del anfitrión), ni SELinux, ni la atribución real de UID
  (`ConnectivityManager.getConnectionOwnerUid`).
- La lógica de control en Rust no corre aún en el teléfono
  (`Core.USE_NATIVE = false`) ni se ha comparado con el `org.json` de
  Android.
- `Android.bp` no se ha probado con Soong.
- WireGuard contra un servidor real (solo contra gotatun en proceso).
- Puentes Tor directos en una red real.
- Rendimiento, consumo de batería y memoria con tráfico real.

## Limitaciones conocidas y desviaciones

- **Transportes conectables**: obfs4 sí, en proceso (`net/pt`, lyrebird en
  Go, ver `engine/README.md`). snowflake, webtunnel y meek no: necesitan
  resolver nombres (broker, frentes de dominio, URL) fuera del túnel con un
  resolvedor protegido que aún no existe, y su línea de puente da
  `BLOCKED pt-unsupported`. Nunca se conecta a Tor directo en su lugar.
- **WireGuard**: exactamente un par; el `endpoint` debe ser una IP literal
  (resolver un nombre fuera del túnel sería una fuga). NAT sin estado entre
  las direcciones de la TUN y las de WireGuard. ICMP se descarta en ambos
  modos.
- **DNS**: en Tor, el DNS a servidores que no son el resolvedor virtual es UDP
  genérico y se descarta (las apps con DNS propio fallan cerrado). En VPN el
  DNS de las apps se redirige al DNS de WireGuard.
- **Aislamiento por app**: depende de `ownerUid()`; en cuanto una atribución
  falla, `per_app_isolation` pasa a `false` para el resto de la vida del
  motor.
- **Extensiones del contrato**: campo opcional `timeouts` en `configJson`;
  contadores adicionales `dropped_overflow` y `protect_failures` en `stats`.
- **`fs-mistrust` desactivado** para los directorios de Arti (almacenamiento
  privado de la app).
- **rustls con `ring`**: rustls 0.23.49 marca el proveedor `ring` como
  obsoleto (sin intercambio poscuántico). Se mantiene por compilar sin cmake
  para Android; en Tor el TLS es solo la capa de enlace.
- Los reintentos y la espera exponencial los decide el controlador del
  servicio (`TunnelController` en Java; su versión Rust, idéntica, detrás de
  `Core.USE_NATIVE`); el motor se queda en BLOCKED tras un fallo.
