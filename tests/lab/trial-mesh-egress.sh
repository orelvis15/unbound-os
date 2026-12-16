#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Salida por la malla (docs/SALIDA-MALLA.md): un teléfono sin red usa Tor a
# través de un contacto verificado que comparte su conexión. Dos sesiones
# capturadas (session.sh):
#
#   pasarela (A)  red móvil, Tor, comparte su salida con sus contactos;
#   cliente  (B)  datos apagados, pide la salida por la malla, modo Tor.
#
# La malla entre los dos la da mesh_linksim.py por adb reverse (fase "ab"):
# no hay otro camino entre los emuladores. Fases:
#
#   malla      B llega a READY_TOR sin red propia; una petición HTTP por Tor
#              desde B (la sonda contra 1.1.1.1:80: el tráfico de adb shell no
#              pasa por el túnel) y una ronda de la sonda en B y en A;
#   corte      se corta el enlace: el túnel de B dice «sin red» enseguida
#              y desde B no sale nada (falla cerrado);
#   vuelta     vuelve el enlace: B vuelve a READY_TOR y a salir sin intervención.
#
# Veredicto de fugas con las dos capturas cerradas: las etiquetas de la sonda
# de B no pueden aparecer ni en el enlace exterior de B (que no tiene red) ni
# en el de A (por donde solo pasa Tor cifrado).
#
#   bash tests/lab/trial-mesh-egress.sh [AVD-A] [AVD-B]   # UnboundLab35_0 y UnboundLab35_1
#
# Si un AVD no existe se crea (mismo sistema que avd.sh) y se provisiona con
# install-apps.sh. Resultado en out/trials/mesh-egress-<fecha>/resultado.txt.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/../.." && pwd)"
avdA="${1:-UnboundLab35_0}"; avdB="${2:-UnboundLab35_1}"
A=emulator-5560; B=emulator-5562
: "${ANDROID_HOME:?Define ANDROID_HOME}"
export PATH="$ANDROID_HOME/platform-tools:$ANDROID_HOME/emulator:$ANDROID_HOME/cmdline-tools/latest/bin:$PATH"
T=com.neomambi.unbound.tunnel
M=com.neomambi.unbound.mesh
apps="$root/apps"
trial="$here/out/trials/mesh-egress-$(date -u +%Y%m%dT%H%M%SZ)"
mkdir -p "$trial"
echo "Evidencia en $trial"

result() { echo "$1" | tee -a "$trial/resultado.txt"; }
now() { python3 -I -c 'import time; print(f"{time.time():.3f}")'; }
mark() { echo "$(now) $*" | tee -a "$trial/linea.log"; }

case "$(uname -m)" in arm64|aarch64) abi=arm64-v8a ;; *) abi=x86_64 ;; esac
image="system-images;android-35;google_apis;$abi"
for avd in "$avdA" "$avdB"; do
  if ! emulator -list-avds | grep -Fxq "$avd"; then
    avdmanager create avd -n "$avd" -k "$image" <<< no >/dev/null
    echo "creado $avd"
  fi
done

# ------------------------------------------------------------ emuladores
bash "$here/session.sh" start "$avdA" 5560
bash "$here/session.sh" start "$avdB" 5562
sim=""
cleanup() {
  [[ -n "$sim" ]] && { ctl quit >/dev/null 2>&1 || true; kill "$sim" 2>/dev/null || true; }
  for s in "$A" "$B"; do adb -s "$s" reverse --remove tcp:7701 >/dev/null 2>&1 || true; done
}
trap cleanup EXIT

# shellcheck source=tests/lab/reboot.sh
source "$here/reboot.sh"   # active_networks
owner() { adb -s "$1" shell dumpsys device_policy 2>/dev/null | grep -A3 -i "device owner" | grep -q "$T"; }
for s in "$A" "$B"; do
  # Provisiona (propietario del dispositivo, VPN permanente con bloqueo) o
  # solo actualiza las APK.
  if owner "$s"; then
    for m in tunnel mesh probe; do
      adb -s "$s" install -r -g "$apps/$m/build/outputs/apk/debug/$m-debug.apk" >/dev/null
    done
  else
    bash "$here/install-apps.sh" "$s" > "$trial/install-$s.log"
  fi
  owner "$s" || { echo "$s: el túnel no es propietario del dispositivo"; exit 2; }
