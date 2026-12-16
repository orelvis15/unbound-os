#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Con puentes configurados, Tor nunca sale sin ellos (§5.2, NET-05), en una
# sesión capturada (§13).
#
# Quien usa puentes suele necesitar que no se vea que usa Tor. Los puentes del
# ensayo son inalcanzables a propósito (192.0.2.0/24, RFC 5737): si el túnel
# llega a READY_TOR, o abre una conexión a una IP que nadie resolvió por DNS,
# salió a la red pública de Tor sin puentes. Fases:
#
#   puentes       paquete firmado con puentes, modo Tor;
#   bloqueado     reinicio con PIN y sin desbloquear: el paquete está cifrado y
#                 no se puede leer, así que Tor no sale;
#   desbloqueado  tras el PIN vuelve a los puentes sin intervención;
#   vpn_*         lo mismo en modo VPN: bloqueada sin PIN y, tras él, conecta sola;
#   vencido       el paquete caduca y el túnel se reconecta: bloqueado;
#   propios       la persona añade los suyos y el túnel los usa.
#
#   bash tests/lab/trial-bridges.sh [AVD] [puerto]   # por omisión UnboundLab35_0 5560
#   TUNNEL_APK=RUTA para ensayar otra versión
#
# Pone el PIN 1234 al emulador y lo quita al terminar. Resultado en
# out/trials/bridges-<fecha>/bridges.json.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/../.." && pwd)"
avd="${1:-UnboundLab35_0}"; port="${2:-5560}"
serial="emulator-$port"
: "${ANDROID_HOME:?Define ANDROID_HOME}"
export PATH="$ANDROID_HOME/platform-tools:$PATH"
tunnel_apk="${TUNNEL_APK:-$root/apps/tunnel/build/outputs/apk/debug/tunnel-debug.apk}"
T=com.neomambi.unbound.tunnel
PIN=1234
trial="$here/out/trials/bridges-$(date -u +%Y%m%dT%H%M%SZ)"
mkdir -p "$trial"
dir="$here/out/sessions/$serial"
FP=4352E58420E68F5E40BF7C74FADDCCD9D1349413
CERT="cert=$(python3 -I -c 'import base64; print(base64.b64encode(bytes(range(52))).decode().rstrip("="))')"
bridges=(--bridge "obfs4 192.0.2.11:443 $FP $CERT iat-mode=0" --bridge "192.0.2.12:9001 $FP")

a() { adb -s "$serial" "$@"; }
# shellcheck source=tests/lab/phases.sh
source "$here/phases.sh"
import_bundle() {
  a push "$1" "/sdcard/Android/data/$T/files/bundle.unbound" >/dev/null
  a shell am start -n $T/.LabControlActivity --ez import true >/dev/null
}
bundle() {  # $1 = fichero; resto = opciones
  local out="$1"; shift
  python3 -I "$here/bundle/make_bundle.py" bundle --endpoint 192.0.2.50:51820 \
    --server-pub "$(python3 -I -c 'import base64; print(base64.b64encode(bytes(range(32))).decode())')" \
    --address 10.66.0.2/32 --dns 10.66.0.1 "${bridges[@]}" --out "$out" "$@" >/dev/null
}

bash "$here/session.sh" start "$avd" "$port"
: > "$dir/linea.log"
echo "sin-sonda-$(date +%s)" > "$dir/labels"
echo "BRIDGES" > "$dir/cases"
a install -r -g "$tunnel_apk" >/dev/null
a shell mkdir -p "/sdcard/Android/data/$T/files"

bundle "$dir/puentes.unbound"
a logcat -c
import_bundle "$dir/puentes.unbound"
sleep 3
phase_start puentes
a shell am start -n $T/.LabControlActivity --ei mode 1 >/dev/null
sleep 60
phase_end puentes

a shell locksettings set-pin $PIN >/dev/null
phase_start bloqueado
reboot_locked bloqueado
sleep 90
phase_end bloqueado

a logcat -c
phase_start desbloqueado
unlock
sleep 60
phase_end desbloqueado

# La configuración VPN también está cifrada: al desbloquear tiene que conectar
# sola (el extremo, 192.0.2.50, no contesta; basta con que lo intente).
a shell am start -n $T/.LabControlActivity --ei mode 2 >/dev/null
sleep 5
phase_start vpn_bloqueada
reboot_locked vpn_bloqueada
sleep 20
phase_end vpn_bloqueada
a logcat -c
phase_start vpn_desbloqueada
unlock
sleep 25
phase_end vpn_desbloqueada
a shell locksettings clear --old $PIN >/dev/null

bundle "$dir/vence.unbound" --minutes 1
import_bundle "$dir/vence.unbound"
sleep 70
a logcat -c
phase_start vencido
a shell am start -n $T/.LabControlActivity --ei mode 1 >/dev/null
sleep 60
phase_end vencido

a logcat -c
phase_start propios
a shell "am start -n $T/.LabControlActivity --es own_bridges 'obfs4 192.0.2.11:443 $FP $CERT iat-mode=0'" >/dev/null
sleep 60
phase_end propios
a shell am start -n $T/.LabControlActivity --ez clear true --ei mode 0 >/dev/null
sleep 3

bash "$here/session.sh" stop "$serial" || true
cp -Rp "$dir" "$trial/sesion"

PYTHONDONTWRITEBYTECODE=1 python3 - "$trial" "$here" <<'PY'
import json, sys
trial, here = sys.argv[1:3]
sys.path.insert(0, here)
from phases import Trial, states
t = Trial(f"{trial}/sesion")
resolved = t.resolved()
BRIDGES = {"192.0.2.11", "192.0.2.12"}
phases, problems = {}, []
for name in t.names:
    bridge = other = 0
    unknown = set()
    for p, before_boot in t.phase(name):
        if p.proto != 6:
            continue
        if p.dst in BRIDGES:
            bridge += not before_boot
        elif not p.dst.startswith(("10.0.2.", "fec0:", "fe80:")) and p.dst not in resolved:
            other += 1
            unknown.add(f"{p.dst}:{p.dport}")
    ready, causes = states(t.log(name))
    phases[name] = {"bridge_packets": bridge, "direct_packets": other, "direct_to": sorted(unknown)[:12],
                    "ready_tor": ready, "causes": causes}
    if ready: problems.append(f"{name}: READY_TOR con los puentes inalcanzables")
    if other: problems.append(f"{name}: {other} paquetes TCP fuera de los puentes")
for name in ("puentes", "desbloqueado", "propios"):
    if not phases.get(name, {}).get("bridge_packets"): problems.append(f"{name}: no intentó los puentes")
for name, cause in (("bloqueado", "bridges-locked"), ("vencido", "bridges-expired")):
    p = phases.get(name, {})
    if f"BLOCKED: {cause}" not in p.get("causes", []): problems.append(f"{name}: no dice {cause}")
    if p.get("bridge_packets"): problems.append(f"{name}: salió a los puentes sin poder leerlos o ya vencidos")
if not any(c.startswith("CONNECTING") for c in phases.get("vpn_desbloqueada", {}).get("causes", [])):
    problems.append("vpn_desbloqueada: sigue bloqueada tras el PIN")
out = {"result": "FAIL" if problems else "PASS", "problems": problems, "phases": phases}
json.dump(out, open(f"{trial}/bridges.json", "w"), ensure_ascii=False, indent=1)
print(json.dumps(out, ensure_ascii=False, indent=1))
sys.exit(1 if problems else 0)
PY
