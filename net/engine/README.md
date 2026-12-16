# unbound-net (`libunboundnet.so`)

Motor de red nativo de Unbound OS. Lee y escribe paquetes IP en el
descriptor TUN que entrega `VpnService` y los envía por **Tor** (Arti en
proceso) o por **WireGuard** (gotatun). Si no puede, **no los envía**: el
modo por defecto, y el destino de cualquier error, es BLOCK.

La política pura (rutas, estados, generaciones, espera exponencial,
clasificación de paquetes) está en `../policy` (`unbound-policy`). La
biblioteca exporta además, en `NativeCore`, la lógica de control de
`apps/tunnel` portada a Rust (abajo).

## Contrato JNI

Clase `com.neomambi.unbound.tunnel.engine.NativeEngine`, biblioteca
`unboundnet`.

| Método | Comportamiento |
|---|---|
| `String version()` | JSON con las versiones de los componentes. |
| `long start(int tunFd, String configJson, EngineCallbacks cb)` | Arranca un motor. Devuelve un identificador `> 0`, o `≤ 0` si falla: `-1` descriptor inválido, `-2` argumentos nulos, `-3` no se pudo crear el runtime, `0` pánico interno. **Una configuración inválida no es un error de `start`**: el motor arranca en BLOCK y notifica `onState(gen, BLOCKED, "invalid-config:<campo>")`. |
| `void stop(long h)` | Detiene el motor y **bloquea** hasta que ningún hilo usa el descriptor (≤ 5 s). No cierra el descriptor: es del servicio. Identificador desconocido o ya parado: no hace nada. |
| `String stats(long h)` | JSON de estadísticas (abajo). Identificador desconocido: `"{}"`. |
| `void networkChanged(long h)` | Cambio de red: BLOCKED `network-changed` y nuevo intento (VPN: socket UDP nuevo y protegido de nuevo; Tor: se avisa a Arti y se vuelve a verificar). |
| `int route(int requested, int active, boolean verified, int proto)` | Modelo de referencia §10, con los códigos de `NativeEngine.java`. Códigos desconocidos → `ROUTE_BLOCK`. |
| `int relayEgress(long h, int fd, String ip, int port)` | Pasarela de la salida por la malla ([docs/SALIDA-MALLA.md](../../docs/SALIDA-MALLA.md)): conecta el socket local `fd` (pasa al motor siempre) con `ip:port` por un socket protegido y copia bytes. Solo en READY_TOR, con Tor saliendo por la red (`egress` `network`) y si el destino es el ORPort de un relé del consenso vigente o un directorio de reserva de Arti. Bloquea hasta conectar (≤ 10 s). Devuelve `EGRESS_OK` (0), `EGRESS_NOT_RELAY` (2), `EGRESS_UNREACHABLE` (3) o `EGRESS_NO_TOR` (4). Al parar el motor se cierran sus conexiones. |
| `String wgKeypair()` | `{"private_key":"<b64>","public_key":"<b64>"}`; X25519 con `getrandom` (CSPRNG del sistema) y recorte (clamping) de WireGuard. |
| `String wgPublicKey(String privB64)` | Clave pública en base64, o `null` si la entrada no son 32 bytes base64 válidos o es todo ceros. |

Ningún pánico cruza la frontera JNI. Las llamadas a `EngineCallbacks` se
hacen desde hilos nativos adjuntados a la JVM; una excepción Java en
`protect` cuenta como `false`, en `ownerUid` y `egressDial` como `-1`. `onState` se llama
en orden y sin el cerrojo de estado tomado, así que puede llamar a `stats()`;
**no** debe llamar a `stop()` de forma síncrona (que espera a los hilos del
motor): debe delegarlo a otro hilo.

El motor **no registra** direcciones, puertos, nombres ni UID: solo
contadores y causas fijas.

## `configJson`

Objeto JSON estricto: cualquier campo desconocido, en cualquier nivel, es
un error (`invalid-config:json`).

