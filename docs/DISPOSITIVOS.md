# Variantes por dispositivo

No hay una sola imagen que arranque en cualquier teléfono: cada modelo necesita su núcleo, sus
controladores y su firmware, y GrapheneOS, la base de Unbound OS, solo existe para Pixel. Para
llegar también a teléfonos antiguos de 2 GB, Unbound OS se reparte en tres niveles, de más seguro a
más compatible. Los tres comparten el mismo túnel, la misma política de fallo cerrado y la misma
malla.

| Nivel | Teléfonos | Instalación | Variantes | Seguridad |
|---|---|---|---|---|
| **1. Unbound OS completo** | Pixel que admite GrapheneOS 17 (Pixel 6 en adelante) | Flasheo y cargador de arranque bloqueado de nuevo con claves propias | `lunch <nombre en clave>-cur-user` | Máxima |
| **2. Imagen genérica (GSI)** | Android con Project Treble, particiones dinámicas, vendor de Android 12 o posterior y cargador de arranque desbloqueable | `fastboot flash system`; el cargador de arranque queda desbloqueado | `unbound_gsi_arm64` (4 GB o más), `unbound_gsi_arm64_lite` (2–3 GB), `unbound_gsi_arm_lite` (32 bits, experimental) | Media |
| **3. Apps de Unbound** | Cualquier Android 8.0 (API 26) o posterior, de 2 GB en adelante | Instalar las APK sobre el sistema de fábrica | Un APK por ABI: `arm64-v8a`, `armeabi-v7a`, `x86_64` | Básica |

Para saber qué nivel corresponde a un teléfono conectado por `adb` (solo lee propiedades):

```bash
bash scripts/device-tier.sh [serial]
```

## Nivel 1: Pixel

GrapheneOS genera los productos de cada Pixel con adevtool, así que Unbound OS no los copia: el
parche `patches/build/make/0001-Include-Unbound-OS-in-every-handheld-product.patch` hace que todo
producto de teléfono (`handheld_product.mk`) incluya `vendor/unbound/products/unbound_common.mk`.
Con el parche aplicado, compilar un Pixel es compilar GrapheneOS para ese Pixel:

```bash
source build/envsetup.sh
bash vendor/unbound/patches/apply.sh
# Ficheros propietarios del Pixel con adevtool, como en la guía de compilación de GrapheneOS.
lunch tokay-cur-user        # Pixel 9; ver la lista de abajo
m
```

Nombres en clave que admite GrapheneOS 17-qpr2 (`vendor/adevtool/config/device/`): `oriole`,
`raven`, `bluejay` (Pixel 6, 6 Pro, 6a); `panther`, `cheetah`, `lynx`, `felix`, `tangorpro`
(Pixel 7, 7 Pro, 7a, Fold, Tablet); `shiba`, `husky`, `akita` (Pixel 8, 8 Pro, 8a); `tokay`,
`caiman`, `komodo`, `comet`, `tegu` (Pixel 9, 9 Pro, 9 Pro XL, 9 Pro Fold, 9a); `frankel`,
`blazer`, `mustang`, `rango`, `stallion` (generación 10) y `cubs`, `grizzly`, `kodiak`, `yogi`
(generación 11). Todos tienen 6 GB de RAM o más.

Es el único nivel con arranque verificado con claves propias (`fastboot flash avb_custom_key` y
volver a bloquear), el núcleo y el firmware endurecidos de GrapheneOS y las protecciones de
hardware del Pixel. **Estado:** el parche aplica limpio sobre `build/make` de 17-qpr2
(`git apply --check`); no se ha compilado ningún Pixel.

## Nivel 2: imagen genérica (GSI)

Una GSI sustituye solo la partición `system`; el núcleo, los controladores y el firmware siguen
siendo los del fabricante. Requisitos, que `scripts/device-tier.sh` comprueba:

