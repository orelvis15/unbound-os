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
│   └── tests/             las 7 pruebas del modelo de referencia (§10)
├── engine/                unbound-net → libunboundnet.so (cdylib + rlib)
│   ├── README.md          contrato JNI, esquema de configJson, estados, estadísticas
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

## Versiones

| Crate | Versión | Notas |
|---|---|---|
| gotatun | 0.11.0 | `default-features = false`, `ring` |
| arti-client / tor-rtcompat | 0.49.0 | tokio, rustls, static-sqlite, compression, onion-service-client, bridge-client |
| rustls | 0.23 | proveedor `ring` (sin aws-lc-rs: necesitaría cmake para Android) |
| ipstack | 1.1.1 | pila TCP/IP de usuario |
| jni | 0.22.4 | |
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
`Java_com_neomambi_unbound_tunnel_engine_NativeEngine_*` y que los segmentos
LOAD están alineados a 16 KB; copia el resultado en
`apps/tunnel/src/main/jniLibs/<abi>/libunboundnet.so`. No necesita
`cargo-ndk`.

## Qué está verificado

En el anfitrión (macOS, Apple Silicon):

- `cargo test --workspace`: política (37 pruebas unitarias + las 7 del modelo
  de referencia) y motor (25 unitarias + 24 de integración), estable en 5
  ejecuciones seguidas; `cargo clippy … -D warnings` sin avisos.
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
- Compilación cruzada (NDK 30, API 29) para `aarch64-linux-android` y
  `x86_64-linux-android`: los 8 símbolos JNI exportados, segmentos LOAD
  alineados a 16 KB, solo depende de `libc`, `libm` y `libdl`. Tamaño sin
  símbolos: arm64-v8a 9 670 536 octetos (9,2 MiB), x86_64 10 248 528
  octetos (9,8 MiB).

## Qué no está verificado

- **Nada se ha ejecutado en Android**: ni `VpnService.protect` real, ni la
  JVM real (las llamadas JNI solo se han compilado), ni SELinux, ni la
  atribución real de UID (`ConnectivityManager.getConnectionOwnerUid`).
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
- Los reintentos y la espera exponencial los decide el servicio Java; el
  motor se queda en BLOCKED tras un fallo.
