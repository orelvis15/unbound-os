#!/usr/bin/env bash
# Un ensayo de la sonda con captura propia del enlace exterior (§13).
#
#   bash tests/lab/run-probe.sh emulator-5560 NET-01 [--allow ip:puerto/proto ...]
#
# 1. Abre una captura nueva en la consola del emulador (network capture).
# 2. Lanza la sonda con una etiqueta aleatoria y espera a que termine.
# 3. Cierra la captura (la especificación exige cerrar antes de analizar).
# 4. Ejecuta leakcheck.py y deja la evidencia JSON junto a la captura.
# Código de salida: el de leakcheck (0 PASS, 1 FAIL, 2 entrada no válida).
set -euo pipefail
serial="${1:?Uso: run-probe.sh <serial> <caso> [opciones de leakcheck]}"
case_id="${2:?Falta el ID de caso}"
shift 2
here="$(cd "$(dirname "$0")" && pwd)"
out="$here/out/trials"
mkdir -p "$out"
label="mp$(openssl rand -hex 6)"
pcap="$out/$case_id-$label.pcap"
adb_() { adb -s "$serial" "$@"; }
adb_ emu network capture stop >/dev/null 2>&1 || true
adb_ emu network capture start "$pcap" >/dev/null
adb_ logcat -c
adb_ shell am start -S -n com.neomambi.unbound.probe/.ProbeActivity \
  --es domain lab.unbound.test --es host 10.0.2.2 --es label "$label" --ez auto true >/dev/null
for _ in $(seq 1 90); do
  adb_ logcat -d -s UnboundProbe | grep "$label" | grep -q '"test":"end"' && break
  sleep 2
done
adb_ logcat -d -s UnboundProbe | grep "$label" | sed 's/.*UnboundProbe: //' > "$out/$case_id-$label.probe.jsonl"
adb_ emu network capture stop >/dev/null
sleep 1
echo "ensayo $case_id etiqueta $label"
python3 -I - "$out/$case_id-$label.probe.jsonl" <<'PY'
import json, sys
for line in open(sys.argv[1]):
    o = json.loads(line)
    print(f"  {o['test']:24} {'ok' if o['ok'] else 'falla':6} {o['detail']}")
PY
set +e
python3 -I "$here/leakcheck.py" "$pcap" --label "$label" --probe-host 10.0.2.2 \
  --case "$case_id" --json "$out/$case_id-$label.json" "$@"
