#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# MESH-01 (§11): A envía a C sin enlace directo; B guarda y reenvía.
#
#   bash tests/lab/mesh-trial.sh [apk] [serial-A] [serial-B] [serial-C]
#
# Requisitos: tres AVD arrancados (por defecto emulator-5560/5562/5564) y la
# APK debug de UnboundMesh (adaptador de laboratorio). Solo datos sintéticos.
# APK_A, APK_B y APK_C instalan otra APK en un nodo (por ejemplo, una red mixta
# con el protocolo en Java en B y en Rust en A y C).
#
# Fases del simulador: none → ab (A entrega a B) → none (A se va; B reinicia
# y debe conservar la cola) → bc (B entrega a C) → ab (el recibo vuelve a A).
# Se comprueba: estados RELAY_ACCEPTED y DELIVERED en A, entrega única en C,
# persistencia en B y cero tramas A–C en el simulador.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
repo="$(cd "$here/../.." && pwd)"
apk="${1:-$repo/apps/mesh/build/outputs/apk/debug/mesh-debug.apk}"
A="${2:-emulator-5560}"; B="${3:-emulator-5562}"; C="${4:-emulator-5564}"
: "${ANDROID_HOME:?Define ANDROID_HOME}"
export PATH="$ANDROID_HOME/platform-tools:$PATH"
pkg=com.neomambi.unbound.mesh
out="$here/out/mesh/$(date -u +%Y%m%dT%H%M%SZ)"
mkdir -p "$out"

ctl() {
  python3 -I -c 'import socket,sys
s=socket.create_connection(("127.0.0.1",7702)); s.sendall((sys.argv[1]+"\n").encode())
print(s.makefile().readline().strip())' "$1"
}
# lab <serial> <argumentos de am start...>: ejecuta una orden y devuelve su registro
lab() {
  local s="$1"; shift
  adb -s "$s" logcat -c || true  # Android 8 a veces no puede vaciarlo; se filtra por etiqueta
  adb -s "$s" shell am start -n "$pkg/.LabMeshActivity" "$@" >/dev/null
  for _ in {1..20}; do
    sleep 1
    if adb -s "$s" logcat -d -s UnboundMeshLab | grep -qE "UnboundMeshLab: (identity|add|contacts|sent|relay|state|queue|inbox end|error|discovery|purge)"; then
      break
    fi
  done
  adb -s "$s" logcat -d -s UnboundMeshLab | sed -n 's/.*UnboundMeshLab: //p'
}
contact_id() {  # <serial> <apodo>
  lab "$1" --es cmd contacts | sed -n 's/^contacts //p' | python3 -I -c '
import json,sys
for c in json.load(sys.stdin):
    if c["nickname"] == sys.argv[1]:
        print(c["id"]); break' "$2"
}
state_of() {  # <serial> <id>
  lab "$1" --es cmd state --es id "$2" | sed -n "s/^state $2 //p"
}
wait_state() {  # <serial> <id> <estado> <segundos>
  for _ in $(seq 1 $(( $4 / 3 ))); do
    [[ "$(state_of "$1" "$2")" == "$3" ]] && return 0
    sleep 3
  done
  return 1
}
result() { echo "$1" | tee -a "$out/resultado.txt"; }

echo "Evidencia en $out"
python3 -I "$here/mesh_linksim.py" --evidence "$out/linksim.json" > "$out/linksim.log" 2>&1 &
sim=$!
trap 'ctl quit >/dev/null 2>&1 || true; kill $sim 2>/dev/null || true' EXIT
sleep 1

for pair in "A:$A" "B:$B" "C:$C"; do
  node="${pair%%:*}"; s="${pair#*:}"
  node_apk_var="APK_$node"
  adb -s "$s" install -r -g "${!node_apk_var:-$apk}" >/dev/null
  adb -s "$s" shell am force-stop "$pkg"
  adb -s "$s" shell pm clear "$pkg" >/dev/null
  for perm in BLUETOOTH_SCAN BLUETOOTH_CONNECT BLUETOOTH_ADVERTISE POST_NOTIFICATIONS; do
    adb -s "$s" shell pm grant "$pkg" "android.permission.$perm" 2>/dev/null || true
  done
  printf '{"node":"%s","port":7701}' "$node" > "$out/lab-$node.json"
  adb -s "$s" shell mkdir -p "/sdcard/Android/data/$pkg/files"
  adb -s "$s" push "$out/lab-$node.json" "/sdcard/Android/data/$pkg/files/lab.json" >/dev/null
  adb -s "$s" reverse tcp:7701 tcp:7701 >/dev/null
