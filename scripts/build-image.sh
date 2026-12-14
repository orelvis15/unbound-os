#!/usr/bin/env bash
# Compila una imagen de Unbound OS en un árbol ya sincronizado (ver
# docs/COMPILACION.md). Ejecutar desde la raíz del árbol:
#
#   bash vendor/unbound/scripts/build-image.sh unbound_sdk_phone64_arm64-cur-userdebug
#
# JOBS limita los trabajos en paralelo (por defecto, uno por cada 1,5 GB de
# RAM, entre 2 y nproc): en hosts con poca memoria la compilación falla por
# falta de RAM antes que por CPU. Con menos de 32 GB de RAM, si GOMEMLIMIT no
# está definido se fija en el 75 % de la RAM: soong_build (Go) se lo pasa al
# análisis del árbol, que sin límite deja crecer el montón muy por encima de la
# RAM y se queda horas intercambiando con el disco. Los productos del emulador
# (unbound_sdk_*) también generan el zip de system image para el SDK.
set -euo pipefail

target="${1:?uso: build-image.sh <producto>-<release>-<variante>}"
top="$(pwd)"
[[ -f build/envsetup.sh && -d vendor/unbound ]] || {
  echo "ejecutar desde la raíz del árbol (falta build/envsetup.sh o vendor/unbound)" >&2
  exit 1
}
[[ -f vendor/unbound/prebuilt/Android.bp ]] || {
  echo "falta vendor/unbound/prebuilt: ejecutar scripts/build-apks.sh o copiarlo" >&2
  exit 1
}

mem_kb=$(awk '/^MemTotal:/ {print $2}' /proc/meminfo)
if [[ -z "${GOMEMLIMIT:-}" ]] && (( mem_kb < 32 * 1024 * 1024 )); then
  export GOMEMLIMIT="$(( mem_kb * 3 / 4 / 1024 ))MiB"
fi
if [[ -z "${JOBS:-}" ]]; then
  JOBS=$(( mem_kb * 2 / 3 / 1024 / 1024 ))
  (( JOBS < 2 )) && JOBS=2
  (( JOBS > $(nproc) )) && JOBS=$(nproc)
fi

bash vendor/unbound/patches/apply.sh

# envsetup.sh y lunch leen variables sin definir.
set +u
# shellcheck disable=SC1091
source build/envsetup.sh
lunch "$target"
set -u

echo "compilando $target con -j$JOBS en $top${GOMEMLIMIT:+ (GOMEMLIMIT=$GOMEMLIMIT)}"
m -j"$JOBS"
if [[ "$TARGET_PRODUCT" == unbound_sdk_* ]]; then
  m -j"$JOBS" emu_img_zip
fi

out="$ANDROID_PRODUCT_OUT"
{
  echo "producto: $target"
  echo "fecha: $(date -u +%FT%TZ)"
  grep -h '^ro.build.fingerprint=' "$out"/system/build.prop 2>/dev/null || true
  (cd "$out" && sha256sum ./*.img ./sdk-repo-*.zip 2>/dev/null) || true
} | tee "$out/unbound-build-info.txt"
