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
- En Ubuntu 24.04, `sudo bash scripts/host-setup-ubuntu.sh` instala las dependencias y `repo` y
  crea el usuario de compilación `builder`.

### Windows 11 con WSL2

Un PC con Windows sirve si compila dentro de WSL2. Pasos, como administrador:

1. `wsl --install --no-distribution` y reiniciar. Por SSH ese comando no instala nada (responde
   que WSL no está instalado); en ese caso, activar la característica y usar el paquete oficial:
   ```bat
   dism /online /enable-feature /featurename:Microsoft-Windows-Subsystem-Linux /all /norestart
   curl.exe -L -o wsl.msi https://github.com/microsoft/WSL/releases/download/<versión>/wsl.<versión>.x64.msi
   certutil -hashfile wsl.msi SHA256     & rem comparar con el digest de la release
   msiexec /i wsl.msi /quiet /norestart
   shutdown /r /t 15
   ```
2. `%USERPROFILE%\.wslconfig`, ajustado a la RAM del PC (ejemplo para 16 GB):
   ```ini
   [wsl2]
   memory=13GB
   swap=32GB
   processors=12
   vmIdleTimeout=-1
   [general]
   instanceIdleTimeout=-1
   ```
   Los dos `IdleTimeout=-1` evitan que WSL apague la distribución al cerrar la sesión, que
   cortaría una descarga o una compilación de horas.
3. `wsl --install -d Ubuntu-24.04 --no-launch`, luego
   `wsl -d Ubuntu-24.04 -u root -- bash /mnt/c/<ruta>/host-setup-ubuntu.sh builder` y
   `wsl --terminate Ubuntu-24.04` para aplicar `/etc/wsl.conf` (systemd, usuario por defecto y
   sin la ruta de Windows en el `PATH`).
4. El árbol va en el disco de Linux (`/home/builder`), nunca en `/mnt/c`. Las tareas largas se
   lanzan como unidades de systemd para que sobrevivan a la sesión SSH, por ejemplo:
   ```bash
   sudo systemd-run --unit=unbound-build --uid=builder -E HOME=/home/builder \
     -p LimitNOFILE=1048576 -p StandardOutput=append:/home/builder/build.log \
     -p StandardError=append:/home/builder/build.log \
     bash -c 'cd ~/unbound && bash vendor/unbound/scripts/build-image.sh <producto>'
   ```
   y se siguen con `tail -f ~/build.log` o `systemctl status unbound-build`.
5. Desactivar la suspensión con corriente mientras dure (`powercfg /change standby-timeout-ac 0`).
6. Pausar Windows Update mientras dure la compilación. Un Windows 11 Home reinició tres noches
   seguidas (de 22:20 a 22:45) y cortó la compilación. Tras un corte:
   - en `%LOCALAPPDATA%\Temp\<GUID>` quedan `swap.vhdx` huérfanos de hasta 32 GB, que hay que
     borrar;
   - hay que borrar las salidas de `out/` escritas en los últimos minutos antes de relanzar.

## 2. Árbol de fuentes

```bash
mkdir unbound && cd unbound
repo init -u https://github.com/orelvis15/unbound-os -b main -m unbound.xml \
  --depth=1 --no-clone-bundle --no-use-superproject   # sin historial: ahorra disco
repo sync -c -j8 --no-tags --no-clone-bundle --retry-fetches=3
repo manifest -r -o ../unbound-revision.xml     # registrar revisiones exactas (§14)
bash vendor/unbound/patches/apply.sh            # parches propios, idempotente
bash vendor/unbound/scripts/build-apks.sh       # motor Rust + APK → vendor/unbound/prebuilt
bash vendor/unbound/scripts/build-image.sh unbound_sdk_phone64_arm64-cur-userdebug
```

`build-image.sh` aplica los parches, ejecuta `lunch` y `m` con un número de trabajos acorde a la
RAM (`JOBS=` para fijarlo), genera el zip del emulador en los productos `unbound_sdk_*` y deja
huella y sumas SHA-256 en `$OUT/unbound-build-info.txt`.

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
m -j"$(nproc)" && bash vendor/unbound/scripts/package-emulator.sh "$ANDROID_PRODUCT_OUT"
ls out/target/product/emu64a/sdk-repo-linux-system-images.zip   # 1,6 GB

# Mac
dest="$ANDROID_HOME/system-images/android-37.0/unbound"
mkdir -p "$dest" && unzip sdk-repo-linux-system-images.zip -d "$dest"   # crea arm64-v8a/
avdmanager create avd -n UnboundOS -k "system-images;android-37.0;unbound;arm64-v8a" -d pixel_7
emulator -avd UnboundOS -no-snapshot -feature -Uwb
```

`build-image.sh` ya llama a `package-emulator.sh`. Sustituye a `m emu_img_zip`, que goldfish solo
define para productos llamados `sdk_*` o `gcar_*`: con los nuestros falla con «unknown target».
La carpeta tiene que llamarse `android-37.0`; en `android-37`, `avdmanager` ve el paquete en un
sitio que no espera y lo rechaza. `-feature -Uwb` quita el UWB virtual: el emulador 37.3 lo ofrece
como consola, el servicio de UWB de AOSP no lo puede abrir y se cae cada 5 s (no afecta a lo demás).

Ensayos de fugas sobre la imagen, con sus propias apps: LABORATORIO §3.

## 6. Firma y distribución

- `userdebug` usa las claves de prueba de AOSP: **solo laboratorio**.
- Para distribución (§7): variante `user`, claves propias de plataforma, APK, AVB y OTA generadas
  fuera del servidor de compilación, con revisión por dos personas; firma de `target_files` y OTA
  con las herramientas de `script/` de GrapheneOS adaptadas a las claves de Unbound OS.
- Las imágenes de Cuttlefish y del emulador nunca se flashean en un teléfono (§12.6).