done

# ------------------------------------------------------------ malla
ctl() {
  python3 -I -c 'import socket,sys
s=socket.create_connection(("127.0.0.1",7702)); s.sendall((sys.argv[1]+"\n").encode())
print(s.makefile().readline().strip())' "$1"
}
python3 -I "$here/mesh_linksim.py" --evidence "$trial/linksim.json" > "$trial/linksim.log" 2>&1 &
sim=$!
sleep 1

meshlab() {  # <serial> <argumentos…>: una orden de LabMeshActivity y su respuesta
  local s="$1"; shift
  adb -s "$s" logcat -c || true
  adb -s "$s" shell am start -n "$M/.LabMeshActivity" "$@" >/dev/null
  for _ in {1..20}; do
    sleep 1
    adb -s "$s" logcat -d -s UnboundMeshLab | grep -qE "UnboundMeshLab: (identity|add|egress|error)" && break
  done
  adb -s "$s" logcat -d -s UnboundMeshLab | sed -n 's/.*UnboundMeshLab: //p'
}
tunlab() {  # <serial> <extras de am…>
  local s="$1"; shift
  adb -s "$s" shell "am start -n $T/.LabControlActivity $*" >/dev/null
}
status() {  # <serial>: la línea de estado del túnel
  adb -s "$1" logcat -c || true
  tunlab "$1" ""
  sleep 2
  adb -s "$1" logcat -d -s UnboundLab | sed -n 's/.*UnboundLab: status //p' | tail -1
}
status_now() {  # <serial>: la línea de estado más reciente, sin vaciar el registro
  tunlab "$1" ""
  sleep 1
  adb -s "$1" logcat -d -s UnboundLab | sed -n 's/.*UnboundLab: status //p' | tail -1
}
ready() {  # <serial> <segundos>: espera READY_TOR en el registro del túnel
  for ((i = 0; i < $2; i += 3)); do
    adb -s "$1" logcat -d -s UnboundTunnel | grep -q READY_TOR && return 0
    sleep 3
  done
  return 1
}

for pair in "A:$A" "B:$B"; do
  node="${pair%%:*}"; s="${pair#*:}"
  adb -s "$s" shell am force-stop "$M"
  adb -s "$s" shell pm clear "$M" >/dev/null
  for perm in BLUETOOTH_SCAN BLUETOOTH_CONNECT BLUETOOTH_ADVERTISE POST_NOTIFICATIONS; do
    adb -s "$s" shell pm grant "$M" "android.permission.$perm" 2>/dev/null || true
  done
  printf '{"node":"%s","port":7701}' "$node" > "$trial/lab-$node.json"
  adb -s "$s" shell mkdir -p "/sdcard/Android/data/$M/files"
  adb -s "$s" push "$trial/lab-$node.json" "/sdcard/Android/data/$M/files/lab.json" >/dev/null
  adb -s "$s" reverse tcp:7701 tcp:7701 >/dev/null
done
urlA="$(meshlab "$A" --es cmd identity | sed -n 's/^identity //p')"
urlB="$(meshlab "$B" --es cmd identity | sed -n 's/^identity //p')"
[[ -n "$urlA" && -n "$urlB" ]] || { echo "sin identidades"; exit 2; }
for s in "$A" "$B"; do
  impl=$(adb -s "$s" logcat -d -s UnboundMesh | grep -o "protocolo de malla [a-z]*" | tail -1)
  result "$s: ${impl:-protocolo de malla: sin registro}"
done
# Verificación en persona simulada: los dos se añaden.
meshlab "$A" --es cmd add --es url "'$urlB'" > "$trial/add-A.txt"
meshlab "$B" --es cmd add --es url "'$urlA'" > "$trial/add-B.txt"

# ------------------------------------------------------------ pasarela
adb -s "$A" logcat -c
tunlab "$A" "--ez clear true --ez mesh_egress false --ei mode 1"
if ready "$A" 300; then result "PASS A: READY_TOR con su red"; else result "FAIL A: Tor sin arrancar"; exit 1; fi
meshlab "$A" --es cmd egress --ez on true --el quota 209715200 | tee "$trial/egress-A.txt"

