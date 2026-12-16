# Laboratorio de Unbound OS en emuladores

Cómo probar hoy, en un Mac Apple Silicon o en Linux, el comportamiento de red y la malla de Unbound OS
usando las aplicaciones sobre Android de fábrica (canal "aplicación complementaria", §3). La imagen
propia del sistema se prueba igual una vez compilada ([COMPILACION.md](COMPILACION.md)).

Reglas del laboratorio (§9, §11, §14): solo datos sintéticos; AVD nuevos y reservados
(`UnboundLab35_0` a `_2`, puertos 5560–5565); nunca AVD con datos personales; capturas fuera del
repositorio (`tests/lab/out/`, ignorado por git) y borradas tras el análisis.

## 1. Preparar

```bash
export ANDROID_HOME="$HOME/Library/Android/sdk"     # Linux: $HOME/Android/Sdk
bash net/scripts/build-android.sh                    # libunboundnet.so → apps/tunnel/src/main/jniLibs
python3 -I tests/lab/bundle/make_bundle.py keygen    # clave de firma de laboratorio + recurso debug
(cd apps && ./gradlew assembleDebug test)
python3 -I tests/modelo/modelo.py                    # modelo de referencia (§10)
python3 -I tests/lab/test_leakcheck.py               # pruebas del detector de fugas
```

Sin `libunboundnet.so` el túnel funciona igual pero queda siempre en BLOCKED: es el caso "bloqueo
efectivo aun cuando el motor esté detenido" del §15.

## 2. Arrancar los emuladores

```bash
mkdir -p tests/lab/out && cd tests/lab/out
UNBOUND_INSTALL=1 bash ../avd.sh                      # 3 AVD Android 15 (google_apis)
# Para ensayos de fugas usar session.sh (§3): avd.sh arranca con Wi-Fi, que la captura no ve.
# UNBOUND_COUNT=1 UNBOUND_HEADLESS=1 ... para un único AVD sin ventana
```

Con `UNBOUND_INSTALL=1`, `tests/lab/install-apps.sh` instala las APK debug y deja cada AVD como lo
dejará la ROM:

1. UnboundTunnel como **propietario del dispositivo** (`dpm set-device-owner`), lo que le permite
   prohibir otras VPN y el tethering (`DISALLOW_CONFIG_VPN`, `DISALLOW_CONFIG_TETHERING`).
2. `always_on_vpn_app=com.neomambi.unbound.tunnel` y `always_on_vpn_lockdown=1`, y reinicio: es
   lo mismo que hace el parche de `Vpn.java` en el primer arranque de la ROM. El sistema arranca
   el túnel por sí mismo y bloquea todo lo que no salga por él, incluso si el proceso muere.

## 3. Ensayos de fugas (NET-*)

### Por qué la captura se hace así

El ensayo solo vale si la captura exterior ve **todo** lo que sale del emulador. En el Android
Emulator 37 el Wi-Fi virtual (virtio-wifi, y por defecto netsim) sale por un camino que
`-tcpdump` no ve. El control negativo lo demostró: con Wi-Fi activo, una consulta DNS directa a
8.8.8.8 que la sonda **sí** recibió no aparecía en la captura, y el ensayo daba un PASS falso. La
consola `network capture` tampoco ve el tráfico unicast. Por eso:

- `tests/lab/session.sh start` arranca **en frío** con `-tcpdump` y sin Wi-Fi
  (`-feature -WiFiPacketStream -feature -VirtioWifi`), ni UWB. Comprueba que la única red es la móvil
  (`eth0`, capturada entera) y aborta si aparece Wi-Fi o netsim.
- Excepción: las imágenes de Android 8 y 9 (`default`, `qemu.wifi=1`) simulan el Wi-Fi **dentro**
  del invitado. `wlan0` y `radio0` terminan en el espacio de red `router`, cuya única salida es
  `eth0`, la misma virtio-net que captura `-tcpdump`. `session.sh` lo acepta solo si comprueba
  exactamente eso (con `adb root`) y lo anota en `networks`. El control negativo en Android 8 con
  el Wi-Fi conectado dio FAIL con 14 fugas: la captura ve ese camino.
- La captura solo se analiza **después de cerrar el emulador** (`session.sh stop`), con todas las
  etiquetas de la sesión. El fichero no es fiable mientras el emulador sigue abierto.
