# Estado de verificación (sustituye al §15)

**Fecha:** 13 de diciembre de 2026 · **Revisión de la especificación:** 0.2

Regla de lectura: **verificado** significa ejecutado con el resultado indicado y evidencia
guardada. Lo que solo compila, o se comprobó por inspección, figura como tal. Nada de esto valida
el uso con personas expuestas.

## 1. Pruebas automáticas (host)

| Conjunto | Resultado | Comando |
|---|---|---|
| Modelo de referencia (§10) | 7/7 | `python3 -I tests/modelo/modelo.py` |
| Máquina de estados, espera, paquetes firmados, configuración del motor, dueño de conexiones en `/proc/net` (Java) | 31/31 | `cd apps && ./gradlew :tunnel:testDebugUnitTest` |
| Núcleo de malla: vectores Noise oficiales, interoperabilidad con freedom-mesh (bytes idénticos), escenarios MESH | 51/51 | `cd apps && ./gradlew :meshcore:test` |
| Motor Rust (política, configuración, perfil de poca memoria, WireGuard de extremo a extremo en proceso, Tor simulado) | 95/95 (2 ignoradas: requieren red) | `cd net && cargo test --workspace` |
| `cargo clippy --workspace --all-targets -- -D warnings` | sin avisos | |
| Fuzzing del clasificador de paquetes | 60 s, 10,5 M entradas, sin fallos | `cargo +nightly fuzz run classify` |
| Tor real desde el host (`tor_live`) | arranque 30 s; todos los sockets por `protect()`; con `protect=false` no arranca | `cargo test -- --ignored tor_live` |
| Detector de fugas | 8/8 | `python3 -I tests/lab/test_leakcheck.py` |
| Interfaz en Rust (Parte II): núcleo `unbound-ui`, motor de colocación contra Compose (3.225 casos del oráculo, 177 pruebas portadas de androidx), puente JNI, apps UI-1 y APP-1 a APP-4 (lista de 10 000 pares, conversación con campo de texto), APP-5 (lanzador con el orden y la búsqueda de Launcher3), APP-6 (cambio de modo con confirmación e importación de paquetes firmados), APP-7 (pantallas de la malla) y APP-8 (asistente de primera ejecución y malla local en Ajustes) | todas pasan; ver `docs/RUST-NATIVO.md` | `cd rust && cargo test -p unbound-ui -p unbound-ui-layout -p unbound-ui-android -p unbound-app-counter -p unbound-app-settings -p unbound-app-appearance -p unbound-app-peers -p unbound-app-chat -p unbound-app-launcher -p unbound-app-mesh` |
| Codificador QR en Rust (`unbound-qr`, port de ZXing 3.5.4) frente a ZXing | 55 + 2 en Rust; las 278 matrices de referencia idénticas a ZXing en la JVM (`QrGoldenTest`), y además 35.520 casos al azar y en los bordes de capacidad comparados aparte | `cd rust && cargo test -p unbound-qr`; `cd apps && ./gradlew :mesh:testDebugUnitTest` |
| Lector QR en Rust (`unbound-qr`, port de `QRCodeReader` de ZXing 3.5.4) frente a ZXing | 123 pruebas unitarias (las de ZXing para lo portado y cruzadas con el codificador); 1.388 lecturas de referencia en el repositorio (347 imágenes de ZXing y sintéticas, giradas 0/90/180/270°) idénticas a ZXing en la JVM, fallos incluidos; 1.936 con el corpus completo; 27 juegos de caracteres contra la JVM | `cd rust && cargo test -p unbound-qr`; `UNBOUND_QR_CORPUS=<dir> cargo test -p unbound-qr --test decode_golden` (ver `rust/qr/tools/decode-corpus.sh`) |
| Textos de las apps Java de Ajustes y de la malla (retiradas el 2026-12-15) en las apps en Rust, uno a uno contra una copia fija de sus `strings.xml` | 4/4; la prueba falla si cambia un carácter (comprobado) | `cd rust && cargo test -p unbound-app-settings -p unbound-app-mesh --test java_texts` |
| Anfitrión Java de la interfaz, textos de estado y formato de estado compartidos con Rust | todas pasan | `cd apps && ./gradlew :uihost:testDebugUnitTest :common:testDebugUnitTest :ui-settings:testDebugUnitTest :mesh:testDebugUnitTest` |