done

urlA="$(lab "$A" --es cmd identity | sed -n 's/^identity //p')"
urlB="$(lab "$B" --es cmd identity | sed -n 's/^identity //p')"
urlC="$(lab "$C" --es cmd identity | sed -n 's/^identity //p')"
[[ -n "$urlA" && -n "$urlB" && -n "$urlC" ]] || { echo "sin identidades"; exit 1; }
# Qué implementación del protocolo arrancó en cada nodo (Java o Rust, según la APK).
for pair in "A:$A" "B:$B" "C:$C"; do
  impl=$(adb -s "${pair#*:}" logcat -d -s UnboundMesh | grep -o "protocolo de malla [a-z]*" | tail -1)
  result "${pair%%:*}: ${impl:-protocolo de malla: sin registro}"
done

# Verificación en persona simulada: A y C intercambian tarjetas. B no conoce a nadie.
lab "$A" --es cmd add --es url "'$urlC'" | tee "$out/add-A.txt"
lab "$C" --es cmd add --es url "'$urlA'" | tee "$out/add-C.txt"
cidA="$(contact_id "$A" C)"; aidC="$(contact_id "$C" A)"
[[ -n "$cidA" && -n "$aidC" ]] || { echo "contactos no creados"; exit 1; }

lab "$B" --es cmd relay --ez on true --el quota 2097152 >/dev/null
text="mesh-$(openssl rand -hex 6)"
mid="$(lab "$A" --es cmd send --es contact "$cidA" --es text "$text" --el ttl 3600000 | sed -n 's/^sent //p')"
[[ -n "$mid" ]] || { echo "no se pudo enviar"; exit 1; }
result "mensaje $mid estado inicial $(state_of "$A" "$mid") (1=QUEUED)"

ctl "phase ab" >/dev/null
if wait_state "$A" "$mid" 2 90; then result "PASS A: RELAY_ACCEPTED tras A–B"; else result "FAIL A: sin RELAY_ACCEPTED ($(state_of "$A" "$mid"))"; fi

ctl "phase none" >/dev/null
adb -s "$B" shell am force-stop "$pkg"
sleep 2
qB="$(lab "$B" --es cmd queue | sed -n 's/^queue //p')"
result "cola de B tras reiniciar: $qB"
python3 -I -c 'import json,sys; q=json.loads(sys.argv[1]); sys.exit(0 if q["relayItems"]>=1 else 1)' "$qB" \
  && result "PASS B: conserva el sobre tras reiniciar" || result "FAIL B: cola vacía tras reiniciar"

ctl "phase bc" >/dev/null
got=0
for _ in {1..30}; do
  if lab "$C" --es cmd inbox --es contact "$aidC" | grep -q "^msg in $mid .* $text$"; then got=1; break; fi
  sleep 3
done
n="$(lab "$C" --es cmd inbox --es contact "$aidC" | grep -c "^msg in $mid " || true)"
if [[ $got == 1 && "$n" == 1 ]]; then result "PASS C: recibido una sola vez"; else result "FAIL C: entregas=$n"; fi
sleep 6   # el recibo de C llega a B

ctl "phase ab" >/dev/null
if wait_state "$A" "$mid" 3 90; then result "PASS A: DELIVERED con recibo de C vía B"; else result "FAIL A: sin DELIVERED ($(state_of "$A" "$mid"))"; fi

st="$(ctl status)"
echo "$st" > "$out/linksim-status.json"
ac="$(python3 -I -c 'import json,sys; print(json.loads(sys.argv[1])["a_c_frames"])' "$st")"
if [[ "$ac" == 0 ]]; then result "PASS simulador: 0 tramas A–C"; else result "FAIL simulador: $ac tramas A–C"; fi
for s in "$A" "$B" "$C"; do adb -s "$s" reverse --remove tcp:7701 >/dev/null 2>&1 || true; done
grep -q FAIL "$out/resultado.txt" && { echo "MESH-01: FAIL"; exit 1; }
echo "MESH-01: PASS"
