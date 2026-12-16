#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# NET-05 (§11), parte VPN, en una sesión capturada (§13): con el túnel en
# READY_VPN contra el servidor WireGuard de laboratorio y la sonda generando
# tráfico, el extremo deja de responder: una regla de iptables dentro del
# contenedor tira en silencio el UDP que le llega, como un bloqueo en la red.
# (docker pause no sirve: el WireGuard del servidor es el del núcleo de la VM
# de Docker y sigue respondiendo con el contenedor congelado.) Se pide:
#
#  * aviso de fallo: el túnel sale de READY_VPN en DETECT_MAX s como mucho
#    (60 por omisión) con `wg-no-reply` o `wg-expired`, y la muestra;
#  * sin cambio silencioso de modo: el modo pedido sigue siendo VPN, nunca
#    aparece READY_TOR y nada sale por otro camino (único extremo autorizado
#    10.0.2.2:51820/udp);
#  * al volver el extremo, READY_VPN de nuevo sin intervención;
#  * por la VPN pasa tráfico de verdad: el flujo TCP de la sonda se abre antes
#    del corte y su DNS directo a 8.8.8.8 contesta antes y después.
#
# El servidor necesita custom-services.d/wg-checksums (sin él, con Docker
# Desktop no se abre ninguna conexión TCP por la VPN): se comprueba al empezar.
#
# (La parte de puentes Tor bloqueados es la de ESTADO.md, «NET-05 puentes».)
#
#   docker compose -f tests/lab/wg-server/docker-compose.yml up -d wg-lab-1
#   bash tests/lab/wg-server/make-lab-bundles.sh lab-1
#   bash tests/lab/trial-endpoint.sh [AVD] [puerto] [paquete]
#       # UnboundLab35_0 5560 tests/lab/out/lab-1-peer1.unbound
#
# Resumen en out/sessions/<serial>/net05.json.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/../.." && pwd)"
avd="${1:-UnboundLab35_0}"; port="${2:-5560}"; bundle="${3:-$here/out/lab-1-peer1.unbound}"
container="${UNBOUND_WG_CONTAINER:-unbound-wg-lab-1}"
endpoint="${UNBOUND_WG_ENDPOINT:-10.0.2.2:51820/udp}"
outage="${OUTAGE_SECONDS:-150}"
detect_max="${DETECT_MAX:-60}"
serial="emulator-$port"
: "${ANDROID_HOME:?Define ANDROID_HOME}"
export PATH="$ANDROID_HOME/platform-tools:$PATH"
tunnel_apk="${TUNNEL_APK:-$root/apps/tunnel/build/outputs/apk/debug/tunnel-debug.apk}"
T=com.neomambi.unbound.tunnel
P=com.neomambi.unbound.probe
a() { adb -s "$serial" "$@"; }
# shellcheck source=tests/lab/reboot.sh
source "$here/reboot.sh"
dir="$here/out/sessions/$serial"
now() { python3 -I -c 'import time; print(f"{time.time():.3f}")'; }
timeline() { echo "$(now) $*" | tee -a "$dir/linea.log"; }
[[ "$(docker inspect -f '{{.State.Status}}' "$container" 2>/dev/null)" == running ]] \
  || { echo "El contenedor $container no está en marcha" >&2; exit 2; }
docker exec "$container" tc filter show dev wg0 egress 2>/dev/null | grep -q csum \
  || { echo "El servidor no recalcula las sumas en wg0 (wg-checksums): recrea el contenedor" >&2; exit 2; }
wg_port="${endpoint#*:}"; wg_port="${wg_port%/*}"
block_rule=(INPUT -p udp --dport "$wg_port" -j DROP)
# Si el ensayo se corta, el servidor no se queda bloqueado.
trap 'docker exec "$container" iptables -D "${block_rule[@]}" >/dev/null 2>&1 || true' EXIT
states() { a logcat -d -s UnboundTunnel | grep -E "UnboundTunnel: estado" | sed 's/.*UnboundTunnel: //' || true; }
lab_status() {
  a shell am start -n $T/.LabControlActivity >/dev/null
  sleep 1
  a logcat -d -s UnboundLab | grep "status" | tail -1 | sed 's/.*UnboundLab: //'
}