## 2. Emulador (Android 15, `google_apis` arm64, Android Emulator 37.2, Mac Apple Silicon)

Canal "aplicación complementaria" (§3): apps debug sobre Android de fábrica, túnel como
propietario del dispositivo y VPN permanente con bloqueo, igual que la ROM la impondrá.

| Caso | Resultado | Evidencia |
|---|---|---|
| Control negativo sin Unbound (§13) | **FAIL esperado**: 10 fugas (etiqueta en DNS a 8.8.8.8, TCP directo) | `out/sessions/CONTROL-sinwifi-*` |
| Validez de la captura | Con Wi-Fi activo la captura **no** ve el tráfico Wi-Fi (netsim/virtio-wifi): PASS falso. Corregido: sesiones sin Wi-Fi y comprobación de redes. Ver LABORATORIO §3 | `out/sessions/CONTROL-wifi-*` |
| Bloqueo desde el arranque: `tun0` 10.111.0.2 y `fd75:6e62:6f75::2`, `always_on_vpn_lockdown=1`, `no_config_vpn` | verificado tras reinicio | `out/sessions/PROTEGIDO-*` |
| NET-01 en modo bloqueo (arranque en frío + reinicio dentro de la captura) | **PASS**, 0 fugas | ídem, 9.089 paquetes |
| Tor (Arti) en el emulador: `READY_TOR` verificado y sonda por Tor | **PASS**, 0 fugas | ídem |
| VPN WireGuard contra servidor de laboratorio (Docker): paquete firmado importado, `CONNECTING → VERIFYING → READY_VPN`, sonda | **PASS**, 0 fugas; 356 paquetes solo a `10.0.2.2:51820/udp`; 13 ICMP «puerto inalcanzable» del núcleo sobre ese flujo, clasificados aparte | `out/sessions/VPN-*` |
| MESH-01 A → B → C (simulador de enlaces, nunca A–C) | **PASS**: `RELAY_ACCEPTED` en A, B conserva el sobre tras reiniciar, C recibe una sola vez, `DELIVERED` en A por el recibo vía B, 0 tramas A–C | `out/mesh/<fecha>/` |
| UnboundMesh de distribución sin `INTERNET` | verificado (`aapt2 dump permissions`) | |
| NET-05 puentes obfs4 tras el arreglo de la muestra de guardas de Arti (§ puentes): puentes reales, puentes inalcanzables y de nuevo reales en el mismo dispositivo | **PASS** las tres: reales 2.762 paquetes, `READY_TOR`, 0 fugas; inalcanzables (192.0.2.11–14) 656 paquetes, solo SYN a esos cuatro puentes, `BLOCKED bootstrap-timeout`, 0 fugas; reales otra vez 3.045 paquetes, `READY_TOR`, 0 fugas (antes del arreglo Arti seguía usando la muestra vieja). Repetido con la lógica de control en Rust (predeterminada): con los puentes inalcanzables, `BLOCKED gen=3 causa=verify-timeout` al agotar los 300 s de verificación, 1.223 paquetes, solo SYN a los cuatro puentes y las excepciones del sistema ya conocidas, 0 fugas | capturas del ensayo de puentes en `tests/lab/out/` |
| Cambio de modo desde la pantalla en Rust con captura (`UI=rust tests/lab/trial-protected.sh`): bloqueo, NET-01, Tor hasta `READY_TOR`, sonda por Tor y vuelta al bloqueo, tocando la opción y confirmando | **PASS**, 0 fugas en 16.511 paquetes; cada cambio, exactamente un `setMode` aceptado de esa app (registro `UnboundControl`) | `out/sessions/emulator-5560/` |
| Importar un paquete firmado desde la pantalla en Rust, con el selector del sistema, frente a Compose y la app Java | **PASS** 112/112: mismo aviso y una sola importación por documento leído (registro de auditoría del túnel); tras rotar y tras la muerte del proceso con el selector delante, el documento se importa una vez | `tests/ui/results/e2e-import-*` |
| Lanzador opcional en Rust (APP-5) como Inicio, frente a la referencia en Compose con las clases de Launcher3 | **PASS** 58/58: mismo orden y mismas 67 búsquedas que Launcher3, favoritas, atrás, Inicio, instalar y desinstalar; tras dos caídas Android ofrece otro lanzador. Port de Launcher3 contra el Java original en 8 idiomas: 0 diferencias sin explicar | `tests/ui/results/e2e-launcher-*`, `tests/reference/launcher-oracle/results/summary.json` |
| Perfil de trabajo con el lanzador en Rust (R-04), frente a la referencia en Compose | **PASS** 28/28, 0 diferencias A/B: perfil creado con el lanzador abierto, pausado, reanudado y quitado; apps anunciadas con el perfil y «Se inhabilitó …» en pausa, como Launcher3; abrir una la lanza en el perfil. Encontró que ninguno de los dos anunciaba el perfil (corregido) | `tests/ui/results/e2e-profiles-*` |
| NET-02 y R-10 con captura (`tests/lab/trial-kill.sh`): malla en marcha, Tor, sonda continua 300 s (47 rondas y un flujo TCP abierto por Tor con la etiqueta, 1.445 escrituras); se mata el proceso del túnel (SIGKILL, como el sistema sin memoria), se intenta pararlo y otra app de VPN intenta quitarle la VPN | **PASS**, 0 fugas en 4.089 paquetes. Tras el SIGKILL, su vigía lo rearranca al momento y vuelve a READY_TOR a los 4,0 s (en otra pasada, 16,9 s: la primera verificación por Tor falló y la segunda generación conectó en 2 s); el bloqueo sigue activo todo el tiempo; `force-stop` y `am crash` no tienen efecto (en el laboratorio es propietaria del dispositivo); el diálogo de VPN de la otra app se abre y se cierra solo, y la VPN sigue siendo del túnel sin revocación; la malla, el mismo proceso de principio a fin; la sonda resuelve en 47 de 47 rondas y conecta en 46 de 47 |
| NET-07 con captura (`tests/lab/trial-clock.sh`): Tor con la fecha del teléfono 730 días adelantada o atrasada, hora automática desactivada; luego se corrige | **PASS** en los dos sentidos, 0 fugas (2.604 y 2.511 paquetes). Bloquea con `tor-clock`, nunca READY con la hora mal: adelantada, a los 65 s (Arti lo declara: «Clock is fast by around 1 year 11 months», 53 observaciones, confianza alta); atrasada, a los 61 s (el reloj está por debajo del suelo del motor). Antes de este arreglo bloqueaba con `bootstrap-timeout` a los 180 s. La pantalla de estado en Rust lo explica: «La fecha y la hora del teléfono no son correctas y Tor no puede conectar así. Corrígelas en los ajustes del sistema.» Con la hora corregida, READY_TOR a los 3,6–7 s sin tocar nada |
| NET-03 con captura (`tests/lab/trial-netflap.sh`): Tor y sonda continua (330 s, un flujo TCP abierto por Tor con la etiqueta); 30 cortes de los datos móviles, la única red (3 s sin red, 5 s con ella) | **PASS**, 0 fugas en 6.155 paquetes. Cada corte da BLOCKED `sin red` y, al volver la red, CONNECTING → VERIFYING → READY_TOR: 30 de 30, la última 2 s después del último corte. Tras él, la sonda resuelve y conecta por el túnel en 7 de 7 y 8 de 8 intentos; los 6 fallos de la sonda (3 de DNS y 3 de TCP en 27 rondas) caen todos en plena serie de cortes, sin salir nada por fuera |
| NET-04 con captura (`tests/lab/trial-dns.sh`): Tor con el DNS privado del sistema en modo estricto (`dns.google`); la sonda prueba el DNS del sistema, DNS directo por IPv4 e IPv6, DNS sobre HTTPS desde la app (Cloudflare), QUIC (UDP 443) por IPv4 e IPv6 y STUN como WebRTC (`stun.l.google.com:19302`), además del host de prueba | **PASS**, 0 fugas en 1.168 paquetes; ningún paquete a los destinos que solo usa la sonda (`leakcheck.py --forbid`: Cloudflare y el puerto 53 de Google), porque el DoH va cifrado y la etiqueta no se vería. El DoH de la app responde HTTP 200 por Tor; el UDP de las apps no sale. El DNS privado de la red VPN valida `dns.google` dentro del túnel (`198.18.0.3:853`, dirección virtual de Tor). La validación del de la red física (DoT y DoH a 8.8.8.8 y 8.8.4.4) es del sistema, exenta del bloqueo, y acaba antes de la sonda: durante ella solo sale el cierre de esa conexión QUIC | `out/trials/net04-20261214` |
| NET-08 con captura (`tests/lab/trial-generations.sh`): cambios de modo con avisos tardíos del motor entregados por el mismo camino que los reales (`LabControlActivity`, solo debug): READY_TOR de la generación de Tor tras pasar a bloqueo, READY_TOR de una generación anterior y de una futura durante la conexión, y 20 cambios Tor/bloqueo seguidos sin esperar al motor | **PASS**, 0 fugas en 15.104 paquetes. Los cuatro avisos inyectados se descartan (registro `aviso descartado`) y el estado no se mueve: en bloqueo sigue BLOCKED, y durante la conexión, VERIFYING. Solo dos READY_TOR, los dos de la generación vigente y tras su VERIFYING (2 y 13, la del último de los 20 cambios); ninguna generación superada activa nada. En bloqueo la sonda no conecta a nada | `out/trials/net08-20261214` |
| NET-06 con captura (`tests/lab/trial-users.sh`): en bloqueo, la sonda del usuario principal (también ligada a la red física) y la creación de un usuario secundario, un perfil de trabajo, uno clonado y el espacio privado | **PASS**, 0 fugas: la sonda no sale (`bound_physical`: `SocketException`) y el sistema rechaza los cuatro (`no_add_user`, `no_add_managed_profile`, `no_add_clone_profile`, `no_add_private_profile` en el usuario 0). El control sin el arreglo **falla**: el usuario secundario se crea, no tiene túnel y su sonda resuelve por fuera (14 fugas, la etiqueta en DNS en claro) | `out/trials/net06-20261214`, `out/trials/net06-control-20261214` |
| NET-05 VPN con captura (`tests/lab/trial-endpoint.sh`): READY_VPN contra el WireGuard de laboratorio, sonda continua (rondas y un flujo TCP abierto por la VPN) y, a los 40 s, una regla de iptables en el contenedor tira todo lo que llega al extremo durante 166 s, mientras el servidor sigue enviando lo que tenía en curso | **PASS**, 0 fugas en 11.004 paquetes: todo a `10.0.2.2:51820/udp`. Sale de READY_VPN a los 20,6 s con `wg-no-reply` y la notificación «El servidor VPN no responde; puede que la red lo bloquee. Se reintentará.»; el modo pedido sigue siendo VPN, nunca READY_TOR, reintentos cada ~17 s; READY_VPN 5,7 s después de quitar la regla, sin tocar nada. Antes del corte el flujo TCP se abre y el DNS directo contesta 6 de 6; durante el corte, 0 de 7; después, 27 de 27. Antes de este arreglo seguía en READY_VPN («Protegido») 291 s sin que saliera nada, hasta que caducó la sesión de WireGuard (`wg-expired`), y sin TCP por la VPN de laboratorio (suma de verificación de Docker Desktop, ver LABORATORIO.md) | `out/trials/net05-vpn-20261215` |
| DNS privado del sistema desactivado por defecto, con captura (`tests/lab/trial-privdns.sh`): Tor, sonda y dos SIGKILL del túnel; dos pasadas, cada una con los ajustes borrados como en un teléfono recién instalado y dos arranques. Control: el túnel sin `WRITE_SECURE_SETTINGS`, modo «Automático» de fábrica. Arreglo: con el permiso, como en la ROM | **PASS**. Control, desde el segundo arranque: 13 paquetes de DNS sobre TLS (al DNS de la red, `10.0.2.3:853`, y a las direcciones internas del túnel tras caer) y la consulta `*-dnsotls-ds.metric.gstatic.com`; 25 desde el primero. Arreglo: el túnel escribe `private_dns_default_mode=off` en el primer arranque (`LOCKED_BOOT_COMPLETED`) y deja `private_dns_mode` sin tocar; **0 paquetes al 853** y ninguna consulta `dnsotls` desde el primer arranque, 0 fugas en 1.448 paquetes, READY_TOR tras cada SIGKILL | `out/trials/privdns-20261215T122641Z` |
| Una app ajena firmada con otra clave intenta administrar Unbound (R-05), con la lógica de control del túnel en Rust | **PASS** 16/16: sin `CONTROL`; enlazar el túnel o la malla y abrir el consentimiento VPN, `SecurityException`; el receptor de arranque ignora lo que no envía el sistema; con el binder filtrado, `setMode` rechazado sin llegar a la lógica; no se instala una app que ocupa el nombre del permiso (`tests/ui/e2e_r05.py`) |
| Asistente de primera ejecución y malla local de Ajustes en Rust (APP-8) frente a Compose y a la app Java, con el consentimiento VPN real del sistema | **PASS** 64/64: Tor preseleccionado, la elección tras rotar, rechazar el consentimiento avisa y no cambia nada, aceptarlo pide exactamente un `setMode` del modo elegido y no vuelve el asistente; el resumen de la malla y abrir la app de mensajes. Encontró que la app Java abría dos consentimientos con dos toques (corregido) | `tests/ui/results/e2e-setup-*` |
| Pantallas de la malla en Rust (APP-7) frente a Compose y a la app Java, contra el servicio de malla real y un segundo nodo de malla en el Mac (simulador de enlaces) | **PASS** 147/147: tarjeta propia, QR leído con ZXing igual a la tarjeta, añadir por texto, por imagen y por una foto girada en JPEG (en Rust, con el lector portado de ZXing), conversación con entrega confirmada y respuesta, claves cambiadas, reenviar, visibilidad, borrar cola, revocar y rotación. Encontró que la conversación Java se cerraba al enviar con el adaptador de laboratorio (corregido) | `tests/ui/results/e2e-mesh-*` |
| Ajustes y malla con las pantallas en Rust como únicas (las Java retiradas): actualización desde las apps Java del commit 85fadd25 (`tests/ui/e2e_upgrade.py`) y las pruebas de APP-1, APP-6, APP-7 y APP-8 frente a Compose y a los textos fijados de las apps Java, en un emulador nuevo (`UnboundUi35`, pixel_7, preparado con `tests/ui/install.sh`: el túnel sin ser propietario del dispositivo) | **PASS**. Actualización 13/13: las entradas del lanzador no cambian (`.MainActivity` y `.MeshActivity`, ahora alias), Ajustes abre en Rust sin repetir el asistente, `OPEN_SETTINGS` abre Ajustes sin apilar pantallas, la malla conserva identidad y contactos y usa el protocolo en Rust. Estado 31/31, modo 62/62, importar 75/75, asistente 41/41, malla 90/90. `scripts/build-apks.sh` compila y comprueba las bibliotecas nativas de las tres ABI en las APK de la ROM | `tests/ui/results/e2e-{upgrade,status,mode,import,setup,mesh}-20261215*` |
| Reglas de los servicios del túnel en Rust (`net/policy/src/service.rs`): llamante permitido, nonce y cambio de modo, resultado de importar, rearranque del vigía, direcciones internas, restricciones del propietario, perfil de poca memoria, arranque, DNS privado y clave de laboratorio, con `core/ServiceRules.java` como oráculo | **PASS** en la JVM: 48/48 casos (24 por implementación, incluidos los de las cuatro pruebas Java que sustituye) y 6 diferenciales con semilla; una mutación del nonce (`<=` en lugar de `<`) hace fallar 2. Con captura en el emulador: NET-02 0 fugas en 9.716 paquetes (el vigía rearranca en 0 ms, READY_TOR en 3,0 s), NET-06 0 fugas en 296 paquetes (las cuatro creaciones de usuario o perfil rechazadas), DNS privado 0 paquetes al 853. En `UnboundUi35`: estado 31/31, modo 62/62, importar 75/75 y direcciones de `tun0` elegidas por Rust | `tests/lab/out/trials/{net02,net06}-reglas-20261215`, `privdns-20261215T220703Z`, `tests/ui/results/e2e-{status,mode,import}-20261215-*` |
| Historial de la malla en Rust (`rust/mesh/src/history.rs`, `NativeMessageLog`) con `MessageLog` (Java) como oráculo y los mismos ficheros | **PASS**: 8 pruebas en Rust y 4 en la JVM (60 secuencias de 120 operaciones comparando JSON y ficheros, lecturas cruzadas, límite de 500, revocación con acuses tardíos); quitar el olvido al revocar hace fallar 2. Actualización desde las apps Java de 85fadd25 17/17: un mensaje enviado con la app Java sigue en el historial en Rust y en la conversación; APP-7 90/90. Encontró que revocar un contacto no impedía que un acuse tardío volviera a crear su fichero (corregido en las dos) | `tests/ui/results/e2e-{upgrade,mesh}-20261215*` |
| Pantalla de estado (Java y Rust) ante la muerte del servicio de túnel | **PASS**: «Sin verificar» y reconexión con época nueva; ningún aviso atrasado devuelve «Protegido» (`tests/ui/e2e_status.py`) | `tests/ui/results/e2e-status-*` |

