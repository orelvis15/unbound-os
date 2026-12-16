# Arquitectura de Unbound OS

Resumen técnico de cómo se implementa la [especificación](ESPECIFICACION.md). El estado de cada
pieza está en [ESTADO.md](ESTADO.md).

```
 ┌──────────── system_ext (firmado con la clave de plataforma) ─────────────┐
 │                                                                          │
 │  UnboundSettings ──AIDL IUnboundTunnel──▶ UnboundTunnel (VpnService)      │
 │   asistente, estado,      permiso de       máquina de estados (Rust)     │
 │   modo, importación       firma CONTROL    ├─ TUN única 10.A.B.2/32,      │
 │        │                                   │  fdXX:…::2/128 (al azar)     │
 │        └──AIDL IUnboundMesh──▶ UnboundMesh │  rutas 0/0 y ::/0, sin bypass│
 │            (mismo permiso)    MeshNode     └─ JNI ─▶ libunboundnet.so     │
 │                               BLE GATT          (Rust: Arti, GotaTun,     │
 │                                                  pila TCP/IP, DNS virtual)│
 └──────────────────────────────────────────────────────────────────────────┘
   frameworks/base (parche): VPN permanente con bloqueo para
   ro.unbound.vpn.default_package desde el primer arranque
```

## Principio: fallar cerrado en tres capas

1. **Sistema.** `Vpn.java` (parche `patches/frameworks/base/0001-…`) impone, si no hay otra VPN
   permanente, `always_on_vpn_app = com.neomambi.unbound.tunnel` con **lockdown**. Con lockdown,
   el sistema descarta el tráfico de cualquier app que no salga por la VPN aunque el proceso del
   túnel muera, se reinicie o tarde en arrancar (NET-01, NET-04).
2. **Interfaz.** UnboundTunnel instala la TUN en cuanto arranca, antes de tener transporte, con
   rutas completas de ambas familias y DNS a direcciones virtuales. Sin motor o sin verificación,
   la TUN existe y no lleva a ninguna parte: el modo bloqueo es la TUN sin salida.
3. **Motor.** `libunboundnet.so` no deja pasar ningún paquete de aplicación hasta `READY` de la
   **generación vigente**. Cada cambio de modo, red o configuración crea una generación nueva; los
   eventos de generaciones antiguas se descartan (NET-08).

## UnboundTunnel (`apps/tunnel`)

| Pieza | Función |
|---|---|
| `core/TunnelController` | Máquina de estados pura (probada en la JVM): `start`, `setMode`, red disponible/perdida/cambiada, revocación, reintento, eventos del motor. Bloquea **antes** de cada transición. |
| `core/Backoff` | Espera exponencial 1–60 s con ±20 % de jitter. |
| `core/ConfigBundle` | Verifica paquetes firmados `unbound-bundle/1` (ECDSA P-256, claves de confianza en recursos, `issued_at`/`expires_at`, máx. 64 KiB). |
| `core/EngineConfig` | JSON del motor (`net/engine/README.md`). |
| `core/ServiceRules` | Reglas de los servicios de abajo: quién usa la API de control, el permiso de cambio de modo y el resultado de cada operación, cuándo rearranca el vigía, las direcciones internas, las restricciones como propietario, el perfil de poca memoria, las difusiones de arranque, el DNS privado por defecto y qué clave WireGuard se usa. Corre en Rust (`net/policy/src/service.rs`); los servicios solo leen lo que sabe Android y aplican lo decidido. |
| `TunnelService` | VpnService: hilo de control único, `NetworkCallback` de la red física, `protect()` + `Network.bindSocket` para los sockets del motor, atribución de UID con `getConnectionOwnerUid` para el aislamiento de circuitos Tor por app. Si Android lo rearranca sin consentimiento VPN (otra app tomó la VPN mientras su proceso estaba muerto), se para sin crear nada en lugar de cerrarse en bucle. |
| `ControlService` | AIDL `IUnboundTunnel`, solo mismo usuario y misma firma; cambio de modo en dos pasos con nonce de un solo uso (120 s). |
| `Lockdown` | Como propietario del dispositivo: `setAlwaysOnVpnPackage(lockdown)`, `DISALLOW_CONFIG_VPN`, `DISALLOW_CONFIG_TETHERING` y sin usuarios ni perfiles nuevos (`DISALLOW_ADD_USER`, perfiles de trabajo, clonados y el espacio privado; NET-06). Como app de sistema: `VpnManager.setAlwaysOnVpnPackageForUser`. |
| `PrivateDnsDefault` | Deja el DNS privado del sistema desactivado por defecto (`private_dns_default_mode=off`, la clave de AOSP para cambiar el valor de fábrica sin tocar la elección del usuario, `private_dns_mode`). Sin él, el resolvedor del sistema, exento del bloqueo, abre DNS sobre TLS (853) hacia el DNS de la red y, al caer la VPN, hacia las direcciones del túnel. Necesita `WRITE_SECURE_SETTINGS`: en la ROM, por la firma de plataforma. Lo llama `Lockdown` al arrancar. |
| `SecretStore` / `TransportStore` | Credenciales en almacenamiento cifrado por credenciales, envueltas con AES-GCM en AndroidKeyStore. La clave WireGuard se genera en el teléfono; `lab_private_key` solo se acepta en debug. |

