#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Puentes snowflake: lo que sale del teléfono es la web tras la que se esconde
# el intermediario, los servidores STUN y el canal cifrado con los voluntarios,
# y nada más (§5.3), en una sesión capturada (§13). Fases:
#
#   voluntario    READY_TOR y una ronda de la sonda por Tor;
#   bloqueado     reinicio con PIN y sin desbloquear: ni siquiera pregunta;
#   desbloqueado  tras el PIN vuelve a READY_TOR sin intervención;
#   sin_web       ni la web ni el intermediario existen: no conecta y no prueba
#                 otra cosa.
#
#   BRIDGES=FICHERO bash tests/lab/trial-snowflake.sh [AVD] [puerto]   # por omisión UnboundLab35_0 5560
#   TUNNEL_APK=RUTA para ensayar otra versión
#
# Usa la red pública de snowflake. FICHERO trae una o más líneas de puente (las
# de Tor Browser sirven); no se guarda en el repositorio ni sale en el
# resultado. Los voluntarios son de otras personas: si en el momento no hay
# ninguno que funcione, el resultado es «no concluyente» (salida 2), salvo que
# además haya salido algo indebido.
#
# Pone el PIN 1234 al emulador y lo quita al terminar.
# Resultado en out/trials/snowflake-<fecha>/snowflake.json.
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
line="$(grep -m1 '^snowflake ' "${BRIDGES:?BRIDGES=fichero con líneas de puente snowflake}")"
trial="$here/out/trials/snowflake-$(date -u +%Y%m%dT%H%M%SZ)"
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
phase_start voluntario
lab "--es own_bridges '$line' --ei mode 1"
ready 300
a logcat -d -s UnboundTunnel > "$dir/previo.log"
bash "$here/run-probe.sh" "$serial" SNOWFLAKE
phase_end voluntario
cat "$dir/previo.log" >> "$dir/fase-voluntario.log"

a shell locksettings set-pin $PIN >/dev/null
phase_start bloqueado
reboot_locked bloqueado
sleep 45
phase_end bloqueado

a logcat -c
phase_start desbloqueado
unlock
ready 300
phase_end desbloqueado
a shell locksettings clear --old $PIN >/dev/null

lab --ez clear true --ei mode 0
sleep 8
a logcat -c
phase_start sin_web
lab "--es own_bridges '$(python3 -I - "$line" <<'PY'
import re, sys
print(re.sub(r" fronts?=\S+", " fronts=web-que-no-existe.invalid", re.sub(r" url=\S+", " url=https://tampoco-existe.invalid/", sys.argv[1])))
PY
)' --ei mode 1"
sleep 75
phase_end sin_web
lab --ez clear true --ei mode 0
sleep 3

bash "$here/session.sh" stop "$serial" || true
cp -Rp "$dir" "$trial/sesion"

PYTHONDONTWRITEBYTECODE=1 python3 "$here/snowflake_report.py" "$trial" "$line"