```json
{
  "generation": 12,
  "mode": "BLOCK | TOR | VPN",
  "mtu": 1280,
  "tun": {
    "ipv4": "10.111.0.2",
    "ipv6": "fd75:6e62:6f75::2",
    "dns_v4": "10.111.0.53",
    "dns_v6": "fd75:6e62:6f75::53"
  },
  "state_dir": "/data/user/0/<app>/files/tor",
  "cache_dir": "/data/user/0/<app>/cache/tor",
  "wireguard": {
    "private_key": "<base64 32 bytes>",
    "addresses": ["10.66.0.2/32"],
    "dns": ["10.66.0.1"],
    "peers": [{
      "public_key": "<base64 32 bytes>",
      "preshared_key": "<base64 32 bytes> | null",
      "endpoint": "198.51.100.7:51820",
      "allowed_ips": ["0.0.0.0/0", "::/0"],
      "persistent_keepalive": 0
    }],
    "verify_dns_name": "example.com"
  },
  "tor": {
    "bridges": ["<línea de puente>"],
    "isolate_by_uid": true,
    "egress": "network",
    "verify_target": "check.torproject.org:443"
  },
  "timeouts": { "handshake_s": 15, "verify_s": 15, "bootstrap_s": 180 },
  "low_memory": false
}
```

| Campo | Reglas |
|---|---|
| `generation` | Obligatorio, `u64`. Sin él, la generación notificada es `0`. |
| `mode` | Obligatorio: `"BLOCK"`, `"TOR"` o `"VPN"`, en mayúsculas. Cualquier otro valor → `invalid-config:mode`. |
| `mtu` | Opcional, 1280–9000 (por defecto 1280). |
| `tun` | Obligatorio en TOR y VPN. Cuatro direcciones literales, de la familia correcta. `dns_v4`/`dns_v6` son el **resolvedor virtual**: el servicio debe anunciarlos como DNS de la VPN. Las del ejemplo son las de referencia (pruebas y documentación); el túnel elige unas al azar en cada proceso (`TunAddresses`: ULA `fdXX:XXXX:XXXX::/48` de RFC 4193 y una `10.A.B.0/24` con `A` entre 16 y 254), para que los SYN de DNS sobre TLS que el sistema aún envía hacia ellas cuando la VPN cae no identifiquen Unbound OS ni el teléfono. |
| `state_dir`, `cache_dir` | Obligatorios en TOR; rutas absolutas. El motor los crea si no existen. |
| `wireguard` | Obligatorio en VPN. Exactamente **un** par. `endpoint` debe ser una **IP literal** con puerto ≠ 0 (no se resuelven nombres fuera del túnel). `addresses` 1–8 CIDR (se usa la primera de cada familia); `dns` 1–8 direcciones, y debe haber una dirección de la familia del primer DNS (la sonda sale desde ella); el DNS de las apps usa el primero de cada familia; `allowed_ips` no vacío; `verify_dns_name` es un nombre DNS válido. Claves de 32 bytes, la privada distinta de cero. |
| `tor` | Obligatorio en TOR. `bridges` admite hasta 64 líneas; `isolate_by_uid` vale `true` por defecto; `verify_target` es `host:puerto`. `egress` (opcional): `"network"` (por defecto) o `"mesh"`: cada conexión de Arti la pide a `EngineCallbacks.egressDial` y ninguna sale por la red; sin pasarela, falla. `"mesh"` con puentes → `invalid-config:tor.egress`, igual que cualquier otro valor. |
| `low_memory` | Opcional, `false` por defecto. Perfil para teléfonos de 2–3 GB: en Tor, cuota de memoria de Arti de 48 MiB (vuelve a 36 MiB al liberar) y como máximo 256 flujos TCP simultáneos en vez de 2048. El servicio lo activa si `ActivityManager.isLowRamDevice()` o la RAM total es ≤ 3 GB. |
| `timeouts` | **Extensión** opcional (no estaba en el contrato original): segundos 1–600. |

Las secciones de los otros modos pueden venir (se validan como estructura)
pero se ignoran. Las claves privadas se guardan en `Zeroizing` y no aparecen
en `Debug`.

## Estados y causas