- Cada sesión deja `exterior.pcap`, `evidencia.json` (§14: caso, hora UTC, resultado, paquetes,
  fugas, salidas desconocidas, SHA-256), huella del sistema, redes activas y resultados de la sonda.

### Ensayos

```bash
# Control negativo (§13): AVD sin Unbound. Se espera FAIL.
bash tests/lab/session.sh start UnboundLab35_1 5562
bash tests/lab/run-probe.sh emulator-5562 CONTROL
bash tests/lab/session.sh stop emulator-5562            # FAIL esperado

# Protegido: arranque en frío, APK del túnel, reinicio, NET-01 en bloqueo y sonda en Tor.
bash tests/lab/trial-protected.sh UnboundLab35_0 5560 apps/tunnel/build/outputs/apk/debug/tunnel-debug.apk

# Teléfono antiguo: AVD Android 8.0 con 2 GB (system-images;android-26;default;arm64-v8a,
# hw.ramSize=2048), preparado con install-apps.sh. El túnel registra "perfil lite".
bash tests/lab/trial-protected.sh UnboundLab26_2gb 5570 apps/tunnel/build/outputs/apk/debug/tunnel-debug.apk

# NET-02 y R-10: con la malla en marcha, Tor y la sonda en modo continuo (rondas y un flujo
# TCP abierto con la etiqueta), mata el proceso del túnel, lo para (force-stop) y deja que otra
# app de VPN intente quitársela. Resumen en out/sessions/emulator-5560/net02.json.
bash tests/lab/trial-kill.sh UnboundLab35_0 5560

# NET-03: 30 cortes de los datos móviles (la única red de la sesión capturada) con Tor y la
# sonda en marcha; cero fugas y READY_TOR de nuevo al final. Resumen en net03.json.
bash tests/lab/trial-netflap.sh UnboundLab35_0 5560 30

# NET-07, reloj incorrecto: dos años adelante (+) o atrás (-) con la hora automática desactivada;
# debe bloquear con la causa tor-clock, explicarlo en pantalla y conectar solo al corregir la hora.
bash tests/lab/trial-clock.sh UnboundLab35_0 5560 +

# NET-04: Tor con el DNS privado del sistema en modo estricto; la sonda añade DNS por IPv6,
# DoH desde la app, QUIC por IPv4 e IPv6 y STUN hacia destinos reales (--ez net04 true).
bash tests/lab/trial-dns.sh UnboundLab35_0 5560

# NET-05, parte VPN: READY_VPN contra el WireGuard de laboratorio y, con la sonda en marcha, una
# regla de iptables en el contenedor tira lo que llega al extremo (docker pause no sirve: el
# WireGuard del núcleo de la VM sigue contestando); sale de READY_VPN en 60 s como mucho con
# wg-no-reply o wg-expired, mismo modo, y vuelve a READY_VPN al quitar la regla.
bash tests/lab/trial-endpoint.sh UnboundLab35_0 5560 tests/lab/out/lab-1-peer1.unbound

# NET-06: en bloqueo, la sonda del usuario principal y la creación de un usuario secundario y de
# perfiles; los que se creen ejecutan la sonda dentro (PROBE_USER). Con TUNNEL_APK se usa otro túnel.
bash tests/lab/trial-users.sh UnboundLab35_0 5560

# NET-08: avisos tardíos del motor entregados al túnel (LabControlActivity --el late_gen) y
# 20 cambios de modo seguidos; solo la generación vigente puede activar READY.
bash tests/lab/trial-generations.sh UnboundLab35_0 5560 20

# DNS privado del sistema desactivado por defecto: dos pasadas con captura, control (el túnel sin
# WRITE_SECURE_SETTINGS; tiene que verse tráfico al 853) y arreglo (con él, como en la ROM). En cada
# una se borran los ajustes y se arranca dos veces; desde el segundo arranque, cero paquetes al 853.
bash tests/lab/trial-privdns.sh UnboundLab35_0 5560

# Puentes de Tor que no contestan (192.0.2.0/24): Tor nunca sale a otro sitio, ni con el teléfono
# reiniciado y sin desbloquear, ni con el paquete vencido, ni con puentes propios. Pone y quita el
# PIN 1234. También comprueba que el modo VPN conecta solo tras el primer desbloqueo.
bash tests/lab/trial-bridges.sh UnboundLab35_0 5560

# Puente webtunnel propio en Docker (webtunnel-bridge/, sin publicar): READY_TOR por él, y por DNS
# solo sale el nombre de su sitio; nada antes de desbloquear, nada con addr= y, si el nombre no
# existe, Tor no prueba otra cosa.
bash tests/lab/trial-webtunnel.sh UnboundLab35_0 5560

# Puentes snowflake de la red pública (la línea se da en un fichero y no se guarda): READY_TOR, y
# del teléfono solo sale la web que tapa al intermediario, STUN y DTLS con los voluntarios. Sin
# desbloquear no sale nada; si la web no existe, tampoco. Salida 2: no hubo voluntarios.
BRIDGES=puentes.txt bash tests/lab/trial-snowflake.sh UnboundLab35_0 5560

# Qué apps instaladas pueden elegir la red física pese al bloqueo (Android se lo permite a las que
# tienen permisos de red del sistema). Falla si puede una app normal.
bash tests/lab/trial-privileged.sh UnboundLab35_0 5560

# La imagen de Unbound OS (COMPILACION §5), con sus propias apps: reinicio, bloqueo, Tor elegido en
# la bienvenida y la sonda. No lleva LabControlActivity: el modo se cambia desde Ajustes.
UI=rust bash tests/lab/trial-protected.sh UnboundOS 5580
bash tests/lab/trial-privileged.sh UnboundOS 5580
```

