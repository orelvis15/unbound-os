#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Puentes webtunnel: Tor sale solo hacia el sitio del puente y lo único que se
# pregunta al DNS de la red es el nombre de ese sitio (§5.3), en una sesión
# capturada (§13). Usa el puente de laboratorio de webtunnel-bridge/. Fases:
#
#   sitio         la línea tal como se reparte: resuelve el nombre, READY_TOR y
#                 una ronda de la sonda por Tor;
#   bloqueado     reinicio con PIN y sin desbloquear: ni siquiera pregunta;
#   desbloqueado  tras el PIN vuelve a READY_TOR sin intervención;
#   fija          con addr=IP:puerto: READY_TOR sin preguntar nada;
#   sin_nombre    el nombre no existe: no conecta y no prueba otra cosa.
#
#   bash tests/lab/trial-webtunnel.sh [AVD] [puerto]   # por omisión UnboundLab35_0 5560
#   TUNNEL_APK=RUTA para ensayar otra versión
#
# Necesita Docker. Pone el PIN 1234 al emulador y lo quita al terminar.
# Resultado en out/trials/webtunnel-<fecha>/webtunnel.json.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/../.." && pwd)"
avd="${1:-UnboundLab35_0}"; port="${2:-5560}"
serial="emulator-$port"
: "${ANDROID_HOME:?Define ANDROID_HOME}"
export PATH="$ANDROID_HOME/platform-tools:$PATH"
tunnel_apk="${TUNNEL_APK:-$root/apps/tunnel/build/outputs/apk/debug/tunnel-debug.apk}"
# shellcheck disable=SC2034  # lo usa phases.sh
T=com.neomambi.unbound.tunnel
PIN=1234
line="$(bash "$here/webtunnel-bridge/start.sh")"
fixed="$(bash "$here/webtunnel-bridge/start.sh" --addr)"
site="$(sed -E 's#.*url=https://([^/:]+).*#\1#' <<<"$line")"
nowhere=sitio-que-no-existe.invalid
trial="$here/out/trials/webtunnel-$(date -u +%Y%m%dT%H%M%SZ)"
mkdir -p "$trial"
dir="$here/out/sessions/$serial"

a() { adb -s "$serial" "$@"; }
# shellcheck source=tests/lab/phases.sh
source "$here/phases.sh"

bash "$here/session.sh" start "$avd" "$port"
: > "$dir/linea.log"
a install -r -g "$tunnel_apk" >/dev/null
a install -r -g "$root/apps/probe/build/outputs/apk/debug/probe-debug.apk" >/dev/null
lab --ez clear true --ei mode 0
sleep 3

a logcat -c
phase_start sitio
lab "--es own_bridges '$line' --ei mode 1"
ready 120
a logcat -d -s UnboundTunnel > "$dir/previo-sitio.log"
bash "$here/run-probe.sh" "$serial" WEBTUNNEL
phase_end sitio
cat "$dir/previo-sitio.log" >> "$dir/fase-sitio.log"

a shell locksettings set-pin $PIN >/dev/null
phase_start bloqueado
reboot_locked bloqueado
sleep 45
phase_end bloqueado

a logcat -c
phase_start desbloqueado
unlock
ready 120
phase_end desbloqueado
a shell locksettings clear --old $PIN >/dev/null

lab --ez clear true --ei mode 0
sleep 8
a logcat -c
phase_start fija
lab "--es own_bridges '$fixed' --ei mode 1"
ready 120
phase_end fija

lab --ez clear true --ei mode 0
sleep 8
a logcat -c
phase_start sin_nombre
lab "--es own_bridges '${line/$site/$nowhere}' --ei mode 1"
sleep 75
phase_end sin_nombre
lab --ez clear true --ei mode 0
sleep 3

bash "$here/session.sh" stop "$serial" || true
cp -Rp "$dir" "$trial/sesion"