Los estados y sus códigos son los de `NativeEngine.java`. Transiciones
aceptadas: `BLOCKED → CONNECTING → VERIFYING → READY_*` y cualquier estado →
`BLOCKED`. Un READY solo se acepta para la **generación vigente** del
proceso (NET-08); si llega tarde se notifica `BLOCKED superseded`. Un
`start` con una generación más antigua que la última vista arranca en
BLOCK con `stale-generation` y no abre sockets.

| Causa | Significado |
|---|---|
| `mode-block` | Modo BLOCK pedido. |
| `invalid-config:<campo>` | Configuración rechazada; se descarta todo. |
| `stale-generation` / `superseded` | Generación sustituida. |
| `handshake` → `dns-probe` → `verified` | Progreso VPN. |
| `handshake-timeout`, `verify-timeout`, `verify-config`, `wg-expired`, `protect-failed`, `socket-error` | Fallos VPN. |
| `wg-no-reply` | En READY_VPN, la sonda DNS de vida no obtuvo respuesta en `liveness_probe` (15 s); se lanza tras `silence` (5 s) enviando sin recibir nada, o con tráfico saliente y la última prueba de vida de hace más de `liveness` (30 s), como la comprobación de conectividad de Mullvad sobre gotatun. |
| `bootstrap NN%` → `tor-probe` → `verified` | Progreso Tor. |
| `bootstrap-timeout`, `bootstrap-failed`, `verify-failed`, `verify-timeout`, `verify-config`, `tor-init`, `tor-config`, `tor-storage`, `tor-runtime` | Fallos Tor. |
| `tor-clock` | La fecha del teléfono está mal y Tor no puede arrancar así. Dos señales: el reloj marca más de un día antes de la compilación del motor (`tor::clock`, suelo `FLOOR_SECS` o `SOURCE_DATE_EPOCH`: seguro, y es el único aviso posible con el reloj atrasado, porque los certificados de los relés solo caducan y el saludo sale bien), o Arti declara `BlockageKind::ClockSkewed` (reloj adelantado: los certificados de los relés aparecen caducados y su hora en NETINFO lo explica; Arti lo declara tras 60 s y 6 intentos, y el motor corta el arranque en ese momento). Con el reloj por debajo del suelo, el arranque tiene 60 s en vez de `bootstrap_s`. Sustituye a `bootstrap-timeout`/`bootstrap-failed`, porque es algo que la persona puede arreglar. |
| `pt-unsupported` | Un puente usa un transporte que no se ejecuta en proceso (meek…): no se conecta sin él. |
| `bridges-locked`, `bridges-expired`, `bridges-lost` | No los emite el motor, sino el controlador (`unbound_policy::bridges`): la persona usaba puentes y ahora no se pueden leer, vencieron con su paquete o no están. No se arranca Tor sin ellos. |
| `pt-unavailable` | Hay un puente con transporte pero `libunboundpt.so` no está en la APK (compilada sin Go). |
| `pt-start`, `pt-config`, `pt-random` | La biblioteca de transportes no arrancó (configuración rechazada, sin SOCKS en loopback o sin aleatoriedad). |
| `network-changed` | `networkChanged()`; le sigue un intento nuevo. |
| `tun-error` | Error de lectura irrecuperable en el descriptor. |

Tras un fallo el motor se queda en BLOCKED; los reintentos con espera
exponencial los decide el controlador del servicio. `unbound_policy::Backoff`
calcula exactamente lo mismo que `core/Backoff.java` (misma fórmula, mismo
redondeo, misma espera para el mismo número aleatorio): la Java es la que se
distribuye y por eso es la referencia.

## Estadísticas (`stats`)

```json
{"mode":"TOR","state":"READY_TOR","generation":12,
 "packets_in":0,"packets_out":0,"bytes_in":0,"bytes_out":0,
 "dropped_by_policy":0,"dropped_udp":0,"dropped_icmp":0,"dropped_overflow":0,
 "dns_queries":0,"flows_active":0,"protect_failures":0,
 "per_app_isolation":true,"last_cause":"verified"}
```

