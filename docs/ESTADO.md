# Estado de verificación (sustituye al §15)

**Fecha:** 13 de diciembre de 2026 · **Revisión de la especificación:** 0.2

Lo que falta y cómo retomarlo: [PENDIENTE.md](PENDIENTE.md).

Regla de lectura: **verificado** significa ejecutado con el resultado indicado y evidencia
guardada. Lo que solo compila, o se comprobó por inspección, figura como tal. Nada de esto valida
el uso con personas expuestas.

## 1. Pruebas automáticas (host)

| Conjunto | Resultado | Comando |
|---|---|---|
| Modelo de referencia (§10) | 7/7 | `python3 -I tests/modelo/modelo.py` |
| Máquina de estados, espera, paquetes firmados, configuración del motor, dueño de conexiones en `/proc/net` (Java) | 188 (1 omitida) | `cd apps && ./gradlew :tunnel:testDebugUnitTest` |
| Núcleo de malla: vectores Noise oficiales, interoperabilidad con freedom-mesh (bytes idénticos), escenarios MESH, salida por la malla por JNI (`NativeEgress`) | 149 (1 omitida) | `cd apps && ./gradlew :meshcore:test` |
| Motor Rust (política, configuración, puentes, perfil de poca memoria, WireGuard de extremo a extremo en proceso, Tor simulado) | 203/203 (3 ignoradas: requieren red) | `cd net && cargo test --workspace` |
| Transportes de Tor en Go (obfs4, webtunnel, snowflake): SOCKS5 local, `protect()`, proxy de snowflake con una red completa en proceso (intermediario, STUN, voluntario y servidor) y, si `protect()` falla, ningún paquete | 36/36 con el detector de carreras; 20 s de fuzzing sin fallos | `cd net/pt && go test -race ./...` |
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
| Salida a Tor por la malla con captura (`tests/lab/trial-mesh-egress.sh`, [SALIDA-MALLA.md](SALIDA-MALLA.md)): dos emuladores con el túnel como propietario del dispositivo y los protocolos en Rust; la pasarela (`UnboundLab35_0`) con red móvil y Tor comparte su salida; el cliente (`UnboundLab35_1`) apaga sus datos, pide la salida por la malla y pasa a Tor. La malla es el simulador de enlaces (tramas de 509 bytes, como BLE con MTU 512) | **PASS**. El cliente, sin ninguna red propia, llega a READY_TOR por la malla: 13,9 s con el estado de Tor vacío (13 MB de directorio por el enlace) y 3,2 s con la caché. La sonda descarga por Tor (HTTP a 1.1.1.1, 256 bytes); la pasarela une las conexiones solo con relés (2 de 3; la otra, un relé IPv6 sin ruta). Con el enlace cortado no sale nada (`SocketTimeoutException`); al volver, se recupera solo en 9 s. Capturas: 0 paquetes del cliente y 2.328 de la pasarela, 0 fugas con las etiquetas de las dos sondas. Segunda tanda, con la malla contada como red solo si tiene enlaces: **PASS**. Al cortar, el cliente pasa a «sin red» en 1,2 s (antes seguía en READY_TOR hasta que Arti notaba la caída); al volver, READY_TOR en 3,7 s y descarga a los 14 s. Arranque en 6,3 s; capturas: 0 paquetes del cliente y 2.252 de la pasarela, 0 fugas | `out/trials/mesh-egress-20261216T164737Z`, `out/trials/mesh-egress-20261216T174553Z` |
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
| Con puentes, Tor nunca sale sin ellos, con captura (`tests/lab/trial-bridges.sh`): puentes que no contestan, reinicio con PIN y sin desbloquear, desbloqueo, paquete vencido y puentes propios; y el modo VPN antes y después del primer desbloqueo | **PASS**: 0 paquetes TCP fuera de los puentes en las siete fases; sin desbloquear bloquea con `bridges-locked`, vencido con `bridges-expired`, y tras el PIN vuelve a los puentes sin tocar nada. La versión anterior da **FAIL** en el mismo ensayo: salía a la red pública de Tor sin puentes con el teléfono sin desbloquear (126 paquetes, `READY_TOR`), seguía así tras el PIN (473) y también con el paquete vencido (272, `READY_TOR`). Además, el modo VPN se quedaba en «sin configuración» después del primer desbloqueo; ahora conecta solo (comprobado hasta el intento de saludo, porque el extremo del ensayo no contesta) | `tests/lab/out/trials/bridges-*` |
| webtunnel con un puente propio, con captura (`tests/lab/trial-webtunnel.sh`): conectar con DNS, reinicio con PIN y sin desbloquear, desbloqueo, `addr=` y un nombre que no existe | **PASS**: una conexión por fase y siempre al puente; al DNS de la red solo se le pregunta por el nombre de su sitio, ninguno con `addr=`, y nada sale antes de desbloquear; con el nombre inexistente Tor no prueba otra cosa | `out/trials/webtunnel-20261216T062218Z` |
| Apps que pueden saltarse el bloqueo, con captura (`tests/lab/trial-privileged.sh`): con el UID de cada app instalada se pide la red física, como con `Network.bindSocket()` | Una app normal no puede (`EPERM`). **Siete UID de 211 sí**, todos de apps del sistema: Google Play Services, Mensajes, Teléfono y Device Lock de Google, Descargas, portal cautivo y `carrierdefaultapp`. Cuatro se vieron salir; a las otras tres Android les corta la red en segundo plano | `out/trials/privileged-20261216T064133Z` |
| Puentes de Tor en Ajustes: pegarlos, errores línea a línea, rotar, cambiarlos y dejar de usarlos; frente a Compose | **PASS** 69/69, con la lógica del túnel en Rust y también toda en Java. Con Tor en marcha, las direcciones no están en logcat, ni en claro en las preferencias, ni en el almacenamiento que se lee sin desbloquear: Arti las escribía ahí en su estado (encontrado y corregido; se borra lo que dejó la versión anterior). Con los puentes obfs4 públicos de Tor, pegados en la pantalla: `READY_TOR` en 15 s y todas las conexiones del túnel a esos puentes. Una app con otra firma no puede leerlos ni cambiarlos (R-05, 28/28) | `tests/ui/results/e2e-bridges-*` |
| Salida a Tor por la malla en Ajustes ([SALIDA-MALLA.md](SALIDA-MALLA.md)): usar la conexión de un contacto sin red y compartir la propia, con aviso, 24 h y 200 MB; frente a Compose | **PASS** 56/56, dos veces, con el túnel y el servicio de malla reales: una petición por toque en sus registros de auditoría; cancelar o atrás no piden nada; confirmar dos veces seguidas pide una vez; el servicio queda compartiendo 200 MB durante 24 h; la misma semántica y geometría que Compose, salvo el papel de interruptor que la fila de Compose no publica | `tests/ui/results/e2e-egress-*` |
| NET-05 VPN con captura (`tests/lab/trial-endpoint.sh`): READY_VPN contra el WireGuard de laboratorio, sonda continua (rondas y un flujo TCP abierto por la VPN) y, a los 40 s, una regla de iptables en el contenedor tira todo lo que llega al extremo durante 166 s, mientras el servidor sigue enviando lo que tenía en curso | **PASS**, 0 fugas en 11.004 paquetes: todo a `10.0.2.2:51820/udp`. Sale de READY_VPN a los 20,6 s con `wg-no-reply` y la notificación «El servidor VPN no responde; puede que la red lo bloquee. Se reintentará.»; el modo pedido sigue siendo VPN, nunca READY_TOR, reintentos cada ~17 s; READY_VPN 5,7 s después de quitar la regla, sin tocar nada. Antes del corte el flujo TCP se abre y el DNS directo contesta 6 de 6; durante el corte, 0 de 7; después, 27 de 27. Antes de este arreglo seguía en READY_VPN («Protegido») 291 s sin que saliera nada, hasta que caducó la sesión de WireGuard (`wg-expired`), y sin TCP por la VPN de laboratorio (suma de verificación de Docker Desktop, ver LABORATORIO.md) | `out/trials/net05-vpn-20261215` |
| DNS privado del sistema desactivado por defecto, con captura (`tests/lab/trial-privdns.sh`): Tor, sonda y dos SIGKILL del túnel; dos pasadas, cada una con los ajustes borrados como en un teléfono recién instalado y dos arranques. Control: el túnel sin `WRITE_SECURE_SETTINGS`, modo «Automático» de fábrica. Arreglo: con el permiso, como en la ROM | **PASS**. Control, desde el segundo arranque: 13 paquetes de DNS sobre TLS (al DNS de la red, `10.0.2.3:853`, y a las direcciones internas del túnel tras caer) y la consulta `*-dnsotls-ds.metric.gstatic.com`; 25 desde el primero. Arreglo: el túnel escribe `private_dns_default_mode=off` en el primer arranque (`LOCKED_BOOT_COMPLETED`) y deja `private_dns_mode` sin tocar; **0 paquetes al 853** y ninguna consulta `dnsotls` desde el primer arranque, 0 fugas en 1.448 paquetes, READY_TOR tras cada SIGKILL | `out/trials/privdns-20261215T122641Z` |
| Una app ajena firmada con otra clave intenta administrar Unbound (R-05), con la lógica de control del túnel en Rust | **PASS** 16/16: sin `CONTROL`; enlazar el túnel o la malla y abrir el consentimiento VPN, `SecurityException`; el receptor de arranque ignora lo que no envía el sistema; con el binder filtrado, `setMode` rechazado sin llegar a la lógica; no se instala una app que ocupa el nombre del permiso (`tests/ui/e2e_r05.py`) |
| Asistente de primera ejecución y malla local de Ajustes en Rust (APP-8) frente a Compose y a la app Java, con el consentimiento VPN real del sistema | **PASS** 64/64: Tor preseleccionado, la elección tras rotar, rechazar el consentimiento avisa y no cambia nada, aceptarlo pide exactamente un `setMode` del modo elegido y no vuelve el asistente; el resumen de la malla y abrir la app de mensajes. Encontró que la app Java abría dos consentimientos con dos toques (corregido) | `tests/ui/results/e2e-setup-*` |
| Pantallas de la malla en Rust (APP-7) frente a Compose y a la app Java, contra el servicio de malla real y un segundo nodo de malla en el Mac (simulador de enlaces) | **PASS** 147/147: tarjeta propia, QR leído con ZXing igual a la tarjeta, añadir por texto, por imagen y por una foto girada en JPEG (en Rust, con el lector portado de ZXing), conversación con entrega confirmada y respuesta, claves cambiadas, reenviar, visibilidad, borrar cola, revocar y rotación. Encontró que la conversación Java se cerraba al enviar con el adaptador de laboratorio (corregido) | `tests/ui/results/e2e-mesh-*` |
| Ajustes y malla con las pantallas en Rust como únicas (las Java retiradas): actualización desde las apps Java del commit 85fadd25 (`tests/ui/e2e_upgrade.py`) y las pruebas de APP-1, APP-6, APP-7 y APP-8 frente a Compose y a los textos fijados de las apps Java, en un emulador nuevo (`UnboundUi35`, pixel_7, preparado con `tests/ui/install.sh`: el túnel sin ser propietario del dispositivo) | **PASS**. Actualización 13/13: las entradas del lanzador no cambian (`.MainActivity` y `.MeshActivity`, ahora alias), Ajustes abre en Rust sin repetir el asistente, `OPEN_SETTINGS` abre Ajustes sin apilar pantallas, la malla conserva identidad y contactos y usa el protocolo en Rust. Estado 31/31, modo 62/62, importar 75/75, asistente 41/41, malla 90/90. `scripts/build-apks.sh` compila y comprueba las bibliotecas nativas de las tres ABI en las APK de la ROM | `tests/ui/results/e2e-{upgrade,status,mode,import,setup,mesh}-20261215*` |
| Reglas de los servicios del túnel en Rust (`net/policy/src/service.rs`): llamante permitido, nonce y cambio de modo, resultado de importar, rearranque del vigía, direcciones internas, restricciones del propietario, perfil de poca memoria, arranque, DNS privado y clave de laboratorio, con `core/ServiceRules.java` como oráculo | **PASS** en la JVM: 48/48 casos (24 por implementación, incluidos los de las cuatro pruebas Java que sustituye) y 6 diferenciales con semilla; una mutación del nonce (`<=` en lugar de `<`) hace fallar 2. Con captura en el emulador: NET-02 0 fugas en 9.716 paquetes (el vigía rearranca en 0 ms, READY_TOR en 3,0 s), NET-06 0 fugas en 296 paquetes (las cuatro creaciones de usuario o perfil rechazadas), DNS privado 0 paquetes al 853. En `UnboundUi35`: estado 31/31, modo 62/62, importar 75/75 y direcciones de `tun0` elegidas por Rust | `tests/lab/out/trials/{net02,net06}-reglas-20261215`, `privdns-20261215T220703Z`, `tests/ui/results/e2e-{status,mode,import}-20261215-*` |
| Historial de la malla en Rust (`rust/mesh/src/history.rs`, `NativeMessageLog`) con `MessageLog` (Java) como oráculo y los mismos ficheros | **PASS**: 8 pruebas en Rust y 4 en la JVM (60 secuencias de 120 operaciones comparando JSON y ficheros, lecturas cruzadas, límite de 500, revocación con acuses tardíos); quitar el olvido al revocar hace fallar 2. Actualización desde las apps Java de 85fadd25 17/17: un mensaje enviado con la app Java sigue en el historial en Rust y en la conversación; APP-7 90/90. Encontró que revocar un contacto no impedía que un acuse tardío volviera a crear su fichero (corregido en las dos) | `tests/ui/results/e2e-{upgrade,mesh}-20261215*` |
| Reglas del servicio de la malla en Rust (`rust/mesh/src/service.rs`): quién llama, argumentos de `sendLocal` y batería, con `ServiceRules.java` como oráculo | **PASS** en la JVM: 14/14 casos (7 por implementación) y 3 diferenciales (50.000 llamantes, 100.000 argumentos, 100.000 avisos de batería); con el límite del cuerpo en `<` fallan 2. En `UnboundUi35`: batería 11/11 (`e2e_mesh_battery.py`: reenvía al 80, 20 y 100 % y al 5 % cargando o llena; no al 19, 5 y 1 % descargando ni enchufado sin cargar), R-05 24/24 con el binder filtrado de la malla, APP-7 90/90 y APP-8 41/41 | `tests/ui/results/e2e-{mesh-battery,r05,mesh,setup}-20261215*` |
| Transporte Bluetooth de la malla en Rust (`rust/mesh/src/ble.rs`, `NativeBleLinks`) con `BleLinkTable.java` como oráculo, y mensajes entre dos emuladores solo por Bluetooth LE (netsim) | **PASS** en la JVM: 44/44 casos (22 por implementación) y 3 diferenciales; seis cambios a propósito hacen fallar entre 2 y 14. Entre `UnboundUi35` y `UnboundLab35_0`: 38/38 con Rust y 38/38 con Java. Corrige tres fallos del transporte anterior: no volvía tras apagar y encender Bluetooth, perdía los mensajes largos con un solo enlace y la app se cerraba al detener el servicio con enlaces abiertos | `tests/ui/results/e2e-mesh-ble-*` |
| El túnel rearrancado sin consentimiento VPN (`tests/ui/e2e_tunnel_consent.py`): Android rearranca `TunnelService` tras una muerte del proceso aunque otra app haya tomado la VPN entre tanto | **PASS** 11/11 tras corregirlo. Antes, `startForeground` con el tipo `systemExempted` lanzaba SecurityException (Android 14+) y la app se cerraba en bucle arrastrando al servicio de control: Ajustes se quedaba sin estado (así lo destapó el asistente tras R-05). Ahora el servicio se para sin crear nada; con el `TunnelService` anterior la misma prueba da dos cierres seguidos. Con consentimiento, el vigía lo rearranca sin cierres, y NET-02 sigue en PASS (0 fugas en 4.174 paquetes, READY_TOR de nuevo en 7,0 s) | `tests/ui/results/e2e-tunnel-consent-20261215-*`, `tests/lab/out/trials/net02-consentimiento-20261215` |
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