Las evidencias (`tests/lab/out/`) no se suben al repositorio: contienen capturas.

## 2 bis. Teléfonos antiguos: Android 8.0 y 9 con 2 GB (`default` arm64)

Nivel 3 de [DISPOSITIVOS.md](DISPOSITIVOS.md): las mismas apps con `minSdk` 26, perfil de poca
memoria y motor también para `armeabi-v7a`.

| Caso | Resultado | Evidencia |
|---|---|---|
| Validez de la captura en Android 8: el Wi-Fi del invitado sale por `eth0` (espacio de red `router`); control negativo sin Unbound con Wi-Fi conectado | **FAIL esperado**, 14 fugas (DNS a 8.8.8.8, TCP y UDP directos) | `out/sessions/emulator-5572` (control) |
| Android 8, 2 GB: bloqueo desde el arranque, NET-01 en bloqueo y sonda por Tor con `perfil lite` | **PASS**, 0 fugas, 233 paquetes; relés de Tor visibles en la captura | `out/sessions/emulator-5570` |
| Memoria en `READY_TOR` (Android 8, 2 GB) | túnel ≈ 33 MB de PSS; malla ≈ 23 MB | `dumpsys meminfo` |
| Aislamiento por app vía `/proc/net` (Android 8 y 9) | conexiones de la sonda atribuidas a su UID; `per_app_isolation=true` en 9 de 9 vueltas con registro | registro debug `atribuido`/`sin atribuir` |
| UnboundSettings y UnboundMesh en Android 8 | arrancan sin errores; malla en primer plano | |
| Lint `minSdk` 26 (cinco módulos) | sin errores ni `NewApi` | `./gradlew lintDebug` |