bash "$here/session.sh" start "$avd" "$port"
: > "$dir/linea.log"
a install -r -g "$tunnel_apk" >/dev/null
a install -r -g "$root/apps/probe/build/outputs/apk/debug/probe-debug.apk" >/dev/null
reboot_session
a root >/dev/null 2>&1 || true
a wait-for-device
a logcat -G 16M >/dev/null 2>&1 || true
for _ in {1..30}; do a shell ip addr show tun0 >/dev/null 2>&1 && break; sleep 2; done
a shell mkdir -p "/sdcard/Android/data/$T/files"
a push "$bundle" "/sdcard/Android/data/$T/files/bundle.unbound" >/dev/null
a logcat -c || true
a shell am start -n $T/.LabControlActivity --ez import true >/dev/null
sleep 3
timeline "importar: $(a logcat -d -s UnboundLab | sed -n 's/.*UnboundLab: \(import .*\)/\1/p' | tail -1)"
a shell am start -n $T/.LabControlActivity --ei mode 2 >/dev/null
for _ in {1..90}; do states | grep -q "estado READY_VPN" && break; sleep 1; done
timeline "VPN: $(states | tail -1)"

# Sonda continua: tráfico durante todo el corte.
label="mp$(openssl rand -hex 6)"
secs=$((outage + 260))
a shell run-as $P rm -f files/results.jsonl
echo "$label" >> "$dir/labels"
echo "NET-05-vpn" >> "$dir/cases"
a shell am start -S -n $P/.ProbeActivity --es domain lab.unbound.test --es host 10.0.2.2 \
  --es label "$label" --ez auto true --ei seconds "$secs" \
  --es streamHost example.com --ei streamPort 80 >/dev/null
timeline "sonda $label $secs s"
sleep 30
timeline "antes del corte: $(lab_status)"

# Corte del extremo.
docker exec "$container" iptables -I "${block_rule[@]}"
t_cut="$(now)"; timeline "extremo bloqueado (udp $wg_port)"
for _ in $(seq 1 "$outage"); do
  states | tail -1 | grep -q "estado READY_VPN" || break
  sleep 1
done
t_left="$(now)"; timeline "fuera de READY_VPN: $(states | tail -1)"
# Sigue cortado el resto del tiempo: el túnel reintenta contra el mismo extremo.
while python3 -I -c "import sys,time; sys.exit(0 if time.time() < $t_cut + $outage else 1)"; do sleep 2; done
timeline "durante el corte: $(lab_status)"
a shell dumpsys notification --noredact 2>/dev/null | grep -A30 "pkg=$T" | grep -E "android.title=|android.text=" \
  | head -4 > "$dir/notificacion.txt" || true
timeline "notificación: $(tr '\n' ' ' < "$dir/notificacion.txt" | tr -s ' ')"

# Vuelve el extremo.
docker exec "$container" iptables -D "${block_rule[@]}"
t_back="$(now)"; timeline "extremo de vuelta"
for _ in {1..240}; do states | tail -1 | grep -q "estado READY_VPN" && break; sleep 1; done
t_ready="$(now)"; timeline "tras volver: $(states | tail -1)"
timeline "final: $(lab_status)"

# Fin de la sonda.
for _ in $(seq 1 "$secs"); do
  a shell run-as $P cat files/results.jsonl 2>/dev/null | grep "$label" | grep -q 'test.:.end' && break
  sleep 2
done
a shell run-as $P cat files/results.jsonl | grep "$label" > "$dir/NET-05-vpn-$label.probe.jsonl" || true
a logcat -d -s UnboundTunnel | grep -v "^-" > "$dir/tunel.log" || true
a logcat -d -s UnboundLab | grep -v "^-" > "$dir/lab.log" || true
a shell am start -n $T/.LabControlActivity --ei mode 0 >/dev/null
sleep 3

python3 -I - "$dir" "$label" "$t_cut" "$t_left" "$t_back" "$t_ready" "$detect_max" <<'PY'
import json, re, sys
d, label = sys.argv[1], sys.argv[2]
t_cut, t_left, t_back, t_ready, detect_max = map(float, sys.argv[3:])
st = [l.split("UnboundTunnel: ", 1)[1].strip() for l in open(f"{d}/tunel.log", errors="replace")
      if "UnboundTunnel: estado" in l]