Cada paquete descartado suma en **un** contador: `dropped_icmp` (ICMP),
`dropped_udp` (UDP genérico, QUIC y STUN, también antes de READY),
`dropped_by_policy` (TCP y DNS al resolvedor virtual antes de READY,
paquetes mal formados, IPv6 sin dirección WireGuard, destinos fuera de
`allowed_ips`, otros protocolos) y `dropped_overflow` (colas llenas). El
contador se elige por la clase del paquete, no por el motivo.
`per_app_isolation` solo es `true` en Tor con `isolate_by_uid` y mientras
**todas** las atribuciones de UID hayan funcionado.

## Modo VPN (WireGuard)

- Un socket UDP (`socket2`) por intento. `protect(fd)` se llama **antes**
  de `connect` y del primer envío; si devuelve `false` se cierra el socket
  y se notifica `BLOCKED protect-failed`.
- `CONNECTING handshake` hasta completar el handshake; `VERIFYING dns-probe`:
  consulta A real de `verify_dns_name` por el túnel al primer DNS de
  WireGuard, con la dirección WireGuard como origen, reintentada cada 2 s
  con id nuevo; solo una respuesta válida (mismo id, misma pregunta,
  `NOERROR`) da `READY_VPN`.
- Antes de READY ningún paquete de aplicación entra en el túnel.
- Traducción de direcciones sin estado: las apps usan las direcciones de la
  TUN y el túnel las de WireGuard. Saliente: origen TUN → dirección WG de la
  misma familia; DNS al resolvedor virtual → DNS de WireGuard. Entrante: lo
  inverso. Sumas de verificación ajustadas de forma incremental (RFC 1624).
  `allowed_ips` se aplica en ambos sentidos.
- IPv6 solo si WireGuard tiene dirección IPv6. ICMP se descarta en ambos
  sentidos.

## Modo TOR (Arti)

- `arti-client 0.49` con tokio, rustls (proveedor `ring`), static-sqlite,
  compression, onion-service-client, bridge-client y pt-client.
- **Transportes conectables** (`src/tor/pt.rs` + `net/pt`, Go): obfs4,
  webtunnel y snowflake con lyrebird (versión fijada en `net/pt/go.mod`) dentro del
  proceso, en `libunboundpt.so`, que se carga con
  `dlopen` solo si hay puentes con transporte. Arti lo usa como transporte
  *no gestionado* (`proxy_addr`): un SOCKS5 en 127.0.0.1 que exige un
  secreto (32 octetos aleatorios) y solo conecta con las direcciones de los
  puentes configurados, así que otra app no puede usarlo para salir sin VPN.
  Los argumentos reales (`cert`, `url`…) no pasan por Arti: su línea se
  reescribe a `<transporte> IP:puerto HUELLA unbound=<secreto>.<id>`, con `id`
  derivado de transporte, dirección y huella (no de la posición) y puentes
  repetidos eliminados.
- **La línea que ve Arti no cambia entre arranques.** Arti guarda los
  puentes con sus argumentos en `guards.json` y da por caído, sin remedio,
  uno cuyos argumentos cambian: con un secreto nuevo en cada arranque, el
  segundo arranque decía «bootstrap 100 %» con la caché y nunca construía un
  circuito de salida (*No usable guards. Rejected 4/4 as down*). Por eso el
  secreto se genera una vez y se guarda en `<state_dir>/unbound-pt-secret`
  (0600, almacenamiento privado de la app); si falta o está corrupto se crea
  otro y se borra `state/guards.json` para que Arti vuelva a elegir.
- **Sonda con puentes:** si falla, se reintenta con el mismo cliente Tor
  durante 300 s (pausa de 2 s) antes de pasar a `BLOCKED`; sin puentes, un
  fallo bloquea como antes. Con puentes nuevos Arti tarda en tener
  descriptores utilizables y rehacer el cliente lo devolvía al principio.
  Cada socket de Go pasa por `protect(fd)` antes de `connect` y solo puede ir
  al destino de su puente. meek da `pt-unsupported`.
