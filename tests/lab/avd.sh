#!/usr/bin/env bash
# Laboratorio de tres emuladores Android (§11 de la especificación).
#
# Variables opcionales:
#   UNBOUND_API     nivel de API de la imagen (35 por defecto, la de referencia)
#   UNBOUND_TAG     etiqueta de la imagen (google_apis por defecto)
#   UNBOUND_COUNT   número de AVD (3 por defecto: A=5560, B=5562, C=5564)
#   UNBOUND_INSTALL 1 para instalar las APK de apps/ y provisionar el túnel
#                   como propietario del dispositivo (VPN permanente con bloqueo)
#   UNBOUND_HEADLESS 1 para arrancar sin ventana
#
# Usa nombres reservados UnboundLab<API>_N y puertos 5560-5565. No reutilizar
# AVD con datos personales. Para un ensayo limpio, borrar los AVD con
#   avdmanager delete avd -n UnboundLab35_0   (y _1, _2)
set -euo pipefail
: "${ANDROID_HOME:?Define ANDROID_HOME con la ruta del SDK}"
export PATH="$ANDROID_HOME/cmdline-tools/latest/bin:$ANDROID_HOME/platform-tools:$ANDROID_HOME/emulator:$PATH"
for tool in sdkmanager avdmanager emulator adb; do
  command -v "$tool" >/dev/null || { echo "Falta $tool" >&2; exit 1; }
done
case "$(uname -m)" in
  arm64|aarch64) abi=arm64-v8a ;;
  x86_64) abi=x86_64 ;;
  *) echo "Arquitectura sin validar"; exit 1 ;;
esac
api="${UNBOUND_API:-35}"
tag="${UNBOUND_TAG:-google_apis}"
count="${UNBOUND_COUNT:-3}"
here="$(cd "$(dirname "$0")" && pwd)"
repo="$(cd "$here/../.." && pwd)"
pkg="system-images;android-$api;$tag;$abi"
sdkmanager "platform-tools" "emulator" "$pkg"
emulator -accel-check
adb start-server
out=$(mktemp -d "$PWD/avd-run.XXXXXX")
echo "Resultados en $out"
emulator -version > "$out/version.txt"
emulator -list-avds > "$out/avds.txt"
window=()
[[ "${UNBOUND_HEADLESS:-0}" == 1 ]] && window=(-no-window)
for ((i = 0; i < count; i++)); do
  name="UnboundLab${api}_$i"
  port=$((5560 + 2 * i))
  serial="emulator-$port"
  if adb devices | grep -q "^$serial[[:space:]]"; then
    echo "Puerto ocupado por $serial"; exit 1
  fi
  if ! grep -Fxq "$name" "$out/avds.txt"; then
    avdmanager create avd -n "$name" -k "$pkg" <<< no
  fi
  emulator -avd "$name" -port "$port" -no-snapshot "${window[@]}" \
    -tcpdump "$out/$name.pcap" >"$out/$name.log" 2>&1 &
  pid=$!
  echo "$pid" > "$out/$name.pid"
  ready=0
  for attempt in {1..150}; do
    kill -0 "$pid" 2>/dev/null || { tail "$out/$name.log"; exit 1; }
    boot=$(adb -s "$serial" shell getprop sys.boot_completed 2>/dev/null | tr -d '\r' || true)
    if [[ "$boot" == 1 ]]; then ready=1; break; fi
    sleep 2
  done
  [[ "$ready" == 1 ]] || { echo "Tiempo agotado en $name"; exit 1; }
  adb -s "$serial" shell getprop ro.build.fingerprint > "$out/$name.build"
  adb -s "$serial" shell pm list features > "$out/$name.features"
  adb -s "$serial" shell ip route > "$out/$name.routes"
  if [[ "${UNBOUND_INSTALL:-0}" == 1 ]]; then
    bash "$here/install-apps.sh" "$serial" | tee "$out/$name.install"
  fi
  echo "$name listo en $serial"
done