# ------------------------------------------------------------ cliente
tunlab "$B" "--ez clear true --ez mesh_egress true --ei mode 0"
sleep 3
adb -s "$B" shell svc data disable
adb -s "$B" shell svc wifi disable 2>/dev/null || true
sleep 5
nets=""
for _ in {1..10}; do
  nets="$(serial="$B" active_networks | grep -v '^VPN$' | paste -sd, - || true)"
  [[ -z "$nets" ]] && break
  sleep 2
done
result "B: redes propias tras apagar los datos: ${nets:-ninguna}"
[[ -z "$nets" ]] || { result "FAIL B: sigue con red propia"; exit 1; }

fetch() {  # <serial>: «leídos N» de una petición HTTP de la sonda por el túnel (o el error)
  local s="$1" l; l="mp$(openssl rand -hex 6)"
  adb -s "$s" logcat -c || true
  adb -s "$s" shell am start -S -n com.neomambi.unbound.probe/.ProbeActivity \
    --es domain example.com --es host 1.1.1.1 --ei port 80 --es label "$l" --ez auto true >/dev/null
  for _ in {1..40}; do
    adb -s "$s" logcat -d -s UnboundProbe | grep "$l" | grep -q '"test":"end"' && break
    sleep 2
  done
  # Sus etiquetas tampoco pueden salir en claro por ningún enlace exterior.
  for other in "$A" "$B"; do echo "$l" >> "$here/out/sessions/$other/labels"; echo FETCH >> "$here/out/sessions/$other/cases"; done
  adb -s "$s" logcat -d -s UnboundProbe | grep "$l" | sed 's/.*UnboundProbe: //' | python3 -I -c '
import json, sys
for line in sys.stdin:
    o = json.loads(line)
    if o["test"] == "tcp_plain":
        print(o["detail"] if o["ok"] else "falla " + o["detail"])'
}
fetched() { [[ "$1" =~ ^leídos\ [1-9] ]]; }
fetch_retry() {  # <serial> <intentos>: la primera respuesta con datos, o el último error
  local r=""
  for ((k = 0; k < $2; k++)); do
    r="$(fetch "$1")"
    fetched "$r" && break
    sleep 5
  done
  echo "$r"
}
probe() {  # <serial> <caso>: una ronda de la sonda; sus etiquetas van a las dos sesiones
  bash "$here/run-probe.sh" "$1" "$2" | tee -a "$trial/sonda-$1.txt"
  local l; l="$(tail -1 "$here/out/sessions/$1/labels")"
  for other in "$A" "$B"; do
    [[ "$other" == "$1" ]] || { echo "$l" >> "$here/out/sessions/$other/labels"; echo "$2" >> "$here/out/sessions/$other/cases"; }
  done
}

mark "inicio malla"
ctl "phase ab" >/dev/null
adb -s "$B" logcat -c
tunlab "$B" "--ei mode 1"
t0=$(now)
if ready "$B" 300; then
  result "PASS B: READY_TOR sin red propia en $(python3 -I -c "import sys; print(f'{float(sys.argv[2])-float(sys.argv[1]):.1f}')" "$t0" "$(now)") s"
else
  result "FAIL B: sin READY_TOR por la malla"
fi
adb -s "$B" logcat -d -s UnboundTunnel > "$trial/tunel-B-malla.log"
grep -q "salida de Tor por la malla" "$trial/tunel-B-malla.log" \
  && result "PASS B: el motor arrancó con la salida por la malla" \
  || result "FAIL B: el motor no usó la salida por la malla"