### Excepciones del sistema observadas fuera del túnel (§2, auditar)

En todas las capturas protegidas aparecen consultas y conexiones del propio Android, no de apps:
validación de red de NetworkStack (`connectivitycheck.gstatic.com`, `www.google.com`) y NTP
(`time.android.com`). No llevan datos de usuario, pero identifican el sistema ante la red.
En la ROM, GrapheneOS sustituye estos servidores por los suyos. El DNS sobre TLS del modo
«Automático» (`10.0.2.3:853`, `*-dnsotls-ds.metric.gstatic.com`) ya no sale: el túnel deja el DNS
privado desactivado por defecto (decidido el 15 de diciembre de 2026). A cambio, el DNS de esos
componentes exentos va en claro hacia el DNS de la red; la persona puede elegir otro modo en Ajustes.
**Pendiente:** decidir para Unbound OS validación de red propia o desactivada y hora sin NTP en
claro.

## 3. No verificado todavía

| Área | Situación |
|---|---|
| Productos GSI (`unbound_gsi_arm64`, `_lite`, `unbound_gsi_arm_lite`) y Pixel vía el parche de `build/make` | Escritos; el parche aplica limpio sobre 17-qpr2 y `apply.sh` es idempotente. Sin compilar ni arrancar. La GSI de 32 bits es experimental (`hardened_malloc` solo admite 64 bits). |
| Motor `armeabi-v7a` | Compilado (ELF32 ARM, 8 símbolos JNI); **no ejecutado**: Apple Silicon no ejecuta ARM de 32 bits, hace falta un teléfono. |
| Compilación de la ROM (`m`), Cuttlefish, imagen del emulador | **En curso** en WSL2 (Ubuntu 24.04, portátil i5-1235U, 16 GB): fuentes sincronizadas, parches aplicados, `unbound_sdk_phone64_arm64-cur-userdebug` compilando. Una actualización de Windows reinició el equipo a mitad; se borraron las salidas a medio escribir y se relanzó. Iba por el 49 % (81.789 de 164.002 acciones de ninja) el 14 de diciembre de 2026; después el portátil dejó de responder en la red (sin ping ni SSH), así que no se sabe si siguió. Aún no arrancada. El parche de `Vpn.java` aplica limpio sobre GrapheneOS 17-qpr2 (`git apply --check`); `Android.bp`/makefiles no se han pasado por Soong. |
| SELinux propio (`products/sepolicy`) | Escrito, desactivado por defecto, sin validar. |
| OTA, firma de distribución, claves propias | Sin hacer (§7). |
| Transportes conectables | **obfs4 verificado en el emulador** (API 35, perfil lite): con los cuatro puentes obfs4 públicos de Tor Browser, `READY_TOR` en un ensayo capturado, 0 fugas, y todo el TCP de Tor hacia esos cuatro puentes y ningún otro relé. En el Mac, con red real: arranque de Tor por obfs4 en 15–18 s con estado nuevo, 1,4 s con caché, flujos en 0,5–4 s; también tras perder el secreto. **snowflake, webtunnel y meek no**: necesitan DNS fuera del túnel y quedan en `BLOCKED pt-unsupported`. Falta probarlo en una red censurada real y una forma de introducir puentes desde la interfaz (hoy solo por paquete firmado). |
| BLE real entre teléfonos e interoperabilidad con la app Neo Mambí Mesh Chat | Protocolo verificado byte a byte contra freedom-mesh; sin probar por radio. |
| Doze, permisos de dispositivos cercanos en la ROM (MESH-03), MESH-04 | Pendiente en dispositivo. |
| Perfiles de trabajo y usuarios secundarios | Canal «aplicación complementaria»: no se pueden crear (verificado, NET-06). En la ROM, una instancia del túnel por usuario: sin ensayo, hace falta la ROM. |
| Tamaño | `libunboundnet.so` ≈ 10 MB en arm64, 6,8 MB en armeabi-v7a, 11 MB en x86_64; `libunboundpt.so` (obfs4, solo se carga con puentes) ≈ 3,7 MB por ABI. APK del túnel universal ≈ 41 MB (28 MB sin obfs4), por ABI unos 11–15 MB (`-Punbound.abiSplits=true`); UnboundMesh ≈ 3–4 MB, más ≈ 1 MB por ABI con las pantallas en Rust (`libunbound_app_mesh.so`). |