Modos: `0` bloqueo, `1` Tor, `2` VPN (WireGuard), `3` solo malla. Por defecto: bloqueo hasta que el
asistente obtiene el consentimiento.

## Motor de red (`net/`)

- `unbound-policy`: decisión de ruta del modelo de referencia (§10), tabla de estados, `Backoff`.
  Sin dependencias ni `unsafe`; fuzzing del clasificador de paquetes.
- `unbound-net` (`libunboundnet.so`): lee la TUN y termina TCP/UDP en una pila de usuario.
  - **Tor**: Arti en proceso; cada socket hacia la red pasa por `protect()`. DNS virtual con IP
    falsas (198.18.0.0/15) que se resuelven en el nodo de salida. Circuitos aislados por UID.
    Verificación con `check.torproject.org:443` antes de `READY_TOR`. Puentes directos, obfs4,
    webtunnel y snowflake.
  - **Transportes conectables** (`libunboundpt.so`, Go, `net/pt`): obfs4, webtunnel y snowflake de lyrebird
    dentro del proceso del túnel, cargado solo si hay puentes con transporte. Arti lo usa como transporte no
    gestionado: un SOCKS5 en loopback que exige un secreto (guardado en el estado privado del
    túnel, estable entre arranques para que Arti reconozca sus puentes) y solo conecta con los
    puentes configurados; cada socket pasa por `protect()`. meek no: Arti exige la huella del
    puente y los que se reparten no la traen.
  - **Excepción al DNS**: los únicos nombres que el túnel pregunta al DNS de la red son el del
    sitio de un puente webtunnel sin `addr=`, y los de la web y los servidores STUN de uno
    snowflake (`EngineCallbacks.resolve`). El de una web no revela más que el SNI de la conexión
    que sigue, y ocurre solo con el puente que la persona o su paquete eligió.
  - **Puentes de la persona** (`net/policy/src/bridges.rs`, oráculo `core/BridgeRules.java`): se
    pegan en Ajustes y mandan sobre los del paquete firmado. Quien usó puentes una vez solo vuelve
    a Tor directo si lo pide: si no se pueden leer (teléfono sin desbloquear), vencieron con su
    paquete o ya no están, Tor queda bloqueado con `bridges-locked`, `bridges-expired` o
    `bridges-lost`, porque conectar sin ellos le diría a la red que se usa Tor. Las direcciones se
    guardan cifradas (`SecretStore`), nunca se registran, y con puentes el estado y la caché de
    Tor, que las nombran, van al almacenamiento cifrado con el PIN. Fuera de él solo queda si se
    usan puentes o no (`PolicyStore`).
  - **VPN**: GotaTun (WireGuard de Mullvad). Un par; `endpoint` IP literal (nunca se resuelve un
    nombre fuera del túnel). NAT sin estado entre la TUN interna y las direcciones WireGuard.
    Verificación con una consulta DNS real por el túnel antes de `READY_VPN`.
  - ICMP y UDP genérico (QUIC, STUN) se descartan en Tor; en VPN el UDP va por el túnel.

## UnboundMesh (`apps/meshcore`, `apps/mesh`) — GPL-3.0-or-later

- `meshcore` (Java puro, probado en la JVM con vectores de freedom-mesh): paquetes Neo Mambí v2,
  Noise XX para sesiones en vivo, fragmentación, deduplicación, TTL. Extensión propia `0x30`
  (sobre Noise_X de un solo sentido) para la **entrega diferida A → B → C** con cola persistente,
  cuota y caducidad. Ver `apps/meshcore/EXTENSION.md`.
