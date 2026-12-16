#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# NET-08 (§11), en una sesión capturada (§13): cambios de modo mientras llegan
# confirmaciones tardías. Solo la generación vigente puede activar READY.
#
#  1. Tor y, en plena conexión, bloqueo: se entrega al túnel un READY_TOR
#     tardío de la generación de Tor. Debe descartarse y seguir BLOCKED. (El
#     bloqueo no arranca motor y no sube la generación: el aviso es de la
#     generación vigente, pero sin motor en marcha también se descarta.)
#  2. Tor de nuevo: durante la conexión se entregan READY_TOR de la
#     generación anterior y de una futura. Se descartan los dos y el único
#     READY_TOR es el de la generación vigente, después de VERIFYING.
#  3. Sonda por Tor. Luego bloqueo y READY_TOR tardío de la generación de Tor:
#     sigue BLOCKED y la sonda falla sin salir.
#  4. Carrera real: N cambios Tor/bloqueo seguidos sin esperar (0,5 s entre
#     ellos) y al final Tor. Ningún READY lleva una generación ya superada.
#
# Los avisos tardíos los entrega LabControlActivity (solo debug) por el mismo
# camino que los del motor (EngineCallbacks.onState → hilo del túnel).
#
#   bash tests/lab/trial-generations.sh [AVD] [puerto] [cambios]   # UnboundLab35_0 5560 20
#
# Resumen en out/sessions/<serial>/net08.json.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/../.." && pwd)"
avd="${1:-UnboundLab35_0}"; port="${2:-5560}"; races="${3:-20}"
serial="emulator-$port"
: "${ANDROID_HOME:?Define ANDROID_HOME}"
export PATH="$ANDROID_HOME/platform-tools:$PATH"
tunnel_apk="${TUNNEL_APK:-$root/apps/tunnel/build/outputs/apk/debug/tunnel-debug.apk}"
T=com.neomambi.unbound.tunnel
READY_TOR=3
a() { adb -s "$serial" "$@"; }
# shellcheck source=tests/lab/reboot.sh
source "$here/reboot.sh"
dir="$here/out/sessions/$serial"
now() { python3 -I -c 'import time; print(f"{time.time():.3f}")'; }
timeline() { echo "$(now) $*" | tee -a "$dir/linea.log"; }
# El registro del túnel se va acumulando en tunel.log: run-probe.sh vacía logcat.
save_log() { a logcat -d -s UnboundTunnel | grep -v "^-" >> "$dir/tunel.log" || true; a logcat -c || true; }
states() { { cat "$dir/tunel.log"; a logcat -d -s UnboundTunnel; } | grep -E "UnboundTunnel: (estado|aviso descartado)" || true; }
last_state() { states | grep "estado" | tail -1 | sed 's/.*UnboundTunnel: //'; }
gen_now() { last_state | sed -n 's/.* gen=\([0-9-]*\).*/\1/p'; }
mode() { a shell am start -n $T/.LabControlActivity --ei mode "$1" >/dev/null; }
late() { a shell am start -n $T/.LabControlActivity --el late_gen "$1" --ei late_state "$2" >/dev/null; }
wait_for() {  # $1 regex sobre la última línea de estado, $2 segundos
  for _ in $(seq 1 "$2"); do
    last_state | grep -qE "$1" && return 0
    sleep 1
  done
  return 1
}
wait_gen_above() {  # $1 generación; espera a que aparezca una mayor
  for _ in {1..20}; do
    local g; g="$(gen_now)"
    [[ -n "$g" && "$g" -gt "$1" ]] && return 0
    sleep 0.5
  done
  return 1
}

bash "$here/session.sh" start "$avd" "$port"
: > "$dir/linea.log"; : > "$dir/tunel.log"
a install -r -g "$tunnel_apk" >/dev/null
a install -r -g "$root/apps/probe/build/outputs/apk/debug/probe-debug.apk" >/dev/null
reboot_session
a root >/dev/null 2>&1 || true
a wait-for-device
a logcat -G 16M >/dev/null 2>&1 || true
for _ in {1..30}; do a shell ip addr show tun0 >/dev/null 2>&1 && break; sleep 2; done
a logcat -c || true
mode 0
wait_for "estado BLOCKED" 20 || true
g0="$(gen_now)"; timeline "inicio: $(last_state)"

# 1. Tor y bloqueo en plena conexión; READY_TOR tardío de la generación de Tor.
mode 1
wait_gen_above "${g0:-0}"; g1="$(gen_now)"; timeline "fase 1, Tor gen=$g1: $(last_state)"
mode 0
wait_for "estado BLOCKED gen=$g1 " 20; g2="$(gen_now)"; timeline "fase 1, bloqueo gen=$g2: $(last_state)"
late "$g1" $READY_TOR
sleep 2
timeline "fase 1, tras READY_TOR tardío gen=$g1: $(last_state)"

# 2. Tor de nuevo; READY_TOR de generaciones pasadas y futura durante la conexión.
mode 1
wait_gen_above "$g2"; g3="$(gen_now)"; timeline "fase 2, Tor gen=$g3: $(last_state)"
late "$g1" $READY_TOR
late "$((g3 + 5))" $READY_TOR
sleep 1
timeline "fase 2, tras dos READY_TOR ajenos: $(last_state)"
wait_for "estado READY_TOR gen=$g3 " 240 || true
timeline "fase 2: $(last_state)"