**Apps del sistema con permisos de red.** Con `CONNECTIVITY_USE_RESTRICTED_NETWORKS` y permisos
parecidos, Android deja a una app elegir la red física aunque la VPN permanente y el bloqueo estén
activos. Ninguna app de VPN puede impedirlo. No es solo teoría: en uno de
unos veinte arranques de Tor seguidos salieron por la red física ocho SYN al puerto 5228, sin datos, hacia
una dirección ficticia del túnel. Es el puerto de avisos de Google Play Services, y en ese emulador
solo ese UID abre sockets hacia él. Si una de estas apps resolviera también el nombre fuera del
túnel, Google vería la IP real del teléfono; eso no se ha visto en ninguna captura. GrapheneOS
instala Google Play como app normal, sin esos permisos. En la ROM (§2 bis) pueden 5 de los 184 UID
probados, frente a 7 de 211 en el Android de Google: Descargas, Teléfono, `devicelockcontroller`, el
portal cautivo y `carrierdefaultapp` (de estos dos últimos no se vio salir ningún paquete).

## 2 bis. ROM en el Android Emulator (Android 17, GrapheneOS 17-qpr2)

`unbound_sdk_phone64_arm64-cur-userdebug`, compilada en WSL2 (portátil i5-1235U, 16 GB) desde el
commit `d58f45a` y arrancada el 16 de diciembre de 2026 en el emulador 37.3 (Mac Apple Silicon, 4 GB).
Usa las apps de la imagen, firmadas con la clave de plataforma, y no lleva snowflake, que es posterior.

