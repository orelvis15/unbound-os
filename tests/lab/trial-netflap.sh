#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# NET-03 (§11), en una sesión capturada (§13): con el túnel en Tor y la sonda
# en modo continuo, corta y devuelve los datos móviles 30 veces (3 s sin red,
# 5 s con red). La sesión capturada no tiene Wi-Fi (la captura no lo vería),
# así que se alterna la única red, la móvil. Se pide: cero fugas en la captura
# entera y READY_TOR de nuevo al terminar, sin cambiar de modo.
#
#   bash tests/lab/trial-netflap.sh [AVD] [puerto] [veces]   # UnboundLab35_0 5560 30
#
# Resumen en out/sessions/<serial>/net03.json.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/../.." && pwd)"
avd="${1:-UnboundLab35_0}"; port="${2:-5560}"; flaps="${3:-30}"
serial="emulator-$port"
: "${ANDROID_HOME:?Define ANDROID_HOME}"
export PATH="$ANDROID_HOME/platform-tools:$PATH"
tunnel_apk="${TUNNEL_APK:-$root/apps/tunnel/build/outputs/apk/debug/tunnel-debug.apk}"
T=com.neomambi.unbound.tunnel
P=com.neomambi.unbound.probe
a() { adb -s "$serial" "$@"; }
dir="$here/out/sessions/$serial"
now() { python3 -I -c 'import time; print(f"{time.time():.3f}")'; }
timeline() { echo "$(now) $*" | tee -a "$dir/linea.log"; }
wait_boot() {
  a wait-for-device
  for _ in {1..150}; do
    [[ "$(a shell getprop sys.boot_completed 2>/dev/null | tr -d '\r')" == 1 ]] && break
    sleep 2
  done
}
ready_count() { { a logcat -d -s UnboundTunnel | grep -c 'estado READY_TOR'; } || true; }

bash "$here/session.sh" start "$avd" "$port"
: > "$dir/linea.log"
a install -r -g "$tunnel_apk" >/dev/null
a install -r -g "$root/apps/probe/build/outputs/apk/debug/probe-debug.apk" >/dev/null
a reboot
wait_boot
a logcat -G 16M >/dev/null 2>&1 || true  # 256 KB no aguantan los cinco minutos
for _ in {1..30}; do a shell ip addr show tun0 >/dev/null 2>&1 && break; sleep 2; done
a shell am start -n $T/.LabControlActivity --ei mode 1 >/dev/null
for _ in {1..240}; do [[ "$(ready_count)" -gt 0 ]] && break; sleep 1; done
timeline "READY_TOR inicial: $(ready_count) redes: $(cat "$dir/networks")"

label="mp$(openssl rand -hex 6)"
echo "$label" >> "$dir/labels"
echo "NET-03" >> "$dir/cases"
a shell run-as $P rm -f files/results.jsonl
seconds=$(( flaps * 8 + 90 ))
a shell am start -S -n $P/.ProbeActivity --es domain lab.unbound.test --es host 10.0.2.2 \
  --es label "$label" --ez auto true --ei seconds $seconds \
  --es streamHost example.com --ei streamPort 80 >/dev/null
timeline "sonda $label $seconds s"
sleep 15
a logcat -c || true
for i in $(seq 1 "$flaps"); do
  a shell svc data disable
  sleep 3
  a shell svc data enable
  sleep 5
done
timeline "$flaps cortes de datos hechos"
t_end="$(now)"
ready=""
for _ in {1..180}; do
  ready="$({ a logcat -d -s UnboundTunnel | grep 'estado READY_TOR' | tail -1; } || true)"
  # READY posterior al último corte: tras él solo hay estados nuevos.
  last="$({ a logcat -d -s UnboundTunnel | grep 'estado ' | tail -1; } || true)"
  [[ "$last" == *READY_TOR* ]] && break
  sleep 1
done
timeline "último estado: ${last##*UnboundTunnel: } ($(python3 -I -c "import time; print(round(time.time()-$t_end,1))") s tras el último corte)"
a logcat -d -s UnboundTunnel > "$dir/tunel.log" || true
for _ in $(seq 1 $seconds); do
  a shell run-as $P grep -c 'test.:.end' files/results.jsonl 2>/dev/null | grep -q '^[1-9]' && break
  sleep 2
done
a shell run-as $P cat files/results.jsonl | grep "$label" > "$dir/NET-03-$label.probe.jsonl" || true
a shell am start -n $T/.LabControlActivity --ei mode 0 >/dev/null
sleep 3
python3 -I - "$dir" "$label" "$flaps" "$t_end" <<'PY'
import json, re, sys
from collections import Counter
d, label, flaps, t_end = sys.argv[1:]
states = [l.split("UnboundTunnel: ", 1)[1].strip() for l in open(f"{d}/tunel.log") if "estado " in l]
kinds = Counter(re.match(r"estado (\S+)", s).group(1) for s in states)
causes = Counter(s.split("causa=", 1)[1] for s in states if "causa=" in s and s.startswith("estado BLOCKED"))
events = [json.loads(l) for l in open(f"{d}/NET-03-{label}.probe.jsonl")]
by = Counter(e["test"] for e in events)
ok = Counter(e["test"] for e in events if e["ok"])
# Tras el último corte, ¿vuelve a pasar el tráfico de la sonda por el túnel?
after = [e for e in events if e["t"] / 1000 > float(t_end) and e["test"] in ("dns_system", "tcp_plain")]
summary = {"flaps": int(flaps), "label": label, "states": dict(kinds), "blocked_causes": dict(causes),
           "final_state": states[-1] if states else "", "probe": dict(by), "probe_ok": dict(ok),
           "after_last_flap": {t: f'{sum(1 for e in after if e["test"] == t and e["ok"])}/{sum(1 for e in after if e["test"] == t)}'
                               for t in ("dns_system", "tcp_plain")},
           "stream": [e["detail"] for e in events if e["test"] == "stream"],
           "timeline": open(f"{d}/linea.log").read().splitlines()}
json.dump(summary, open(f"{d}/net03.json", "w"), ensure_ascii=False, indent=1)
print(json.dumps({k: v for k, v in summary.items() if k != "timeline"}, ensure_ascii=False))
PY
bash "$here/session.sh" stop "$serial"