- `ro.treble.enabled=true` y `ro.boot.dynamic_partitions=true`.
- Vendor de Android 12 o posterior (`ro.vndk.version` ≥ 31). `gsi_release.mk` de 17-qpr2 solo trae
  VNDK 31–34; un teléfono que salió con Android 8–10 y nunca recibió Android 12 no la arranca, y
  para él queda el nivel 3.
- Cargador de arranque desbloqueable. Desbloquearlo borra el teléfono.

```bash
lunch unbound_gsi_arm64-cur-userdebug         # o unbound_gsi_arm64_lite, unbound_gsi_arm_lite
m
# En el teléfono, con el cargador de arranque desbloqueado:
fastboot reboot fastboot
fastboot flash system out/target/product/generic_arm64/system.img
fastboot -w && fastboot reboot
# Muchos teléfonos piden además desactivar la verificación de vbmeta:
#   fastboot --disable-verity --disable-verification flash vbmeta vbmeta.img
```

| Producto | Para | Base |
|---|---|---|
| `unbound_gsi_arm64` | arm64, 4 GB o más | `aosp_arm64.mk` |
| `unbound_gsi_arm64_lite` | arm64, 2–3 GB | ídem + `products/unbound_lowram.mk` |
| `unbound_gsi_arm_lite` | Teléfonos con Android de 32 bits (muchos Android Go de 1–2 GB) | `aosp_arm.mk` + `unbound_lowram.mk` |

Las GSI siguen a los productos `aosp_arm64`/`aosp_arm` de AOSP, con una diferencia: la imagen
`system` la construye Make y no `aosp_system_image` de Soong, para que entren los paquetes de
`vendor/unbound`.

Lo que se pierde frente al nivel 1: el cargador de arranque sigue desbloqueado (quien tenga el
teléfono en la mano puede cambiar el sistema), el núcleo y el firmware tienen el nivel de parches
del fabricante, y no están las protecciones propias del hardware Pixel. Se mantienen el
endurecimiento del espacio de usuario de GrapheneOS, el parche de `Vpn.java` (VPN permanente con
bloqueo impuesta desde el primer arranque) y las apps de Unbound como apps de sistema.

**Estado:** escritas; sin compilar ni arrancar. La de 32 bits es experimental: Google ya no publica
GSI de 32 bits y `hardened_malloc` de GrapheneOS solo admite 64 bits, así que hay que ver con qué
asignador compila.

## Nivel 3: apps sobre el Android de fábrica

Las apps de Unbound funcionan desde Android 8.0 (`minSdk` 26) en `arm64-v8a`, `armeabi-v7a` y
`x86_64`. Muchos teléfonos de 2 GB tienen un procesador de 64 bits con Android de 32 bits: por eso
el motor también se compila para `armeabi-v7a`.

Para repartirlas a teléfonos antiguos conviene un APK por ABI:

```bash
cd apps && ./gradlew :tunnel:assembleRelease -Punbound.abiSplits=true
# tunnel-arm64-v8a-*.apk ≈ 19 MB, tunnel-armeabi-v7a-*.apk ≈ 16 MB, con obfs4 y webtunnel (el universal pesa ≈ 54 MB)
```

Instalación: UnboundTunnel, UnboundSettings y, si se quiere la malla, UnboundMesh. El bloqueo se
activa en **Ajustes → Red → VPN → Unbound → VPN siempre activa + Bloquear conexiones sin VPN**
(Android 8 o posterior). Si el túnel es propietario del dispositivo
(`dpm set-device-owner`, solo en un teléfono recién restablecido y sin cuentas), lo impone él y el
usuario no puede quitarlo.

Lo que se pierde frente a la ROM:

- Nadie impone el bloqueo desde el primer arranque: sin propietario del dispositivo, el usuario
  puede desactivarlo.