## 4. Riesgos abiertos conocidos

- Sobres de malla (Noise_X) sin confidencialidad hacia adelante; destino opaco agrupable dentro
  de la misma hora; un relé no puede validar el cifrado (`apps/meshcore/EXTENSION.md`).
- Con el descubrimiento activo, el PeerID de Neo Mambí es estable (por eso es temporal y viene
  apagado). Neo Mambí exige relojes con ±2 min de diferencia.
- El anuncio BLE delata que hay un teléfono con la malla (inevitable para ser alcanzable).
- `rustls` con `ring`, sin intercambio de claves poscuántico.
- Cuando la VPN cae de golpe (proceso del túnel muerto, reinicio, paquete reemplazado), el
  resolvedor del sistema, exento del bloqueo, aún intenta DNS sobre TLS hacia las direcciones DNS
  del túnel por la red física: dos o tres SYN al puerto 853 por intento, sin datos. En la captura
  de NET-02 salen en el reinicio con que empieza el ensayo y unos segundos después del SIGKILL. No
  llevan nada de la persona; hasta ahora iban a direcciones fijas (`10.111.0.53`,
  `fd75:6e62:6f75::53`, donde `6e62:6f75` es «nbou» en ASCII) que identificaban Unbound OS ante
  quien mirase la red. **Mitigado**: el túnel elige sus direcciones internas al azar en cada
  proceso (`TunAddresses`: ULA de RFC 4193 y una `10.A.B.0/24`), solo en memoria, así que los SYN
  no dicen ni que es Unbound ni qué teléfono es. **Resuelto** después: el túnel deja el DNS
  privado del sistema desactivado por defecto (`PrivateDnsDefault`) y los SYN ya no salen (0 al
  puerto 853 en `trial-privdns.sh`, frente a 13 del control). El DNS de los componentes exentos
  del sistema va en claro hacia el DNS de la red. Con el permiso que da la firma de plataforma
  en la ROM; en el canal «aplicación complementaria» no hay forma de concederlo sin adb, y ahí
  siguen saliendo.
- Android 15 deja huérfano el servicio de VPN si su proceso muere de golpe (ver
  `GuardService`): sin el vigía, el bloqueo sigue pero el teléfono se queda sin red hasta que algo
  arranque el túnel. El vigía (proceso `:guard`, unos 18 MB de PSS) lo rearranca; si muere más
  de tres veces en un minuto, espera 30 s entre intentos con una alarma del sistema.