En los ensayos por fases, el reloj de la captura va hasta un segundo por detrás del anfitrión: cada
fase espera 2 s tras marcar su inicio, y lo que sale entre fases se analiza también.

Docker Desktop no monta rutas de `/Volumes`: para el servidor WireGuard de laboratorio,
`UNBOUND_WG_CONFIG=$HOME/.unbound-lab/wg` antes de `docker compose up` y de
`make-lab-bundles.sh`.

La sonda tiene que seguir en primer plano durante el ensayo: Android 15 corta la red a las apps
en segundo plano al cabo de unos segundos (`blocked=APP_BACKGROUND` en `dumpsys netpolicy`), y
sus fallos parecerían un túnel roto que sigue en READY. Por eso los guiones la vuelven a traer al
frente tras cualquier paso que abra otra pantalla.

`trial-clock.sh` completa antes el asistente de la app de ajustes en Rust tocando «Continuar»
(`tests/lab/tap-id.py`), porque mientras no se haga su pantalla de estado es el asistente. Como
`run-probe.sh` vacía logcat, los guiones guardan el registro del túnel antes de cada sonda.

La sonda admite `--ei seconds N` (rondas seguidas durante N segundos, al menos una por segundo)
y `--es streamHost H --ei streamPort P` (un flujo TCP abierto a la vez, con la etiqueta en cada
escritura, para que lo que el ensayo hace al túnel ocurra con tráfico en curso).

`run-probe.sh` lanza la sonda con una etiqueta aleatoria: DNS del sistema, DNS directo a 8.8.8.8,
TCP en claro, HTTPS, UDP 443 tipo QUIC, STUN y un socket ligado a la red física. `leakcheck.py`
da FAIL si la etiqueta aparece en cualquier paquete exterior o si hay tráfico al host de prueba
fuera de los extremos autorizados (`--allow`), o hacia un destino prohibido (`--forbid ip`,
`ip:puerto` o `[ipv6]:puerto/proto`, o `*:puerto` hacia cualquier destino): sirve para lo
cifrado, como el DoH de una app o el DNS sobre TLS del sistema, donde la etiqueta no se vería.
`--since` recorta la captura desde una hora del Mac. `run-probe.sh` pasa a la sonda los extras de `PROBE_EXTRA` y la lanza en
el usuario de `PROBE_USER`. También lista las consultas DNS en claro del
sistema, que hay que auditar como excepciones (§2): `connectivitycheck.gstatic.com`,
`www.google.com` y `time.android.com`. Si el túnel no tiene `WRITE_SECURE_SETTINGS`, también el DNS
sobre TLS del modo «Automático» a `10.0.2.3:853` y las consultas `*-dnsotls-ds.metric.gstatic.com`.

