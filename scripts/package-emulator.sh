#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Empaqueta la imagen del Android Emulator ya compilada (docs/COMPILACION.md §5).
# Desde la raíz del árbol, tras `m`:
#
#   bash vendor/unbound/scripts/package-emulator.sh out/target/product/emu64a
#
# Hace lo mismo que `m emu_img_zip`, que goldfish solo define para productos
# llamados sdk_* o gcar_* (emu_img_zip.mk), y sin copiar antes los 9 GB de
# imágenes. Deja sdk-repo-linux-system-images.zip en ese mismo directorio.
set -euo pipefail
out="$(cd "${1:?uso: package-emulator.sh <directorio del producto>}" && pwd)"
zip=prebuilts/build-tools/linux-x86/bin/soong_zip
[[ -x "$zip" ]] || { echo "ejecutar desde la raíz del árbol: falta $zip" >&2; exit 1; }
prop() { sed -n "s/^$1=//p" "$out/system/build.prop" | head -1; }
abi="$(prop ro.system.product.cpu.abilist64 | cut -d, -f1)"
[[ -n "$abi" ]] || abi="$(prop ro.product.cpu.abi)"
: "${abi:?sin arquitectura en system/build.prop}"

stage="$out/emulator-stage"
rm -rf "$stage"
trap 'rm -rf "$stage"' EXIT
mkdir -p "$stage/$abi"
# Nombre en el paquete = fichero del producto.
for pair in system.img=system-qemu.img vendor.img=vendor-qemu.img ramdisk.img=ramdisk-qemu.img \
    build.prop=system/build.prop VerifiedBootParams.textproto advancedFeatures.ini kernel-ranchu \
    kernel_cmdline.txt encryptionkey.img; do
  file="$out/${pair#*=}"
  [[ -f "$file" ]] || { echo "falta $file: ¿terminó la compilación?" >&2; exit 1; }
  ln -s "$file" "$stage/$abi/${pair%%=*}"
done
cp -R "$out/data" "$stage/$abi/data"
cat > "$stage/$abi/source.properties" <<PROPS
Pkg.Desc=Unbound OS System Image
Pkg.UserSrc=false
Pkg.Revision=1
AndroidVersion.ApiLevel=$(prop ro.build.version.sdk)
AndroidVersion.IsBaseSdk=true
SystemImage.Abi=$abi
SystemImage.GpuSupport=true
SystemImage.TagId=unbound
SystemImage.TagDisplay=Unbound OS
PROPS
target="$out/sdk-repo-linux-system-images.zip"
rm -f "$target"
"$zip" -symlinks=false -o "$target" -C "$stage" -D "$stage/$abi"
echo "$target ($(du -h "$target" | cut -f1))"