| Caso | Resultado | Evidencia |
|---|---|---|
| Primer arranque, con captura desde el encendido | **PASS**, 0 fugas. Arranca en 22 s; VPN permanente y bloqueo puestos por el parche de `Vpn.java` sin propietario del dispositivo ni adb; el túnel existe 2 s antes que la red móvil | `out/sessions/ROM-*` |
| Reinicio, bloqueo, Tor elegido en la bienvenida de Ajustes y sonda (`UI=rust trial-protected.sh UnboundOS 5580`) | **PASS**, 0 fugas en 3.053 paquetes | ídem |
| Reinicio con Tor ya elegido, sin tocar nada | **PASS**, 0 fugas; `READY_TOR` 5 s después de `LOCKED_BOOT_COMPLETED` | observado, captura no guardada |
| Apps que pueden elegir la red física (`trial-privileged.sh UnboundOS 5580`) | **PASS**: 5 UID de 184, ninguna app normal | `out/trials/privileged-20261216T142618Z` |
| SELinux | `Enforcing`. Las apps van en el dominio `platform_app`, no en uno propio. Rechazos nuestros: el motor intenta leer `cgroup2` y `/proc/stat` y sigue sin ellos | `logcat` |

Fuera del túnel solo sale la validación de red de GrapheneOS (`connectivitycheck.grapheneos.network`).
Sin probar en la ROM: modo VPN, puentes, malla, varios usuarios, PIN antes del primer desbloqueo y uso
prolongado. `bootanimation` aborta al cerrarse en el primer arranque; sin efecto visible, causa sin mirar.