- **webtunnel** va por HTTPS a un sitio web normal; la dirección de su línea
  es de relleno. Si no trae `addr=IP:puerto` hay que resolver el nombre del
  sitio, y Go no lo hace: lo pide a Java (`EngineCallbacks.resolve`), que
  pregunta al DNS de la red física con `Network.getAllByName`. Solo se pregunta
  por el nombre de un puente configurado. Se descartan respuestas inservibles
  (bucle local, multidifusión, enlace local) y se prueban ocho como mucho. El
  cliente oficial imita el saludo TLS de un navegador al azar; uTLS 1.8.2 a
  veces ofrece una curva sin su clave y aborta, y solo ese error se reintenta.
- **snowflake** llega al puente a través de voluntarios: pide uno a un
  intermediario, escondido tras una web corriente (`fronts`), averigua su
  propia dirección con STUN y abre con él un canal WebRTC (DTLS sobre UDP). La
  dirección de su línea también es de relleno.
  - *Nada sale sin `protect()`.* Su biblioteca abre sus propios sockets e
    ignora los que se le dan, así que se usa lo único que sí respeta: su opción
    de proxy SOCKS5. El proxy es nuestro, vive dentro del proceso
    (`shim/relay.go`) y cada socket que abre pasa por `protect(fd)`. Solo
    conecta por TCP con las webs de la línea, solo acepta datagramas de sockets
    del propio proceso y no los envía a direcciones privadas.
  - *DNS.* La biblioteca pregunta en claro a 1.1.1.1. Esas preguntas no salen:
    el proxy las contesta con el DNS de la red física, y solo si son por un
    servidor STUN de la línea.
  - *Argumentos.* Con una línea incompleta la biblioteca termina el proceso
    (`log.Fatal`), así que se comprueba todo antes y lo desconocido se
    rechaza. `sqsqueue` (colas de Amazon) no usa el proxy y no se admite; en
    lugar del SDK de Amazon se enlazan módulos vacíos (`pt/stub/`), 3,3 MB
    menos.
  - *Arti solo espera 10 s* a un puente (`tor-chanmgr`, sin opción) y encontrar
    un voluntario puede costar más. La búsqueda no se cancela cuando Arti se
    va: su siguiente intento recoge lo que haya. Si nadie la recoge en 2
    minutos, se cierra.
- **Parar no espera a la red**: cancela conexiones a medio abrir y consultas.
  Los transportes son uno por proceso; un motor que termina tarde no para los
  del siguiente ni le quita `protect`.
- Runtime compuesto: todo socket TCP de Arti se crea con `socket2`, pasa
  por `protect(fd)` y luego se conecta; UDP denegado.
- Pila TCP/IP de usuario (`ipstack`) para los flujos TCP; cada flujo se
  conecta con `connect_with_prefs`.
- **DNS virtual** en `tun.dns_v4`/`dns_v6` (UDP y TCP): A → IP ficticia de
  198.18.0.0/15 (TTL 30 s, tabla acotada a 16384 nombres con reciclado);
  AAAA y otros tipos → `NOERROR` sin respuestas. Un flujo hacia una IP
  ficticia se conecta **por nombre** (resolución remota en el nodo de
  salida). Una IP ficticia desconocida se rechaza. DNS a cualquier otro
  servidor es UDP genérico y se descarta.
- UDP, QUIC, STUN e ICMP: descartados y contados.
- Salida por la malla (`egress` `mesh`): el proveedor TCP de Arti llama a
  `egressDial(ip, port)` en vez de abrir un socket; el descriptor que vuelve
  es un socket local unido con la pasarela. Ese teléfono no hace de pasarela
  (un solo salto).
- Aislamiento: con `isolate_by_uid`, `ownerUid()` por flujo nuevo y un
  `IsolationToken` por UID; si devuelve `-1`, token compartido
  «sin atribuir» y `per_app_isolation:false` desde ese momento.
- `fs-mistrust` desactivado: los directorios están en el almacenamiento
  privado de la app, que Android aísla por UID/SELinux, y sus comprobaciones
  fallan con la jerarquía de `/data`.

