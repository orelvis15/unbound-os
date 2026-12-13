# Compilar Unbound OS

Este documento cubre la imagen del sistema (§12 de la especificación). Para probar las aplicaciones
sobre Android de fábrica sin compilar la ROM, ver [LABORATORIO.md](LABORATORIO.md).

> **Estado:** el procedimiento sigue la documentación de AOSP y GrapheneOS para la rama fijada en
> `default.xml` (`android-17.0.0_r2`, rama GrapheneOS `17-qpr2`). La compilación completa de los
> productos `unbound_*` **aún no se ha ejecutado**: ver [ESTADO.md](ESTADO.md).

## 1. Requisitos del host

- Linux x86_64. AOSP indica [400 GB libres y 64 GB de RAM](https://source.android.com/docs/setup/start/requirements).
  macOS no puede compilar AOSP.
- Para Cuttlefish: KVM accesible (`test -r /dev/kvm && test -w /dev/kvm`). En ESXi u otra
  virtualización anidada, comprobar que el invitado ve `/dev/kvm`; preferir hardware dedicado.
- `repo`, dependencias de compilación de AOSP y paquetes host de
  [Cuttlefish](https://source.android.com/docs/devices/cuttlefish/get-started).
- Para las aplicaciones (`scripts/build-apks.sh`): JDK 17+, Android SDK con `platforms;android-37`
  y `build-tools`, NDK r29+ y Rust con los destinos `aarch64-linux-android` y `x86_64-linux-android`.
  Alternativa: compilar `prebuilt/` en otra máquina (por ejemplo el Mac) y copiarlo a
  `vendor/unbound/prebuilt/`.

## 2. Árbol de fuentes

```bash
mkdir unbound && cd unbound
repo init -u https://github.com/orelvis15/unbound-os -b main -m unbound.xml
repo sync -c -j8
repo manifest -r -o ../unbound-revision.xml     # registrar revisiones exactas (§14)
bash vendor/unbound/patches/apply.sh            # parches propios, idempotente
bash vendor/unbound/scripts/build-apks.sh       # motor Rust + APK → vendor/unbound/prebuilt
```

`unbound.xml` incluye `default.xml` de GrapheneOS sin cambios y añade `vendor/unbound`. Para
incorporar una versión nueva de GrapheneOS:

```bash
git fetch upstream && git merge upstream/17-qpr2   # en este repositorio
bash vendor/unbound/patches/apply.sh               # informa CONFLICTO si un parche ya no aplica
```

Registrar en cada actualización: conflictos de parches, revisión de AOSP y fecha del boletín de
seguridad (`security_bulletin_revision` en `config.yml`).

## 3. Productos

| Producto (`lunch`) | Hereda de | Uso |
|---|---|---|
| `unbound_cf_x86_64_only_phone-cur-userdebug` | `device/google/cuttlefish/vsoc_x86_64_only/phone/aosp_cf.mk` | Cuttlefish en Linux x86_64 con KVM: pruebas repetibles de sistema y OTA |
| `unbound_cf_arm64_only_phone-cur-userdebug` | `device/google/cuttlefish/vsoc_arm64_only/phone/aosp_cf.mk` | Cuttlefish en hosts ARM64 con KVM |
| `unbound_sdk_phone64_arm64-cur-userdebug` | `device/generic/goldfish/64bitonly/product/sdk_phone64_arm64.mk` | Imagen del Android Emulator para Mac Apple Silicon |
| `unbound_sdk_phone64_x86_64-cur-userdebug` | `device/generic/goldfish/64bitonly/product/sdk_phone64_x86_64.mk` | Imagen del Android Emulator x86_64 |
| `unbound_gsi_arm64-cur-userdebug` | `aosp_arm64.mk` (GSI) | Nivel 2: teléfonos Treble arm64 de 4 GB o más |
| `unbound_gsi_arm64_lite-cur-userdebug` | ídem + `products/unbound_lowram.mk` | Nivel 2: arm64 de 2–3 GB |
| `unbound_gsi_arm_lite-cur-userdebug` | `aosp_arm.mk` + `unbound_lowram.mk` | Nivel 2, experimental: Android de 32 bits |
| `<nombre en clave>-cur-user` (p. ej. `tokay`) | Producto Pixel de GrapheneOS (adevtool) | Nivel 1: Pixel 6 en adelante |

Las variantes por dispositivo, sus requisitos y cómo se instalan están en
[DISPOSITIVOS.md](DISPOSITIVOS.md).

`cur` es la configuración de versión de GrapheneOS (`build/release/release_configs/cur.textproto`).
Todos los productos incluyen `products/unbound_common.mk`. Los de Unbound lo heredan directamente;
los Pixel, que genera adevtool, lo reciben por el parche
`patches/build/make/0001-Include-Unbound-OS-in-every-handheld-product.patch`, que lo añade a
`handheld_product.mk` (sin `vendor/unbound` en el árbol no cambia nada):

- `ro.unbound.vpn.default_package=com.neomambi.unbound.tunnel`, que el parche de `Vpn.java` usa
  para imponer la VPN permanente con bloqueo desde el primer arranque (NET-01).
- UnboundTunnel y UnboundSettings como aplicaciones privilegiadas en `system_ext`, firmadas con la
  clave de plataforma; UnboundMesh cuando su APK existe; la sonda solo en userdebug/eng.
- `UnboundTetheringOverlay`: sin interfaces compartibles (hotspot y anclaje deshabilitados, §2).
- Sustitución de AppStore, Auditor e Info de GrapheneOS (usan su infraestructura). El Updater de
  GrapheneOS solo entra con `OFFICIAL_BUILD=true`, que Unbound OS **no debe activar nunca**.
- Dominios SELinux propios detrás de `UNBOUND_SEPOLICY_CUSTOM_DOMAINS=true` (desactivado hasta
  validarlo en Cuttlefish).

## 4. Cuttlefish

```bash
source build/envsetup.sh
lunch unbound_cf_x86_64_only_phone-cur-userdebug
m -j"$(nproc)"
launch_cvd --daemon
adb devices -l
adb shell getprop ro.unbound.version
adb shell settings get secure always_on_vpn_app     # com.neomambi.unbound.tunnel
adb shell settings get secure always_on_vpn_lockdown # 1
stop_cvd
```

Guardar manifiesto, versión de host, huellas (`ro.build.fingerprint`) y sumas SHA-256 de las
imágenes. No mezclar imágenes y paquetes host de compilaciones distintas.

## 5. Imagen para el Android Emulator del Mac

Se compila en el host Linux y se instala como *system image* del SDK en el Mac:

```bash
# Linux
lunch unbound_sdk_phone64_arm64-cur-userdebug
m -j"$(nproc)" && m emu_img_zip
ls out/target/product/emu64a/sdk-repo-linux-system-images*.zip

# Mac
dest="$ANDROID_HOME/system-images/android-37/unbound"
mkdir -p "$dest" && unzip sdk-repo-linux-system-images*.zip -d "$dest"   # crea arm64-v8a/
avdmanager create avd -n UnboundOS -k "system-images;android-37;unbound;arm64-v8a"
emulator -avd UnboundOS -no-snapshot
```

Si `avdmanager` no reconoce el paquete, comprobar que `arm64-v8a/source.properties` existe en el
zip (lo genera `phone_source.prop_template` de goldfish).

## 6. Firma y distribución

- `userdebug` usa las claves de prueba de AOSP: **solo laboratorio**.
- Para distribución (§7): variante `user`, claves propias de plataforma, APK, AVB y OTA generadas
  fuera del servidor de compilación, con revisión por dos personas; firma de `target_files` y OTA
  con las herramientas de `script/` de GrapheneOS adaptadas a las claves de Unbound OS.
- Las imágenes de Cuttlefish y del emulador nunca se flashean en un teléfono (§12.6).