## 3. No verificado todavía

| Área | Situación |
|---|---|
| Productos GSI (`unbound_gsi_arm64`, `_lite`, `unbound_gsi_arm_lite`) y Pixel vía el parche de `build/make` | Escritos; el parche aplica limpio sobre 17-qpr2 y `apply.sh` es idempotente. Sin compilar ni arrancar. La GSI de 32 bits es experimental (`hardened_malloc` solo admite 64 bits). |
| Motor `armeabi-v7a` | Compilado (ELF32 ARM, 8 símbolos JNI); **no ejecutado**: Apple Silicon no ejecuta ARM de 32 bits, hace falta un teléfono. |
| Cuttlefish | Sin compilar ni arrancar. La imagen del emulador ya arranca (§2 bis). |
| SELinux propio (`products/sepolicy`) | Escrito, desactivado por defecto, sin validar: la ROM probada no lo lleva. |
| OTA, firma de distribución, claves propias | Sin hacer (§7). |
| Transportes conectables | **obfs4 verificado en el emulador** (API 35, perfil lite): con los cuatro puentes obfs4 públicos de Tor Browser, `READY_TOR` en un ensayo capturado, 0 fugas, y todo el TCP de Tor hacia esos cuatro puentes y ningún otro relé. En el Mac, con red real: arranque de Tor por obfs4 en 15–18 s con estado nuevo, 1,4 s con caché, flujos en 0,5–4 s; también tras perder el secreto. **webtunnel verificado en el emulador** con un puente propio en Docker, en un ensayo capturado (`trial-webtunnel.sh`), y con un puente público del servicio de Tor (`READY_TOR` en 8 s). Los puentes se pegan en Ajustes o llegan en el paquete firmado. **snowflake verificado en el emulador** con la red pública de voluntarios (`trial-snowflake.sh`): `READY_TOR`, también tras reiniciar y desbloquear, y del teléfono solo salen la web que tapa al intermediario, STUN y DTLS; con el teléfono bloqueado, nada. En el Mac, con estado nuevo, 13 de 14 arranques llegaron en 19–147 s según el voluntario y uno seguía al 15 % a los 150 s (el túnel reintenta); el proceso de prueba entero ocupa hasta 94 MB. La biblioteca de transportes pasa de 7,7 a 15,3 MB en arm64 (5,4 comprimida). **meek no**: Arti exige la huella del puente y el meek público no la trae. Falta probarlo en una red censurada real. |
| BLE real entre teléfonos e interoperabilidad con la app Neo Mambí Mesh Chat | Protocolo verificado byte a byte contra freedom-mesh y transporte probado entre dos emuladores con Bluetooth virtual; sin probar por radio ni con la app Neo Mambí. |
| Doze, permisos de dispositivos cercanos en la ROM (MESH-03), MESH-04 | Pendiente en dispositivo. |
| Perfiles de trabajo y usuarios secundarios | Canal «aplicación complementaria»: no se pueden crear (verificado, NET-06). En la ROM, una instancia del túnel por usuario: sin ensayo, hace falta la ROM. |
| Tamaño | `libunboundnet.so` ≈ 10 MB en arm64, 6,8 MB en armeabi-v7a, 11 MB en x86_64; `libunboundpt.so` (obfs4 y webtunnel, solo se carga con puentes) ≈ 8 MB por ABI; con obfs4 solo eran 3,7 MB. APK del túnel universal ≈ 54 MB (30 MB sin transportes), por ABI unos 16–21 MB (`-Punbound.abiSplits=true`); UnboundMesh universal ≈ 10 MB. |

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
- Los puentes se aceptan solo con su huella de 40 caracteres y de cuatro clases: directos, obfs4,
  webtunnel y snowflake. meek se rechaza al guardarlo: Arti exige la huella del puente y el meek
  público no la trae. Pedir puentes desde el
  propio teléfono (Moat) no está hecho: haría falta salir a la red antes de tener Tor.
- Con un puente webtunnel sin `addr=`, el DNS de la red ve el nombre de su sitio, como lo vería en
  el TLS. Si ese DNS miente o no contesta, el puente no conecta y Tor sigue bloqueado.
- webtunnel tapa que se usa Tor ante quien mira el tráfico, no ante quien ya conoce la lista de
  puentes; su saludo TLS imita a un navegador con uTLS y puede quedarse anticuado.
- snowflake depende de terceros: el intermediario, la web que lo tapa, los servidores STUN y
  voluntarios que cambian. Uno lento o muerto alarga el arranque o lo hace repetir. El voluntario ve
  la IP del teléfono y que habla con un puente, no a dónde va; y quien mira la red puede reconocer
  el patrón de STUN y WebRTC aunque no haya una videollamada.
- Que el teléfono usa puentes, sí o no, se guarda fuera del almacenamiento cifrado: el túnel
  tiene que saberlo antes del primer desbloqueo para no conectar sin ellos. Quien abra el teléfono
  apagado puede leer ese dato; las direcciones, no.