Las marcas de tiempo de `-tcpdump` no van en la hora del Mac: el emulador las desplaza por la zona
horaria (en UTC-6, 21.600 s por delante). `leakcheck.py` deduce el desfase de la propia captura
(último paquete frente a la fecha del fichero, redondeado a 15 minutos) y lo anota en la evidencia
(`capture_clock_offset`); para analizar una copia que no conserve la fecha del fichero,
`--clock-offset`. `adb reboot` vuelve antes de que el sistema se apague, así que esperar a
`sys.boot_completed` puede ver todavía el arranque anterior: los ensayos que reinician usan
`reboot_device` (`reboot.sh`), que espera a que cambie `/proc/sys/kernel/random/boot_id`.

NET-05, NET-06, NET-08, DNS privado y puentes tienen veredicto propio (`result` en su JSON) y su
código de salida también lo cuenta: pueden fallar con cero fugas. `trial-protected`, `-kill`,
`-netflap`, `-dns` y `-clock` solo salen mal si hay fugas; si Tor volvió, si la sonda recuperó la
conexión o qué causa se mostró hay que leerlo en su resumen.

Cambiar de modo y cargar configuración sin interfaz (solo variante debug):

```bash
adb -s emulator-5560 push tests/lab/out/lab-1-peer1.unbound \
    /sdcard/Android/data/com.neomambi.unbound.tunnel/files/bundle.unbound
adb -s emulator-5560 shell am start -n com.neomambi.unbound.tunnel/.LabControlActivity --ez import true
adb -s emulator-5560 shell am start -n com.neomambi.unbound.tunnel/.LabControlActivity --ei mode 2   # 0 bloqueo, 1 Tor, 2 VPN, 3 malla
adb -s emulator-5560 logcat -s UnboundTunnel UnboundLab
```

### Servidor WireGuard de laboratorio

```bash
docker compose -f tests/lab/wg-server/docker-compose.yml up -d    # dos salidas: 51820 y 51821/udp
bash tests/lab/wg-server/make-lab-bundles.sh lab-1                # paquetes firmados por par
bash tests/lab/run-probe.sh emulator-5560 NET-VPN --allow 10.0.2.2:51820/udp
```

Con Docker Desktop (Mac), el TCP de internet llega al contenedor con una suma de verificación falsa
marcada como ya verificada; el contenedor lo reenvía tal cual, el WireGuard del núcleo lo cifra sin
tocarlo y el núcleo de Android lo descarta al llegar a la TUN. Sin arreglo, por la VPN de laboratorio
solo funcionaba el UDP de IPv4 (suma 0 = sin suma) y ninguna conexión TCP se abría. El servicio
`custom-services.d/wg-checksums`, montado en los dos contenedores, recalcula las sumas de lo que
sale por `wg0` (`tc … action csum`); `trial-endpoint.sh` comprueba que está activo. Un servidor real
no lo necesita. Tras cambiar el compose, `docker compose … up -d --force-recreate`.

Los emuladores alcanzan el host en `10.0.2.2`. Los paquetes de laboratorio incluyen la clave privada
del par (`lab_private_key`) y solo los acepta la variante debug; en producción el teléfono genera su
propia clave y se da de alta con su clave pública (§5.2).

## 4. Malla A → B → C (MESH-*)

Topología del §11: A = 5560, B = 5562, C = 5564. La red virtual del emulador no impone saltos, así
que el adaptador de laboratorio de UnboundMesh (solo debug) conecta cada AVD por `adb reverse` al
simulador `tests/lab/mesh_linksim.py` del host. El simulador permite A–B y luego B–C, **nunca
A–C**, y cuenta las tramas por enlace. En modo laboratorio BLE queda desactivado: netsim uniría a
todos los emuladores por Bluetooth y rompería la topología. El adaptador usa el bucle local del
teléfono, no la red, así que no interfiere con el bloqueo del túnel.

```bash
(cd apps && ./gradlew :mesh:assembleDebug)
bash tests/lab/mesh-trial.sh        # tres AVD arrancados
```

Fases: A y C intercambian tarjetas (verificación en persona simulada), B activa el reenvío. Después:
`ab` (A entrega a B: `RELAY_ACCEPTED`) → `none` (A se va; B se reinicia y debe conservar el sobre)
→ `bc` (C lo recibe una sola vez) → `ab` (el recibo de C llega a A por B: `DELIVERED`). Al final se
comprueba que el simulador no pasó ninguna trama A–C. Evidencia en `tests/lab/out/mesh/<fecha>/`.

