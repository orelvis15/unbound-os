# Unbound OS

Distribución Android basada en [GrapheneOS](https://grapheneos.org/) para que una persona en Cuba
tenga, desde la primera conexión, todo el tráfico de sus aplicaciones protegido por **Tor** o por una
**VPN WireGuard**, vea en todo momento si está protegida o bloqueada, y pueda enviar **mensajes
locales P2P** (malla BLE compatible con Neo Mambí Mesh Chat) aunque se corte Internet.

Principio rector: **fallar cerrado**. Antes que una salida directa inesperada, el teléfono pierde la
conexión.

> **Estado: laboratorio.** Nada de esto está listo para usuarios expuestos. Ver
> [docs/ESTADO.md](docs/ESTADO.md) para lo verificado y lo pendiente. No usar personas en riesgo para
> validar prototipos.

## Qué teléfonos

| Nivel | Teléfonos | Seguridad |
|---|---|---|
| 1. Unbound OS completo | Pixel 6 en adelante (los que admite GrapheneOS) | Máxima: arranque verificado con claves propias |
| 2. Imagen genérica (GSI) | Android con Treble y vendor de Android 12+; variante *lite* para 2–3 GB y otra de 32 bits | Media: cargador de arranque desbloqueado |
| 3. Apps de Unbound | Cualquier Android 8.0 o posterior, también de 2 GB y de 32 bits | Básica: sobre el sistema del fabricante |

`bash scripts/device-tier.sh` dice qué nivel corresponde a un teléfono conectado por `adb`.
Detalles en [docs/DISPOSITIVOS.md](docs/DISPOSITIVOS.md).

## Este repositorio

Es un fork de [`GrapheneOS/platform_manifest`](https://github.com/GrapheneOS/platform_manifest). El
`default.xml` de GrapheneOS (AOSP fijado por etiqueta + parches de GrapheneOS) se mantiene **sin
cambios**, para incorporar cada versión de upstream sin conflictos. Lo propio de Unbound OS vive en
este mismo repositorio, que el manifiesto [`unbound.xml`](unbound.xml) monta en `vendor/unbound`.

| Ruta | Contenido | Ruta propuesta en la especificación |
|---|---|---|
| `unbound.xml` | Manifiesto: `default.xml` + `vendor/unbound` | — |
| `products/` | Productos AOSP (Cuttlefish, emulador, GSI normal, lite y 32 bits), overlays, permisos, SELinux | `device/freedos/cf/`, `system/sepolicy/` |
| `apps/tunnel/` | **UnboundTunnel**: VpnService único, máquina de estados, bloqueo, control AIDL | `packages/apps/FreedTunnel/` |
| `apps/ui-settings/`, `rust/apps/settings/` | **UnboundSettings**: asistente en español, estado verificado, modo, importación firmada, puentes de Tor; pantallas y lógica en Rust, adaptadores Java sin lógica | `packages/apps/FreedSettings/` |
| `apps/mesh/`, `apps/meshcore/`, `rust/mesh/`, `rust/apps/mesh/` | **UnboundMesh**: malla BLE compatible con Neo Mambí y entrega diferida A → B → C; protocolo y pantallas en Rust | `packages/apps/FreedMesh/` |
| `apps/probe/` | Sonda de fugas (solo laboratorio) | `tests/freedos/` |
| `apps/common/` | Contrato AIDL versionado y constantes compartidas | — |
| `net/` | **unbound-net** (Rust): política, motores Tor (Arti) y WireGuard (GotaTun), DNS virtual | `external/freednet/` |
| `patches/` | Parches mínimos sobre proyectos de GrapheneOS (`frameworks/base`, `build/make`) | `frameworks/base/` |
| `tests/` | Modelo de referencia, laboratorio de emuladores, detector de fugas, firma de paquetes | `tests/freedos/` |
| `scripts/` | Compilación de APK prebuilt para la ROM; `device-tier.sh` | — |
| `docs/` | Especificación, compilación, laboratorio y estado | — |

## Probar en emuladores (Mac Apple Silicon o Linux)

Las aplicaciones funcionan sobre un Android de fábrica (canal "aplicación complementaria" del §3),
lo que permite probar la política de red hoy, sin compilar la ROM. En ese canal, las apps del
sistema con permisos de red, como Google Play Services, pueden salir fuera del túnel
([ESTADO.md](docs/ESTADO.md) §2).

```bash
export ANDROID_HOME="$HOME/Library/Android/sdk"     # Linux: $HOME/Android/Sdk
bash net/scripts/build-android.sh                    # motor Rust → apps/tunnel/src/main/jniLibs
python3 -I tests/lab/bundle/make_bundle.py keygen    # clave de firma de laboratorio
(cd apps && ./gradlew assembleDebug test)            # APK y pruebas en la JVM
cd tests/lab/out && UNBOUND_INSTALL=1 bash ../avd.sh # 3 AVD Android 15 con Unbound instalado
cd ../../.. && for s in 5560 5562 5564; do adb -s emulator-$s emu kill; done

# Ensayos con captura completa (arranque en frío, sin Wi-Fi emulado, análisis al cerrar)
bash tests/lab/trial-protected.sh UnboundLab35_0 5560 apps/tunnel/build/outputs/apk/debug/tunnel-debug.apk
bash tests/lab/session.sh start UnboundLab35_1 5562  # control negativo: AVD sin túnel
bash tests/lab/run-probe.sh emulator-5562 CONTROL
bash tests/lab/session.sh stop emulator-5562          # se espera FAIL

# Malla A → B → C (tres AVD arrancados)
bash tests/lab/mesh-trial.sh
```

Lo verificado hasta hoy (NET-01, Tor, WireGuard, MESH-01) está en [docs/ESTADO.md](docs/ESTADO.md).
Detalle completo, topología A–B–C de la malla y servidor WireGuard de laboratorio:
[docs/LABORATORIO.md](docs/LABORATORIO.md).

## Compilar la ROM (Linux x86_64)

```bash
repo init -u https://github.com/orelvis15/unbound-os -b main -m unbound.xml
repo sync -c -j8
bash vendor/unbound/patches/apply.sh
bash vendor/unbound/scripts/build-apks.sh
source build/envsetup.sh
lunch unbound_cf_x86_64_only_phone-cur-userdebug     # o unbound_sdk_phone64_arm64-cur-userdebug
m
```

Requisitos, imagen para el Android Emulator del Mac y Cuttlefish: [docs/COMPILACION.md](docs/COMPILACION.md).

## Licencias

- Código propio de Unbound OS: Apache-2.0 ([LICENSE](LICENSE)).
- `apps/meshcore` y `apps/mesh`: GPL-3.0-or-later, porque implementan el protocolo de
  `freedom-mesh` (Neo Mambí), derivado de bitchat-android (GPL-3.0).
- El manifiesto de GrapheneOS y los proyectos que referencia conservan sus licencias.

## Marca

"Unbound" coincide con el nombre del resolvedor DNS Unbound de NLnet Labs y con otros productos.
Revisar la marca antes de publicar. Unbound OS no está afiliado a GrapheneOS ni usa su
infraestructura (actualizaciones, tienda de aplicaciones, atestación): el producto no activa
`OFFICIAL_BUILD` y sustituye esos clientes.