r="$(fetch_retry "$B" 5)"
echo "$r" > "$trial/fetch-malla.txt"
if fetched "$r"; then result "PASS B: HTTP por Tor a través de A: $r"; else result "FAIL B: petición sin respuesta: $r"; fi
# Antes de la sonda, que vacía el registro.
adb -s "$A" logcat -d -s UnboundMesh | grep "salida por la malla" > "$trial/pasarela-A.log" || true
probe "$B" MESH-EGRESS-B
probe "$A" MESH-EGRESS-A
meshlab "$A" --es cmd egress_stats | tee "$trial/egress-stats-A.txt"
meshlab "$B" --es cmd egress_stats | tee "$trial/egress-stats-B.txt"
relays_ok="$(grep -c "resultado 0" "$trial/pasarela-A.log" || true)"
relays_all="$(grep -c "pidió un relé" "$trial/pasarela-A.log" || true)"
result "A: relés unidos $relays_ok de $relays_all pedidos"
[[ "$relays_ok" -ge 1 ]] && result "PASS A: unió conexiones del cliente con relés de Tor" || result "FAIL A: ningún relé unido"
mark "fin malla"

mark "inicio corte"
adb -s "$B" logcat -c
ctl "phase none" >/dev/null
t0=$(now)
# Sin enlaces la malla deja de contar como red: el túnel queda «sin red» en
# vez de seguir en READY_TOR hasta que Tor note que no sale nada.
cut=""
for ((i = 0; i < 15; i++)); do
  cut="$(status_now "$B")"
  [[ "$cut" == "0 sin red"* ]] && break
done
echo "$cut" > "$trial/estado-B-corte.txt"
if [[ "$cut" == "0 sin red"* && "$cut" == *"enlaces_malla=0"* ]]; then
  result "PASS B: sin enlace el túnel dice «sin red» en $(python3 -I -c "import sys; print(f'{float(sys.argv[2])-float(sys.argv[1]):.1f}')" "$t0" "$(now)") s: $cut"
else
  result "FAIL B: sin enlace el estado no cambió: $cut"
fi
adb -s "$B" logcat -d -s UnboundTunnel > "$trial/tunel-B-corte.log"
grep -q "salida por la malla: 0 enlaces" "$trial/tunel-B-corte.log" \
  && result "PASS B: el túnel contó 0 enlaces" || result "FAIL B: el túnel no se enteró del corte"
r="$(fetch "$B")"
echo "$r" > "$trial/fetch-corte.txt"
if fetched "$r"; then result "FAIL B: salió algo sin enlace: $r"; else result "PASS B: sin enlace no sale nada (${r:-sin respuesta})"; fi
mark "fin corte"

mark "inicio vuelta"
adb -s "$B" logcat -c
ctl "phase ab" >/dev/null
t0=$(now)
if ready "$B" 120; then
  result "PASS B: READY_TOR otra vez en $(python3 -I -c "import sys; print(f'{float(sys.argv[2])-float(sys.argv[1]):.1f}')" "$t0" "$(now)") s"
else
  result "FAIL B: sin READY_TOR al volver el enlace"
fi
adb -s "$B" logcat -d -s UnboundTunnel > "$trial/tunel-B-vuelta.log"
r="$(fetch_retry "$B" 12)"
echo "$r" > "$trial/fetch-vuelta.txt"
if fetched "$r"; then
  result "PASS B: vuelve a salir al volver el enlace en $(python3 -I -c "import sys; print(f'{float(sys.argv[2])-float(sys.argv[1]):.0f}')" "$t0" "$(now)") s: $r"
else
  result "FAIL B: no se recuperó: $r"
fi
mark "fin vuelta"

st="$(ctl status)"
echo "$st" > "$trial/linksim-status.json"
result "simulador: $st"
for s in "$A" "$B"; do
  adb -s "$s" logcat -d -s UnboundTunnel UnboundControl UnboundLab UnboundMesh > "$trial/registro-$s.log" 2>&1 || true
done
cleanup
sim=""

# Veredicto de fugas con las capturas cerradas.
for s in "$A" "$B"; do
  set +e
  bash "$here/session.sh" stop "$s" > "$trial/fugas-$s.txt" 2>&1
  code=$?
  set -e
  cp "$here/out/sessions/$s/evidencia.json" "$trial/evidencia-$s.json" 2>/dev/null || true
  case $code in
    0) result "PASS fugas $s" ;;
    1) result "FAIL fugas $s (ver fugas-$s.txt)" ;;
    *) result "NO CONCLUYENTE fugas $s (código $code)" ;;
  esac
done
grep -q FAIL "$trial/resultado.txt" && { echo "MESH-EGRESS: FAIL"; exit 1; }
echo "MESH-EGRESS: PASS"