- Android de fábrica deja salir fuera del túnel sus propias comprobaciones de red
  (`connectivitycheck.gstatic.com`, `www.google.com`) y la hora por NTP, incluso con el bloqueo. Se
  ve en todas las capturas (ESTADO.md §2). Las apps con privilegios de sistema quedan fuera
  del control de Unbound: Google Play Services, entre otras, puede elegir la red física pese al
  bloqueo (comprobado, ESTADO.md §2). Para quien se juegue algo con que se conozca su IP, un
  teléfono de fábrica con servicios de Google no basta: hace falta la ROM, que aún no
  está compilada.
- Malla: algunos teléfonos antiguos no pueden anunciarse por BLE (sin modo periférico). Entonces
  funcionan solo como central: se conectan a otros, pero dos teléfonos así no se ven entre sí.

Aislamiento de circuitos Tor por app en Android 8–9: no existe
`ConnectivityManager.getConnectionOwnerUid` (API 29), pero las apps todavía pueden leer
`/proc/net/{tcp,tcp6,udp,udp6}`, que da el UID dueño de cada conexión (`ProcNetOwner`). Android 10
cerró ese acceso y trajo la API. Si una conexión no se puede atribuir, el motor la manda por un
grupo de circuitos compartido y deja de declarar aislamiento por app (`per_app_isolation=false`).

## Perfil de poca memoria

El túnel lo activa solo si `ro.unbound.profile=lite` (variantes lite), si Android declara el
teléfono como de poca RAM (`ActivityManager.isLowRamDevice()`, Android Go) o si tiene 3 GiB o menos
(`DeviceProfile`). En modo Tor:

- Cuota de memoria de Arti de 48 MiB: al pasarla, Arti libera colas y circuitos hasta 36 MiB, en
  vez de crecer hasta que Android mate el proceso.
- Como máximo 256 flujos TCP simultáneos (2048 en el perfil normal); los demás reciben RST y se
  cuentan en `dropped_overflow`.

Las variantes lite de la GSI añaden los ajustes de sistema de Android Go que viven en `system`: los
parámetros de lmkd y de ART de `go_defaults_common.prop`, `MALLOC_LOW_MEMORY` y compilación
`speed-profile` de system_server. `ro.config.low_ram` es del vendor y lo decide el fabricante.

## Verificado en emulador (Mac Apple Silicon)

| Caso | Resultado |
|---|---|
| Android 8.0 (API 26), arm64, 2 GB: VPN permanente con bloqueo, `tun0` con las direcciones internas, `BLOCKED` | verificado |
| Ídem: Tor con `perfil lite`, `READY_TOR`; túnel ≈ 33 MB de PSS, malla ≈ 23 MB | verificado |
| Control negativo Android 8 sin Unbound (Wi-Fi del invitado conectado) | **FAIL esperado**, 14 fugas: la captura ve ese camino |
| Ensayo capturado NET-01 (bloqueo) + NET-TOR en Android 8 de 2 GB | **PASS**, 0 fugas, 233 paquetes; se ven los relés de Tor |
| UnboundSettings y UnboundMesh en Android 8: arrancan sin errores; servicio de malla en primer plano, identidad generada | verificado |
| `libunboundnet.so` armeabi-v7a: ELF32 ARM, los 8 símbolos JNI | compilado; **no ejecutado** (Apple Silicon no ejecuta ARM de 32 bits: hace falta un teléfono) |
| Aislamiento por app en Android 8 (API 26) y 9 (API 28) vía `/proc/net`: conexiones TCP de la sonda atribuidas a su UID, `per_app_isolation=true` | verificado: 7 vueltas en Android 8 y 2 en Android 9 sin fallos de atribución. Una primera ejecución en Android 8, sin registro, dio `false` y no se reprodujo |
| Lint con `minSdk` 26 en los cinco módulos: sin llamadas a API posteriores | verificado |
| `scripts/device-tier.sh`: Android 9 sin particiones dinámicas → nivel 3; Android 15 de 2,4 GiB → `unbound_gsi_arm64_lite` | verificado |
