#!/usr/bin/env bash
# Prepara un emulador para las pruebas de interfaz (tests/ui/e2e*.py): instala
# el túnel debug, las apps en Rust (B), las referencias en Compose (A) y el
# driver, el lector y el teclado de pruebas.
#
#   bash tests/ui/install.sh emulator-5570
#
# El túnel se instala sin más: no es propietario del dispositivo (como en
# tests/lab/install-apps.sh), porque e2e_status y e2e_import lo inhabilitan con
# `pm disable-user` y Android no deja inhabilitar al propietario.
#
# Emulador usado: AVD UnboundUi35 (pixel_7, system-images;android-35;
# google_apis;arm64-v8a, 4 GB), arrancado con
#   emulator -avd UnboundUi35 -port 5570 -no-snapshot -no-boot-anim -no-window
#
# Requisitos: compilar antes
#   bash rust/scripts/build-android.sh arm64-v8a
#   for app in settings mesh counter appearance peers chat launcher; do
#     bash rust/scripts/build-ui-apps.sh "$app" arm64-v8a; done
#   (cd apps && ./gradlew assembleDebug assembleRelease)
#   (cd tests/reference && ./gradlew assembleDebug assembleRelease)
set -euo pipefail
serial="${1:?Uso: install.sh <serial>}"
repo="$(cd "$(dirname "$0")/../.." && pwd)"
adb_() { "${ANDROID_HOME:-$HOME/Library/Android/sdk}/platform-tools/adb" -s "$serial" "$@"; }
apks=(
  apps/tunnel/build/outputs/apk/debug/tunnel-debug.apk
  apps/ui-settings/build/outputs/apk/release/ui-settings-release.apk
  apps/mesh/build/outputs/apk/debug/mesh-debug.apk
  tests/reference/status-compose/build/outputs/apk/release/status-compose-release.apk
  tests/reference/mesh-compose/build/outputs/apk/release/mesh-compose-release.apk
  tests/reference/uidriver/build/outputs/apk/debug/uidriver-debug.apk
  tests/reference/uiime/build/outputs/apk/debug/uiime-debug.apk
  tests/reference/uireader/build/outputs/apk/debug/uireader-debug.apk
)
for apk in "${apks[@]}"; do
  [[ -f "$repo/$apk" ]] || { echo "falta $apk" >&2; exit 1; }
  adb_ install -r -g "$repo/$apk" >/dev/null
  echo "instalada $(basename "$apk")"
done
