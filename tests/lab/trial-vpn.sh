#!/usr/bin/env bash
# Ensayo VPN (WireGuard) en una sesión capturada (§11, §13).
#
#   docker compose -f tests/lab/wg-server/docker-compose.yml up -d wg-lab-1
#   bash tests/lab/wg-server/make-lab-bundles.sh lab-1
#   bash tests/lab/trial-vpn.sh UnboundLab35_0 5560 tests/lab/out/lab-1-peer1.unbound
#
# Importa el paquete firmado, pide el modo VPN, espera READY_VPN, lanza la
# sonda y cierra la sesión. Único extremo autorizado: 10.0.2.2:51820/udp.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
avd="${1:?AVD}"; port="${2:?puerto}"; bundle="${3:?paquete .unbound}"
endpoint="${UNBOUND_WG_ENDPOINT:-10.0.2.2:51820/udp}"
serial="emulator-$port"
: "${ANDROID_HOME:?Define ANDROID_HOME}"
export PATH="$ANDROID_HOME/platform-tools:$PATH"
a() { adb -s "$serial" "$@"; }
pkg=com.neomambi.unbound.tunnel
bash "$here/session.sh" start "$avd" "$port"
states="$here/out/sessions/$serial/estados.log"
save_states() { a logcat -d -s UnboundTunnel | grep estado >> "$states" || true; }
a shell mkdir -p "/sdcard/Android/data/$pkg/files"
a push "$bundle" "/sdcard/Android/data/$pkg/files/bundle.unbound" >/dev/null
a logcat -c || true  # Android 8 a veces no puede vaciarlo; se filtra por etiqueta
a shell am start -n "$pkg/.LabControlActivity" --ez import true >/dev/null
sleep 3
a logcat -d -s UnboundLab | sed -n 's/.*UnboundLab: //p' | tee "$here/out/sessions/$serial/import.log"
a logcat -c || true  # Android 8 a veces no puede vaciarlo; se filtra por etiqueta
a shell am start -n "$pkg/.LabControlActivity" --ei mode 2 >/dev/null
ok=0
for _ in {1..90}; do
  if a logcat -d -s UnboundTunnel | grep -q "estado READY_VPN"; then ok=1; break; fi
  sleep 1
done
save_states
if [[ $ok == 1 ]]; then
  echo "READY_VPN verificado"
  bash "$here/run-probe.sh" "$serial" NET-VPN
else
  echo "VPN no llegó a READY en 90 s; estados:"
  tail -5 "$states" | sed 's/.*UnboundTunnel: //'
fi
a logcat -c || true  # Android 8 a veces no puede vaciarlo; se filtra por etiqueta
a shell am start -n "$pkg/.LabControlActivity" --ei mode 0 >/dev/null
sleep 3
save_states
bash "$here/session.sh" stop "$serial" --allow "$endpoint"
