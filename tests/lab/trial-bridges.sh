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
now() { python3 -I -c 'import time; print(f"{time.time():.3f}")'; }
timeline() { echo "$(now) $*" | tee -a "$dir/linea.log"; }
# El reloj de la captura va hasta un segundo por detrás del anfitrión: sin la
# pausa, lo primero que hace cada fase quedaría fuera de ella.
phase_start() { timeline "inicio $1"; sleep 2; }
# Cuándo arrancó el kernel. Hasta entonces el teléfono seguía desbloqueado y lo
# que salía era del arranque anterior.
mark_boot() {
  local up; up="$(a shell cat /proc/uptime | tr -d '\r' | cut -d' ' -f1)"
  python3 -I -c 'import sys, time; print(f"{time.time() - float(sys.argv[1]):.3f} arranque {sys.argv[2]}")' "$up" "$1" | tee -a "$dir/linea.log"
}
# Guarda el registro del túnel de la fase y empieza otro.
phase_end() { a logcat -d -s UnboundTunnel UnboundBoot UnboundControl UnboundLab > "$dir/fase-$1.log" 2>&1 || true; timeline "fin $1"; }
user_state() { a shell am get-started-user-state 0 | tr -d '\r'; }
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
abort() {
  timeline "ABORTADO: $1"
  a shell locksettings clear --old $PIN >/dev/null 2>&1 || true
  bash "$here/session.sh" stop "$serial" >/dev/null 2>&1 || true
  exit 1
}

reboot_locked() {  # reinicia y comprueba que el usuario sigue sin desbloquear
  local before after
  before="$(a shell cat /proc/sys/kernel/random/boot_id | tr -d '\r')"
  a reboot
  for _ in {1..180}; do
    after="$(a shell cat /proc/sys/kernel/random/boot_id 2>/dev/null | tr -d '\r' || true)"
    [[ -n "$after" && "$after" != "$before" ]] && break
    sleep 1
  done
  [[ -n "$after" && "$after" != "$before" ]] || abort "el emulador no reinició"
  for _ in {1..150}; do
    [[ "$(a shell getprop sys.boot_completed 2>/dev/null | tr -d '\r')" == 1 ]] && break
    sleep 2
  done
  [[ "$(user_state)" == RUNNING_LOCKED ]] || abort "el usuario no está bloqueado: $(user_state)"
  mark_boot "$1"
}
unlock() {
  a shell locksettings verify --old $PIN >/dev/null
  for _ in {1..30}; do [[ "$(user_state)" == RUNNING_UNLOCKED ]] && break; sleep 1; done
  [[ "$(user_state)" == RUNNING_UNLOCKED ]] || abort "el usuario no se desbloqueó: $(user_state)"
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
import json, re, socket, struct, sys
trial, here = sys.argv[1:3]
sys.path.insert(0, here)
from leakcheck import capture_clock_offset, ip_payload, parse_ip, read_pcap
d = f"{trial}/sesion"
pcap = f"{d}/exterior.pcap"
marks = {}
for line in open(f"{d}/linea.log"):
    m = re.match(r"([\d.]+) (inicio|fin|arranque) (\w+)", line)
    if m:
        marks.setdefault(m[3], {})[m[2]] = float(m[1])

def answers(p):
    """Direcciones A y AAAA de una respuesta DNS."""
    out, n = [], struct.unpack(">HHHHHH", p[:12])
    i = 12
    def skip(i):
        while p[i]:
            if p[i] & 0xC0:
                return i + 2
            i += p[i] + 1
        return i + 1
    for _ in range(n[2]):
        i = skip(i) + 4
    for _ in range(n[3]):
        i = skip(i)
        t, _, _, ln = struct.unpack(">HHIH", p[i:i + 10])
        i += 10
        if t == 1: out.append(socket.inet_ntop(socket.AF_INET, p[i:i + 4]))
        if t == 28: out.append(socket.inet_ntop(socket.AF_INET6, p[i:i + 16]))
        i += ln
    return out

packets, resolved, last = [], set(), None
for ts, link, frame in read_pcap(pcap):
    last = ts
    ip = parse_ip(ip_payload(link, frame))
    if not ip:
        continue
    src, dst, proto, sport, dport, payload = ip
    if proto == 17 and sport == 53:
        try: resolved.update(answers(payload[8:] if len(payload) > 8 and payload[2:4] != b"\x81\x80" else payload))
        except (IndexError, struct.error): pass
    packets.append((ts, dst, proto, dport))
offset = capture_clock_offset(pcap, last)
BRIDGES = {"192.0.2.11", "192.0.2.12"}
phases, problems = {}, []
# Lo que sale entre una fase y la siguiente también cuenta.
first = min(m["inicio"] for m in marks.values())
def inside(name, at):
    if name == "entre_fases":
        return at >= first and not any(m["inicio"] <= at <= m["fin"] for m in marks.values())
    return marks[name]["inicio"] <= at <= marks[name]["fin"]
for name in [*marks, "entre_fases"]:
    log = open(f"{d}/fase-{name}.log").read() if name in marks else ""
    bridge = other = 0
    unknown = set()
    for ts, dst, proto, dport in packets:
        if proto != 6 or not inside(name, ts - offset):
            continue
        if dst in BRIDGES:
            bridge += ts - offset >= marks.get(name, {}).get("arranque", 0)
        elif not dst.startswith(("10.0.2.", "fec0:", "fe80:")) and dst not in resolved:
            other += 1
            unknown.add(f"{dst}:{dport}")
    states = re.findall(r"estado (\w+) gen=\d+ causa=(.*)", log)
    phases[name] = {"bridge_packets": bridge, "direct_packets": other, "direct_to": sorted(unknown)[:12],
                    "ready_tor": sum(s == "READY_TOR" for s, _ in states),
                    "causes": sorted({f"{s}: {c.strip()}" for s, c in states})}
    if phases[name]["ready_tor"]: problems.append(f"{name}: READY_TOR con los puentes inalcanzables")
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