- `mesh` (Android): `MeshService` (AIDL `IUnboundMesh`), `BleTransport` compatible con Neo Mambí
  (servicio `a7c1e3d4-…5b6c`, TX notify `…5b6d`, RX write `…5b6e`, una escritura = un paquete),
  pantallas en Rust (`rust/apps/mesh`, con el QR de `rust/qr`, sin red) en el mismo proceso que
  el servicio. Las pantallas Java se retiraron el 2026-12-15.
- Historial de conversaciones: un fichero JSON por contacto (solo identificadores hexadecimales),
  con los últimos 500 mensajes, en el almacenamiento cifrado por credenciales y sin copia de
  seguridad. Con el protocolo en Rust lo lleva `rust/mesh/src/history.rs` (`NativeMessageLog`);
  `MessageLog` (Java) es su oráculo y escribe los mismos ficheros. Revocar un contacto borra su
  fichero y olvida sus mensajes: un cambio de estado tardío ya no lo vuelve a crear.
- Reglas del servicio (`rust/mesh/src/service.rs`, `NativeServiceRules`): quién puede llamar (mismo
  usuario y misma firma), los límites de `sendLocal` y el nivel de batería que suspende el
  reenvío para otros. `MeshService` solo reúne los datos de Android y aplica lo decidido.
- Decisiones del transporte Bluetooth (`rust/mesh/src/ble.rs`, `NativeBleLinks`): a quién
  conectarse, pasos, colas, plazos, reintentos y qué hacer al apagarse y encenderse Bluetooth.
  `BleTransport` traduce avisos de Android a eventos y ejecuta órdenes; `BleLinkTable` (Java) es
  el oráculo.
- Salida a Tor por la malla ([SALIDA-MALLA.md](SALIDA-MALLA.md); `rust/mesh/src/egress`,
  `NativeEgress`, solo con el protocolo en Rust): `MeshService` desvía las tramas `0xE6` antes del
  nodo y las lleva a canales Noise IK con contactos verificados. Cliente: el túnel pide cada
  conexión de Tor con `IUnboundMesh.openEgress` y recibe un socket local. Pasarela: el servicio
  de malla entrega la conexión del contacto al túnel con `IUnboundTunnel.relayEgress`, que solo
  la une con un relé de Tor. Sin red propia, el túnel cuenta la malla como red solo si tiene
  enlaces: el servicio de malla le avisa de cada cambio (`IUnboundTunnel.meshEgressChanged`) y
  el túnel los cuenta con `getEgressJson`. Las dos apps se enlazan con `ServiceLink` (common),
  nunca desde el hilo principal. La malla sigue sin `INTERNET`: quien sale a la red es el túnel.
- **Sin `INTERNET`** en la variante de distribución. La variante debug añade el adaptador TCP de
  laboratorio, que solo habla por `adb reverse` con `tests/lab/mesh_linksim.py`.
- Reenvío para otros: solo con consentimiento explícito, cuota (2 MiB) y vencimiento (24 h); se
  suspende con batería baja. "Aceptado por un vecino" nunca se muestra como entregado.

## Producto (`products/`)

- `unbound_common.mk`: paquetes, propiedad `ro.unbound.vpn.default_package`, overlay de tethering
  vacío, sustitución de AppStore/Auditor/Info de GrapheneOS, SELinux opcional.
- Productos para Cuttlefish (x86_64, arm64) y para el Android Emulator (goldfish arm64, x86_64).
- Las apps entran como `android_app_import` prebuilt (`scripts/build-apks.sh` genera
  `prebuilt/Android.bp`), re-firmadas con la clave de plataforma en `system_ext/priv-app`.

## Contratos

| Contrato | Dónde | Versionado |
|---|---|---|
| `IUnboundTunnel`, `TunnelStatus` | `apps/common/src/main/aidl` | `getApiVersion()`, `VERSION = 2` (la 2 añade los puentes de Tor) |
| `IUnboundMesh` | `apps/common/src/main/aidl` | `getApiVersion()`, `VERSION = 1` |
| JNI `NativeEngine` ↔ `libunboundnet` | `apps/tunnel/.../engine/NativeEngine.java`, `net/engine/README.md` | símbolos `Java_com_neomambi_unbound_tunnel_engine_NativeEngine_*` |
| Paquete de configuración | `ConfigBundle.java`, `tests/lab/bundle/make_bundle.py` | `format = "unbound-bundle/1"` |
| Protocolo de malla | `apps/meshcore/README.md`, `EXTENSION.md`, `VECTORS.md` | Neo Mambí v2 + tipo `0x30` |