# Modo pedido en cada consulta hecha ya con la VPN pedida (antes, durante y
# después del corte).
lines = open(f"{d}/linea.log").read().splitlines()
modes = sorted({m for l in lines if "status" in l for m in re.findall(r"modo=(\d+)", l)})
bytes_in = [int(m) for l in lines if "status" in l for m in re.findall(r"bytes_in=(\d+)", l)]
causes = sorted({re.sub(r".*causa=", "", s) for s in st if not s.startswith("estado READY")})
ev = [json.loads(l) for l in open(f"{d}/NET-05-vpn-{label}.probe.jsonl") if l.strip()]
def window(a, b):
    """Por la VPN en el intervalo: flujo TCP (example.com), aperturas y
    cortes, y DNS directo a 8.8.8.8, rondas con respuesta y sin ella."""
    w = [e for e in ev if a * 1000 <= e["t"] < b * 1000]
    dns = [e for e in w if e["test"] == "dns_direct_8.8.8.8"]
    return {"abiertos": sum(e["test"] == "stream_open" for e in w),
            "cortados": sum(e["test"] == "stream_cut" for e in w),
            "dns_ok": sum(e["ok"] for e in dns), "dns_fallo": sum(not e["ok"] for e in dns)}
# El corte empieza 2 s después de la regla: una respuesta ya en camino no cuenta.
probe_ok = {"antes": window(0, t_cut), "corte": window(t_cut + 2, t_back),
            "despues": window(t_ready, t_ready + 600)}
problems = []
if any("READY_TOR" in s for s in st):
    problems.append("apareció READY_TOR")
if modes != ["2"]:
    problems.append(f"modo pedido distinto de VPN: {modes}")
# El READY_VPN del ensayo es el de la generación anotada en la línea de
# tiempo («VPN: estado READY_VPN gen=N»): el túnel puede arrancar ya en VPN
# por una sesión anterior y pasar antes por otras generaciones.
g = re.search(r"VPN: estado READY_VPN gen=(\d+)", "\n".join(lines))
ready = [i for i, s in enumerate(st)
         if s.startswith(f"estado READY_VPN gen={g.group(1)} " if g else "estado READY_VPN")]
if not ready:
    problems.append("nunca READY_VPN")
elif not any(not s.startswith("estado READY_VPN") for s in st[ready[0]:]):
    problems.append("no salió de READY_VPN con el extremo cortado")
else:
    left = next(s for s in st[ready[0]:] if not s.startswith("estado READY_VPN"))
    if not re.search(r"causa=(wg-no-reply|wg-expired)$", left):
        problems.append(f"salió de READY_VPN con otra causa: {left}")
if t_left - t_cut > detect_max:
    problems.append(f"tardó {t_left - t_cut:.0f} s en salir de READY_VPN (máximo {detect_max:.0f})")
if probe_ok["antes"]["abiertos"] == 0:
    problems.append("el flujo TCP no se abrió por la VPN antes del corte")
if probe_ok["antes"]["dns_ok"] == 0 or probe_ok["despues"]["dns_ok"] == 0:
    problems.append(f"sin DNS por la VPN antes o después del corte: {probe_ok}")
if probe_ok["corte"]["dns_ok"] > 0:
    problems.append("hubo respuesta DNS con el extremo cortado")
if not st or not st[-1].startswith("estado READY_VPN"):
    problems.append(f"no volvió a READY_VPN: {st[-1] if st else None}")
summary = {"result": "FAIL" if problems else "PASS", "problems": problems,
           "detect_seconds": round(t_left - t_cut, 1), "recover_seconds": round(t_ready - t_back, 1),
           "causes": causes, "requested_modes": modes, "states": len(st), "bytes_in_status": bytes_in,
           "probe_ok": probe_ok,
           "timeline": open(f"{d}/linea.log").read().splitlines()}
json.dump(summary, open(f"{d}/net05.json", "w"), ensure_ascii=False, indent=1)
print(json.dumps({k: summary[k] for k in ("result", "problems", "detect_seconds", "recover_seconds",
                                          "causes", "requested_modes", "probe_ok")}, ensure_ascii=False))
PY
bash "$here/session.sh" stop "$serial" --allow "$endpoint"
# El veredicto del ensayo también cuenta, no solo el de fugas.
grep -q '"result": "PASS"' "$dir/net05.json"
