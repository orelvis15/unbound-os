#!/usr/bin/env bash
# Ensayo protegido de referencia en una sesión capturada (§13):
#   1. arranque en frío con captura completa
#   2. instala la APK del túnel indicada y reinicia dentro de la sesión
#   3. NET-01 en modo bloqueo, 4. sonda en modo Tor tras READY_TOR
#   5. cierra la sesión y emite el veredicto sobre todas las etiquetas
#
#   bash tests/lab/trial-protected.sh UnboundLab35_0 5560 apps/tunnel/build/outputs/apk/debug/tunnel-debug.apk
#
# BUNDLE=<paquete firmado> importa ese paquete antes del modo Tor (por ejemplo,
# puentes obfs4 creados con bundle/make_bundle.py --bridge).
#
# UI=rust cambia los modos desde la pantalla en Rust (apps/ui-settings, APP-6)
# tocando la opción y confirmando, en vez de con LabControlActivity; cada
# cambio debe dejar exactamente un setMode aceptado de esa app. Es la única
# forma en una imagen de Unbound OS, que se ensaya con sus propias apps:
#
#   UI=rust bash tests/lab/trial-protected.sh UnboundOS 5580
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
avd="${1:?AVD}"; port="${2:?puerto}"; apk="${3:-}"
serial="emulator-$port"
: "${ANDROID_HOME:?Define ANDROID_HOME}"
export PATH="$ANDROID_HOME/platform-tools:$PATH"
a() { adb -s "$serial" "$@"; }
# shellcheck source=tests/lab/reboot.sh
source "$here/reboot.sh"
wait_state() {  # $1 = estado esperado, $2 = segundos
  for _ in $(seq 1 "$2"); do
    a logcat -d -s UnboundTunnel | grep -q "estado $1" && return 0
    sleep 1
  done
  return 1
}
bash "$here/session.sh" start "$avd" "$port"
if unbound_rom; then
  [[ -z "$apk" && "${UI:-}" == rust ]] || { echo "en la ROM: UI=rust y sin APK (no lleva LabControlActivity)" >&2; exit 2; }
  reboot_session
elif [[ -n "$apk" ]]; then
  a install -r -g "$apk" >/dev/null
  reboot_session
fi
if [[ "${UI:-}" == rust ]]; then
  root="$(cd "$here/../.." && pwd)"
  unbound_rom || a install -r "$root/apps/ui-settings/build/outputs/apk/release/ui-settings-release.apk" >/dev/null
  a install -r "$root/tests/reference/uidriver/build/outputs/apk/debug/uidriver-debug.apk" >/dev/null
fi
for _ in {1..30}; do a shell ip addr show tun0 >/dev/null 2>&1 && break; sleep 2; done
echo "lockdown=$(a shell settings get secure always_on_vpn_lockdown | tr -d '\r') tun0=$(a shell ip -4 -o addr show tun0 | awk '{print $4}')"
# Qué implementación de la lógica de control arrancó (Java o Rust, según la APK).
logic=$(a logcat -d -s UnboundTunnel | grep -o "lógica de control [a-z]*" | tail -1)
echo "${logic:-lógica de control: sin registro}" | tee "$here/out/sessions/$serial/logica.txt"
if [[ -n "${BUNDLE:-}" ]]; then
  a push "$BUNDLE" /sdcard/Android/data/com.neomambi.unbound.tunnel/files/bundle.unbound >/dev/null
  a shell am start -n com.neomambi.unbound.tunnel/.LabControlActivity --ez import true >/dev/null
  sleep 3
  echo "paquete: $(a logcat -d -s UnboundLab | grep -o 'import [A-Z_]*' | tail -1)"
fi
a logcat -c || true  # Android 8 a veces no puede vaciarlo; se filtra por etiqueta
states="$here/out/sessions/$serial/estados.log"
set_mode() {  # $1 = modo
  if [[ "${UI:-}" == rust ]]; then
    python3 "$here/ui_mode.py" "$serial" "$1" | tee -a "$here/out/sessions/$serial/ui.log"
  else
    a shell am start -n com.neomambi.unbound.tunnel/.LabControlActivity --ei mode "$1" >/dev/null
  fi
}
save_states() { a logcat -d -s UnboundTunnel | grep -E "estado|perfil" >> "$states" || true; }
set_mode 0
sleep 5
save_states
bash "$here/run-probe.sh" "$serial" NET-01-bloqueo
a logcat -c || true  # Android 8 a veces no puede vaciarlo; se filtra por etiqueta
set_mode 1
if [[ "${EXPECT:-tor}" == blocked ]]; then
  # NET-05 (puentes inalcanzables): con puentes, el motor reintenta la sonda
  # hasta 300 s y entonces bloquea con una causa. Debe acabar BLOCKED, sin fugas.
  # Cada cambio de modo emite antes «BLOCKED … cambio de modo»: no cuenta.
  final_block() { a logcat -d -s UnboundTunnel | grep "estado BLOCKED gen=[1-9]" | grep -v "cambio de modo\|bloqueo elegido" || true; }
  got=""
  for _ in $(seq 1 420); do got=$(final_block | tail -1); [[ -n "$got" ]] && break; sleep 1; done
  if [[ -n "$got" ]]; then
    echo "BLOCKED con causa: $(echo "$got" | grep -o 'BLOCKED gen=[0-9]* causa=.*')"
  else
    echo "no llegó a BLOCKED en 420 s; estados:"
    a logcat -d -s UnboundTunnel | grep estado | tail -5
  fi
elif wait_state READY_TOR 240; then
  echo "READY_TOR verificado"
  save_states
  bash "$here/run-probe.sh" "$serial" NET-TOR
else
  echo "Tor no llegó a READY en 240 s; estados:"
  a logcat -d -s UnboundTunnel | grep estado | tail -5
fi
save_states
set_mode 0
bash "$here/session.sh" stop "$serial"