Órdenes sueltas para depurar: `tests/lab/mesh_linksim.py --help` y
`adb shell am start -n com.neomambi.unbound.mesh/.LabMeshActivity --es cmd identity` (ver el
comentario de `LabMeshActivity.java`).

Con un solo emulador, el segundo nodo puede vivir en el Mac:
`rust/mesh/examples/lab_peer.rs` habla con el simulador igual que el
adaptador de la app y se maneja con órdenes por la entrada estándar (`url`,
`add`, `send`, `contacts`…), con eventos JSON en la salida. Lo usa la prueba
de las pantallas de la malla (`python3 tests/ui/e2e_mesh.py`). Solo
laboratorio: imprime el texto de los mensajes que recibe.

```bash
cd rust && cargo build -p unbound-mesh --example lab_peer
./target/debug/examples/lab_peer --name B --dir /tmp/peer-B   # simulador en 7701
```

## 4 bis. Pruebas de interfaz (`tests/ui`)

Comparan cada pantalla en Rust (B) con su referencia en Compose (A) en un AVD
propio, distinto de los de red: `UnboundUi35` (perfil `pixel_7`, la misma
imagen Android 15 `google_apis` arm64, 4 GB), en el puerto 5570. El túnel se
instala sin ser propietario del dispositivo, porque las pruebas lo
inhabilitan con `pm disable-user`.

```bash
avdmanager create avd -n UnboundUi35 -k "system-images;android-35;google_apis;arm64-v8a" -d pixel_7
emulator -avd UnboundUi35 -port 5570 -no-snapshot -no-boot-anim -no-window &
bash tests/ui/install.sh emulator-5570      # requisitos de compilación en el script
python3 tests/ui/e2e_status.py              # también e2e_mode, e2e_import, e2e_setup, e2e_bridges y e2e_mesh
```

Las apps Java de Ajustes y las pantallas Java de la malla se retiraron el
2026-12-15. `tests/ui/e2e_upgrade.py` comprueba la actualización desde ellas
(commit 85fadd25) a las de Rust; las instrucciones para compilar las APK
anteriores están en su cabecera.

`tests/ui/e2e_mesh_battery.py` simula los avisos de batería del sistema con
`dumpsys battery` y comprueba cuándo la malla reenvía para otros (reglas del
servicio en Rust). Nunca pone el nivel a 0 sin cargar: Android apagaría el
emulador, como un teléfono real. `tests/ui/e2e_r05.py` (una app firmada con
otra clave intenta administrar Unbound) cubre también el binder filtrado de
la malla. `tests/ui/e2e_tunnel_consent.py` mata el proceso del túnel con y sin
consentimiento VPN y comprueba que nunca se cierra en bucle.

`tests/ui/e2e_mesh_ble.py` envía mensajes entre dos emuladores **solo por
Bluetooth LE**: netsim les da una radio virtual común. Cubre Bluetooth apagado
y encendido, proceso muerto, servicio detenido con enlaces abiertos y un nodo
que no puede anunciarse (`lab.json` con `{"advertise": false}`). Borra los datos
de la malla en los dos.

```bash
emulator -avd UnboundUi35 -port 5570 -no-snapshot -no-boot-anim -no-window &
emulator -avd UnboundLab35_0 -port 5560 -no-snapshot -no-boot-anim -no-window &
(cd apps && ./gradlew :mesh:assembleDebug)       # instalar en los dos con adb install -r -g
python3 tests/ui/e2e_mesh_ble.py                 # --impl java con -Punbound.nativeMesh=false
```

Las apps de referencia (`tests/reference`) no tienen `gradlew` propio:
`apps/gradlew -p tests/reference assembleDebug assembleRelease`.

## 5. Limpieza

```bash
adb -s emulator-5560 emu avd name   # confirmar identidad antes de cerrar
adb -s emulator-5560 emu kill        # repetir para 5562 y 5564
docker compose -f tests/lab/wg-server/docker-compose.yml down
rm -rf tests/lab/out/avd-run.* tests/lab/out/trials   # tras el análisis
```
