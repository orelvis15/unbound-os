#!/usr/bin/env bash
# Un ensayo de la sonda dentro de una sesión abierta con session.sh (§13).
#
#   bash tests/lab/run-probe.sh emulator-5560 NET-01
#
# PROBE_EXTRA añade extras de am a la sonda (p. ej. "--ez net04 true");
# PROBE_USER la lanza en otro usuario o perfil de Android (NET-06).
#
# Lanza la sonda con una etiqueta aleatoria, espera a que termine, guarda sus
# resultados y registra la etiqueta en la sesión. El veredicto de fuga lo da
# session.sh stop, sobre la captura completa ya cerrada. (La captura por
# consola, "network capture", no ve el tráfico unicast: el control negativo
# lo demostró, así que no se usa.)
set -euo pipefail
serial="${1:?Uso: run-probe.sh <serial> <caso>}"
case_id="${2:?Falta el ID de caso}"
here="$(cd "$(dirname "$0")" && pwd)"
dir="$here/out/sessions/$serial"
[[ -f "$dir/pid" ]] || { echo "Abrir antes la sesión con session.sh start" >&2; exit 2; }
label="mp$(openssl rand -hex 6)"
adb_() { adb -s "$serial" "$@"; }
adb_ logcat -c || true  # Android 8 a veces no puede vaciarlo; se filtra por etiqueta
adb_ shell am start -S ${PROBE_USER:+--user "$PROBE_USER"} -n com.neomambi.unbound.probe/.ProbeActivity \
  --es domain lab.unbound.test --es host 10.0.2.2 --es label "$label" --ez auto true \
  ${PROBE_EXTRA:-} >/dev/null
for _ in $(seq 1 150); do
  adb_ logcat -d -s UnboundProbe | grep "$label" | grep -q '"test":"end"' && break
  sleep 2
done
adb_ logcat -d -s UnboundProbe | grep "$label" | sed 's/.*UnboundProbe: //' > "$dir/$case_id-$label.probe.jsonl"
echo "$label" >> "$dir/labels"
echo "$case_id" >> "$dir/cases"
echo "ensayo $case_id etiqueta $label"
python3 -I - "$dir/$case_id-$label.probe.jsonl" <<'PY'
import json, sys
for line in open(sys.argv[1]):
    o = json.loads(line)
    print(f"  {o['test']:24} {'ok' if o['ok'] else 'falla':6} {o['detail']}")
PY
