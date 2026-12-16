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
phase_end() { a logcat -d -s UnboundTunnel UnboundBoot UnboundControl UnboundLab > "$dir/fase-$1.log" 2>&1 || true; timeline "fin $1"; }
user_state() { a shell am get-started-user-state 0 | tr -d '\r'; }
lab() { a shell "am start -n $T/.LabControlActivity $*" >/dev/null; }
ready() {  # $1 = segundos como mucho; sigue igual si no llega: lo dirá el análisis
  for ((i = 0; i < $1; i += 2)); do
    a logcat -d -s UnboundTunnel | grep -q READY_TOR && return 0
    sleep 2
  done
}
abort() {
  timeline "ABORTADO: $1"
  a shell locksettings clear --old $PIN >/dev/null 2>&1 || true
  bash "$here/session.sh" stop "$serial" >/dev/null 2>&1 || true
  exit 1
}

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
mark_boot bloqueado
sleep 45
phase_end bloqueado

a logcat -c
phase_start desbloqueado
a shell locksettings verify --old $PIN >/dev/null
for _ in {1..30}; do [[ "$(user_state)" == RUNNING_UNLOCKED ]] && break; sleep 1; done
[[ "$(user_state)" == RUNNING_UNLOCKED ]] || abort "el usuario no se desbloqueó: $(user_state)"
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
import collections, glob, json, re, socket, struct, sys
trial, here, site, nowhere = sys.argv[1:5]
sys.path.insert(0, here)
from leakcheck import capture_clock_offset, dns_qname, ip_payload, parse_ip, read_pcap
d = f"{trial}/sesion"
pcap = f"{d}/exterior.pcap"
marks = {}
for line in open(f"{d}/linea.log"):
    m = re.match(r"([\d.]+) (inicio|fin|arranque) (\w+)", line)
    if m:
        marks.setdefault(m[3], {})[m[2]] = float(m[1])
labels = open(f"{d}/labels").read().split()
# Lo que el sistema, exento del bloqueo, pregunta por su cuenta (LABORATORIO §3).
SYSTEM = {"connectivitycheck.gstatic.com", "www.google.com", "time.android.com"}
BRIDGE = ("10.0.2.2", 8443)
def play_services(dst, dport, payload):
    """Google Play Services puede elegir la red física pese al bloqueo
    (ESTADO, «Excepciones del sistema»). Solo se aparta lo que se le ha visto:
    abrir su conexión de avisos, sin datos, con una dirección ficticia del túnel."""
    return dst.startswith(("198.18.", "198.19.")) and dport in (5228, 5229, 5230) and not payload
packets, last = [], None
for ts, link, frame in read_pcap(pcap):
    last = ts
    ip = parse_ip(ip_payload(link, frame))
    if ip:
        packets.append((ts, ip, frame, link))
offset = capture_clock_offset(pcap, last)
system_ips = set()
phases, problems = {}, []
# Lo que sale entre una fase y la siguiente también cuenta.
first = min(m["inicio"] for m in marks.values())
def inside(name, at):
    if name == "entre_fases":
        return at >= first and not any(m["inicio"] <= at <= m["fin"] for m in marks.values())
    return marks[name]["inicio"] <= at <= marks[name]["fin"]
def answers(p):
    """Nombre y direcciones de una respuesta DNS."""
    n = struct.unpack(">HHHHHH", p[:12]); i = 12; out = []
    def skip(i):
        while p[i]:
            if p[i] & 0xC0: return i + 2
            i += p[i] + 1
        return i + 1
    for _ in range(n[2]): i = skip(i) + 4
    for _ in range(n[3]):
        i = skip(i); t, _, _, ln = struct.unpack(">HHIH", p[i:i + 10]); i += 10
        if t == 1: out.append(socket.inet_ntop(socket.AF_INET, p[i:i + 4]))
        if t == 28: out.append(socket.inet_ntop(socket.AF_INET6, p[i:i + 16]))
        i += ln
    return out
def opens(link, frame):
    """True si el paquete TCP sobre IPv4 abre una conexión (SYN sin ACK)."""
    pkt = ip_payload(link, frame)
    return pkt[(pkt[0] & 15) * 4 + 13] & 0x12 == 0x02
for _, (src, dst, proto, sport, dport, payload), _, _ in packets:
    if proto == 17 and sport == 53 and dns_qname(payload) in SYSTEM:
        try: system_ips.update(answers(payload))
        except (IndexError, struct.error): pass
for name in [*marks, "entre_fases"]:
    log = open(f"{d}/fase-{name}.log").read() if name in marks else ""
    dns, tcp, other = collections.Counter(), collections.Counter(), collections.Counter()
    for ts, (src, dst, proto, sport, dport, payload), frame, link in packets:
        if not inside(name, ts - offset):
            continue
        if any(l.encode() in frame for l in labels):
            problems.append(f"{name}: la etiqueta de la sonda salió en claro")
        # Con el arranque anterior el teléfono seguía desbloqueado.
        before_boot = ts - offset < marks.get(name, {}).get("arranque", 0)
        if proto == 17 and dport == 53:
            if before_boot and dns_qname(payload) == site:
                continue
            dns[(dns_qname(payload) or "?").lower()] += 1
        elif proto == 6 and not src.startswith("10.0.2.2") and dst not in system_ips and sport != 5555:
            if (dst, dport) == BRIDGE:
                if before_boot:
                    continue
                tcp["puente"] += 1
                tcp["conexiones"] += opens(link, frame)
            elif play_services(dst, dport, payload): tcp["play"] += 1
            elif src.startswith(("10.0.2.1", "fec0:")): other[f"{dst}:{dport}/tcp"] += 1
        elif proto == 17 and src.startswith(("10.0.2.1", "fec0:")) and dport not in (53, 67, 68, 123, 547, 5353):
            other[f"{dst}:{dport}/udp"] += 1
    states = re.findall(r"estado (\w+) gen=\d+ causa=(.*)", log)
    p = phases[name] = {"puente": tcp["puente"], "conexiones": tcp["conexiones"], "play_services": tcp["play"], "otros": dict(other), "dns_sitio": dns[site], "dns_inexistente": dns[nowhere],
                        "dns_sistema": sum(v for k, v in dns.items() if k in SYSTEM),
                        "dns_otros": {k: v for k, v in dns.items() if k not in SYSTEM | {site, nowhere}},
                        "ready_tor": any(s == "READY_TOR" for s, _ in states),
                        "causas": sorted({f"{s}: {c.strip()}" for s, c in states})[:12]}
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