## Lógica de control (`NativeCore`)

Clase `com.neomambi.unbound.tunnel.core.NativeCore`, misma biblioteca
(`src/jni_core.rs`, sin `unsafe`). Las clases Java `Native*` de
`apps/tunnel/.../core/` la envuelven con la misma API que las Java; `Core`
elige entre las dos (`Core.USE_NATIVE`, hoy `false`).

| Método | Comportamiento |
|---|---|
| `long ctlNew()` / `void ctlFree(long)` | Crea o libera un `TunnelController` en el registro. |
| `void ctlStart(long, Env, DoubleSupplier, int mode, boolean up)`, `ctlSetMode(…, int)` | `start`/`setMode`. |
| `void ctlEvent(long, Env, DoubleSupplier, int ev)` | Red disponible/perdida/cambiada, revocación, reintento, motor muerto (`EV_*`). |
| `void ctlEngineState(long, Env, DoubleSupplier, long gen, int state, String cause)` | `onEngineState`. |
| `long ctlLong(long, int field)` / `String ctlText(long, int field)` | Lectura del estado (`F_*`). |
| `long backoffDelay(int attempt, double r)` | Espera del intento `attempt` con el aleatorio `r`. |
| `String engineConfigTor(…)`, `String engineConfigVpn(…)` | JSON del motor, idéntico al de `EngineConfig`. |
| `String[] bundleVerify(byte[] raw, String[] ids, byte[][] keys, long now)` | Verificación de un paquete firmado; resultado codificado que `NativeConfigBundle` convierte en `ConfigBundle` o `BundleException`. |
| `Object[] bundleParseTrustedKeys(String[])` | Pares id / clave DER de las entradas `id:base64` válidas (P-256); `null` si una entrada es nula (`NullPointerException` en Java). |
| `int procNetFind(…)`, `int procNetLookup(String root, int proto, byte[] local, int lport, byte[] remote, int rport)`, `byte[] procNetAddress(String)`, `long procNetPort(String)` | Atribución por `/proc/net`. |
| `String describeCause(String)`, `String describeWithLastFailure(int, String, String)` | Texto de estado de la notificación. |

- Cada entrada pasa por la política de errores de `jni` y por
  `catch_unwind`: un pánico o un error es una excepción Java, nunca un
  aborto. Una excepción lanzada por el `Env` o la fuente aleatoria sigue su
  camino hasta quien llamó, como en Java. Un argumento nulo es
  `NullPointerException`.
- El `Env` y la fuente aleatoria se pasan en cada llamada y se invocan en el
  mismo hilo: no se guardan referencias globales ni `JNIEnv`. El cerrojo de
  cada controlador es reentrante, así que el `Env` puede leer el estado
  desde `onStateChanged`.
- Con la feature `diagnostics` (solo para las pruebas en el anfitrión;
  `build-android.sh` comprueba que no llegue a la APK) se exportan además
  las primitivas de Java que el puerto reproduce (`NativeDiagnostics`).

## Pruebas

```sh
cargo test -p unbound-net                 # unidad + integración en el anfitrión
cargo test -p unbound-net -- --ignored    # arranque real de Tor (red pública)
```

- `tests/block.rs`: BLOCK, configuración inválida, generación antigua,
  descriptor TUN real (socketpair) que no se cierra y `stop` < 5 s.
- `tests/tor_path.rs`: camino Tor con un motor simulado.
- `tests/wireguard.rs`: WireGuard de extremo a extremo contra un par
  gotatun en proceso sobre UDP de loopback.
- `tests/mesh_egress.rs`: pasarela de la malla con un motor simulado
  (solo relés, solo en READY_TOR, no si sale por la malla, socket protegido,
  corte al parar).
- `tests/tor_live.rs` (`#[ignore]`): arranque contra la red Tor real.
- `tests/mesh_egress_live.rs` (`#[ignore]`): un motor sin red propia arranca
  Tor desde cero solo a través de otro que hace de pasarela, primero por un
  socket directo y después por las tramas cifradas de `unbound-mesh`
  (dependencia solo de pruebas).
