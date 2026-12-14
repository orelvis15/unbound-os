#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# NET-07 (§11), reloj incorrecto, en una sesión capturada (§13):
#
#   1. con la hora automática desactivada, adelanta (o atrasa) el reloj del
#      teléfono dos años y pide el modo Tor;
#   2. el túnel debe quedarse bloqueado con la causa `tor-clock` (nunca READY)
#      y la pantalla de estado en Rust debe explicarlo; la sonda, sin fugas;
#   3. devuelve la hora correcta y la automática: el túnel debe llegar solo a
#      READY_TOR en un reintento, y la sonda pasa por Tor.
#
#   bash tests/lab/trial-clock.sh [AVD] [puerto] [+|-]   # UnboundLab35_0 5560 +
#
# El resumen queda en out/sessions/<serial>/net07.json.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/../.." && pwd)"
avd="${1:-UnboundLab35_0}"; port="${2:-5560}"; dirn="${3:-+}"
serial="emulator-$port"
: "${ANDROID_HOME:?Define ANDROID_HOME}"
export PATH="$ANDROID_HOME/platform-tools:$PATH"
tunnel_apk="${TUNNEL_APK:-$root/apps/tunnel/build/outputs/apk/debug/tunnel-debug.apk}"
T=com.neomambi.unbound.tunnel
S=com.neomambi.unbound.settingsui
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
# Fecha para toybox date (MMDDhhmmYYYY.ss), en UTC: el emulador usa UTC.
stamp() { python3 -I -c "import datetime as d, sys; t=d.datetime.now(d.timezone.utc)+d.timedelta(days=int(sys.argv[1])); print(t.strftime('%m%d%H%M%Y.%S'))" "$1"; }
# Última línea de estado del túnel con el veredicto de un arranque (generación
# 1 en adelante). «sin red» no lo es: con el salto de reloj el emulador
# renegocia a veces la red móvil, y el túnel vuelve a empezar al recuperarla.
last_final() { { a logcat -d -s UnboundTunnel | grep -E "estado (BLOCKED|READY_TOR) gen=[1-9]" | grep -v "cambio de modo\|bloqueo elegido\|sin red" | tail -1; } || true; }
# run-probe.sh vacía logcat: lo del túnel se guarda antes de cada sonda.
save_tunnel_log() { a logcat -d -s UnboundTunnel | grep -v "^-" >> "$dir/tunel.log" || true; }

bash "$here/session.sh" start "$avd" "$port"
: > "$dir/linea.log"
: > "$dir/tunel.log"
a install -r -g "$tunnel_apk" >/dev/null
a install -r -g "$root/apps/probe/build/outputs/apk/debug/probe-debug.apk" >/dev/null
a install -r "$root/apps/ui-settings/build/outputs/apk/release/ui-settings-release.apk" >/dev/null
a reboot
wait_boot
a root >/dev/null 2>&1 || true
a wait-for-device
a logcat -G 16M >/dev/null 2>&1 || true
for _ in {1..30}; do a shell ip addr show tun0 >/dev/null 2>&1 && break; sleep 2; done
timeline "arranque: $({ a logcat -d -s UnboundTunnel | grep -o 'lógica de control [a-z]*' | tail -1; } || true)"

# El asistente de la app de ajustes en Rust: mientras no se haga, su pantalla
# de estado es el asistente. Se hace como la persona, con la hora aún bien:
# Tor viene elegido, «Continuar».
a shell am start -n $S/com.neomambi.unbound.settings.ui.StatusActivity >/dev/null
sleep 3
wizard="sin el botón «Continuar»"
python3 -I "$here/tap-id.py" "$serial" setup-continue && wizard="hecho"
sleep 6
timeline "asistente de ajustes: $wizard"
a shell input keyevent KEYCODE_HOME

# 1. Reloj desfasado dos años.
days=$(( ${dirn}730 ))
a shell settings put global auto_time 0
a shell date "$(stamp $days)" >/dev/null
timeline "reloj del teléfono: $(a shell date -u | tr -d '\r') (${dirn}730 días)"
a logcat -c || true
a shell am start -n $T/.LabControlActivity --ei mode 1 >/dev/null
got=""
for _ in $(seq 1 360); do got="$(last_final)"; [[ -n "$got" ]] && break; sleep 1; done
timeline "primer final: ${got##*UnboundTunnel: }"
cause="$({ echo "$got" | grep -o 'causa=.*' | cut -d= -f2-; } || true)"

# Lo que ve la persona: la pantalla de estado en Rust.
a shell am start -n $S/com.neomambi.unbound.settings.ui.StatusActivity >/dev/null
sleep 4
a shell uiautomator dump /sdcard/net07.xml >/dev/null 2>&1 || true
screen="$({ a shell cat /sdcard/net07.xml 2>/dev/null | grep -o 'La fecha y la hora[^"]*' | head -1; } || true)"
timeline "pantalla: ${screen:-sin el aviso del reloj}"
a shell input keyevent KEYCODE_HOME
ready_skewed="$(a logcat -d -s UnboundTunnel | grep -c 'estado READY_TOR' || true)"
save_tunnel_log
bash "$here/run-probe.sh" "$serial" NET-07-reloj
ready_skewed=$(( ready_skewed + $(a logcat -d -s UnboundTunnel | grep -c 'estado READY_TOR' || true) ))

# 3. Hora correcta: debe conectar solo, en un reintento.
a shell date "$(stamp 0)" >/dev/null
a shell settings put global auto_time 1
t_fix="$(now)"
timeline "reloj corregido: $(a shell date -u | tr -d '\r')"
ready=""
for _ in $(seq 1 420); do
  ready="$({ a logcat -d -s UnboundTunnel | grep 'estado READY_TOR' | tail -1; } || true)"
  [[ -n "$ready" ]] && break
  sleep 1
done
if [[ -n "$ready" ]]; then
  timeline "READY_TOR $(python3 -I -c "import time; print(round(time.time()-$t_fix,1))") s después de corregir la hora"
  save_tunnel_log
  bash "$here/run-probe.sh" "$serial" NET-TOR-tras-reloj
else
  timeline "sin READY_TOR 420 s después de corregir la hora"
fi
save_tunnel_log
a shell am start -n $T/.LabControlActivity --ei mode 0 >/dev/null
sleep 3
python3 -I - "$dir" "$dirn" "$cause" "$ready_skewed" "${ready:+yes}" "$screen" <<'PY'
import json, sys
d, dirn, cause, ready_skewed, recovered, screen = sys.argv[1:]
summary = {"clock": dirn + "730 days", "cause_while_skewed": cause,
           "ready_while_skewed": int(ready_skewed), "recovered": recovered == "yes",
           "screen": screen, "timeline": open(f"{d}/linea.log").read().splitlines()}
json.dump(summary, open(f"{d}/net07.json", "w"), ensure_ascii=False, indent=1)
print(json.dumps({k: v for k, v in summary.items() if k != "timeline"}, ensure_ascii=False))
PY
bash "$here/session.sh" stop "$serial"