PYTHONDONTWRITEBYTECODE=1 python3 - "$trial" "$here" "$site" "$nowhere" <<'PY'
import collections, glob, json, sys
trial, here, site, nowhere = sys.argv[1:5]
sys.path.insert(0, here)
from phases import GUEST, SYSTEM, Trial, play_services, states
d = f"{trial}/sesion"
t = Trial(d)
labels = open(f"{d}/labels").read().split()
BRIDGE = ("10.0.2.2", 8443)
system_ips = t.resolved(SYSTEM)
phases, problems = {}, []
for name in t.names:
    log = t.log(name)
    dns, tcp, other = collections.Counter(), collections.Counter(), collections.Counter()
    for p, before_boot in t.phase(name):
        if any(l.encode() in p.frame for l in labels):
            problems.append(f"{name}: la etiqueta de la sonda salió en claro")
        # Con el arranque anterior el teléfono seguía desbloqueado.
        if p.query:
            if not (before_boot and p.query == site):
                dns[p.query] += 1
        elif p.proto == 6 and p.src != "10.0.2.2" and p.dst not in system_ips and p.sport != 5555:
            if (p.dst, p.dport) == BRIDGE:
                if not before_boot:
                    tcp["puente"] += 1
                    tcp["conexiones"] += p.opens
            elif play_services(p.dst, p.dport, p.payload): tcp["play"] += 1
            elif p.src.startswith(GUEST): other[f"{p.dst}:{p.dport}/tcp"] += 1
        elif p.proto == 17 and p.src.startswith(GUEST) and p.dport not in (67, 68, 123, 547, 5353):
            other[f"{p.dst}:{p.dport}/udp"] += 1
    ready, causes = states(log)
    p = phases[name] = {"puente": tcp["puente"], "conexiones": tcp["conexiones"], "play_services": tcp["play"], "otros": dict(other), "dns_sitio": dns[site], "dns_inexistente": dns[nowhere],
                        "dns_sistema": sum(v for k, v in dns.items() if k in SYSTEM),
                        "dns_otros": {k: v for k, v in dns.items() if k not in SYSTEM | {site, nowhere}},
                        "ready_tor": ready, "causas": causes[:12]}
    if other: problems.append(f"{name}: tráfico a otros destinos {dict(other)}")
    if p["dns_otros"]: problems.append(f"{name}: preguntó por {p['dns_otros']}")
    for secret in (site, nowhere, "unbound-lab", "2001:db8::1ab"):
        if secret in log: problems.append(f"{name}: el registro nombra el puente ({secret})")
def need(ok, text):
    if not ok: problems.append(text)
P = collections.defaultdict(dict, phases)
for name in ("sitio", "desbloqueado", "fija"):
    need(P[name].get("ready_tor"), f"{name}: sin READY_TOR")
    need(P[name].get("puente"), f"{name}: sin tráfico al puente")
for name in ("sitio", "desbloqueado"):
    need(P[name].get("dns_sitio"), f"{name}: no se ve la consulta del sitio: ¿la captura es completa?")
need(P["fija"].get("dns_sitio") == 0, "fija: preguntó por el sitio teniendo addr=")
need(P["bloqueado"].get("dns_sitio") == 0 and P["bloqueado"].get("puente") == 0, "bloqueado: usó el puente sin desbloquear")
need("BLOCKED: bridges-locked" in P["bloqueado"].get("causas", []), "bloqueado: no dice bridges-locked")
need(P["sin_nombre"].get("dns_inexistente"), "sin_nombre: no se ve la consulta")
need(not P["sin_nombre"].get("ready_tor") and P["sin_nombre"].get("puente") == 0, "sin_nombre: conectó")
probe = [json.loads(l) for f in glob.glob(f"{d}/WEBTUNNEL-*.probe.jsonl") for l in open(f)]
# Sus dominios no existen: lo que importa es que terminara y que su etiqueta no
# saliera en claro. Que Tor lleva tráfico lo comprueba el túnel antes de READY_TOR.
need(any(o["test"] == "end" for o in probe), "sitio: la sonda no terminó")
out = {"result": "FAIL" if problems else "PASS", "problems": sorted(set(problems)), "phases": phases}
json.dump(out, open(f"{trial}/webtunnel.json", "w"), ensure_ascii=False, indent=1)
print(json.dumps(out, ensure_ascii=False, indent=1))
sys.exit(1 if problems else 0)
PY