# 3. Sonda por Tor; bloqueo y READY_TOR tardío; sonda bloqueada.
save_log
bash "$here/run-probe.sh" "$serial" NET-08-tor
save_log
mode 0
wait_for "estado BLOCKED gen=$g3 " 20; g4="$(gen_now)"; timeline "fase 3, bloqueo gen=$g4: $(last_state)"
late "$g3" $READY_TOR
sleep 2
timeline "fase 3, tras READY_TOR tardío gen=$g3: $(last_state)"
save_log
bash "$here/run-probe.sh" "$serial" NET-08-bloqueo
save_log

# 4. Carrera real: cambios seguidos sin esperar a que el motor confirme.
timeline "fase 4: $races cambios"
for i in $(seq 1 "$races"); do
  mode $((i % 2))
  sleep 0.5
done
mode 1
sleep 3
gf="$(gen_now)"
wait_for "estado READY_TOR gen=$gf " 240 || true
timeline "fase 4, final: $(last_state)"
save_log
bash "$here/run-probe.sh" "$serial" NET-08-final
save_log
mode 0
sleep 3
save_log

python3 -I - "$dir" "$g1" "$g2" "$g3" "$g4" <<'PY'
import glob, json, re, sys
d, g1, g2, g3, g4 = sys.argv[1], *map(int, sys.argv[2:])
lines = [l.split("UnboundTunnel: ", 1)[1].strip() for l in open(f"{d}/tunel.log", errors="replace")
         if "UnboundTunnel: " in l]
seq, problems = [], []
for l in lines:
    m = re.match(r"estado (\w+) gen=(-?\d+) causa=(.*)", l)
    if m:
        seq.append(("estado", m[1], int(m[2])))
        # Los avisos inyectados no traen causa; el del motor, «verified». Tor
        # puede conectar de verdad entre un aviso y el siguiente.
        if m[1] == "READY_TOR" and m[3].strip() != "verified":
            problems.append(f"READY_TOR que no es del motor: {l}")
        continue
    m = re.match(r"aviso descartado (\w+) gen=(-?\d+) vigente=(-?\d+)", l)
    if m:
        seq.append(("descartado", m[1], int(m[2]), int(m[3])))
# Ningún READY con una generación inferior a otra ya vista: una vez que hay
# generación nueva, la vieja no puede volver a activar nada.
top = -1
for e in seq:
    if e[0] == "estado":
        if e[1].startswith("READY") and e[2] < top:
            problems.append(f"READY de generación superada: {e}")
        top = max(top, e[2])
# Tras un aviso inyectado en bloqueo, la línea de tiempo sigue en BLOCKED.
for t in open(f"{d}/linea.log").read().splitlines():
    if "tras" in t and "READY_TOR tardío" in t and "estado BLOCKED" not in t:
        problems.append(f"no siguió en bloqueo: {t}")
# Cada READY_TOR viene después de un VERIFYING de su misma generación.
verifying = set()
for e in seq:
    if e[0] == "estado" and e[1] == "VERIFYING":
        verifying.add(e[2])
    if e[0] == "estado" and e[1] == "READY_TOR" and e[2] not in verifying:
        problems.append(f"READY_TOR sin VERIFYING previo: {e}")
dropped = [e for e in seq if e[0] == "descartado"]
expected = {(g1, g2), (g1, g3), (g3 + 5, g3), (g3, g4)}
seen = {(e[2], e[3]) for e in dropped}
missing = sorted(expected - seen)
if missing:
    problems.append(f"avisos inyectados sin descartar (gen, vigente): {missing}")
ready = [e for e in seq if e[0] == "estado" and e[1].startswith("READY")]
probe = {}
for p in sorted(glob.glob(f"{d}/NET-08-*.probe.jsonl")):
    case = re.search(r"(NET-08-\w+)-", p)[1]
    ev = [json.loads(l) for l in open(p) if l.strip()]
    probe[case] = {e["test"]: e["ok"] for e in ev if e["test"] not in ("start", "end")}
# udp_quic y stun solo dicen que el envío no falló (en bloqueo el túnel lo
# tira); si algo saliera, la captura lo daría como fuga.
blocked_out = [t for t, ok in probe.get("NET-08-bloqueo", {}).items()
               if ok and t not in ("udp_quic", "stun")]
if blocked_out:
    problems.append(f"en bloqueo la sonda conectó: {blocked_out}")
summary = {"result": "FAIL" if problems else "PASS", "problems": problems,
           "generations": {"tor1": g1, "block1": g2, "tor2": g3, "block2": g4},
           "states": len([e for e in seq if e[0] == "estado"]), "ready": [e[1:] for e in ready],
           "discarded": [e[1:] for e in dropped], "probe": probe,
           "timeline": open(f"{d}/linea.log").read().splitlines()}
json.dump(summary, open(f"{d}/net08.json", "w"), ensure_ascii=False, indent=1)
print(json.dumps({k: summary[k] for k in ("result", "problems", "generations", "states", "ready")},
                 ensure_ascii=False))
print("descartados:", len(dropped), dropped[:12])
PY
bash "$here/session.sh" stop "$serial"
# El veredicto del ensayo también cuenta, no solo el de fugas.
grep -q '"result": "PASS"' "$dir/net08.json"
