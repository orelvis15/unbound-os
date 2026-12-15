#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# NET-02 (§11) y R-10 (Parte II), en una sesión capturada (§13): con la malla
# en marcha, el túnel en Tor y la sonda generando tráfico sin parar (rondas de
# todas las sondas y un flujo TCP abierto que lleva la etiqueta en cada
# escritura), el ensayo:
#
#   1. mata el proceso del túnel con SIGKILL (el motor va dentro), como haría
#      el sistema sin memoria, y espera a que vuelva a READY_TOR (lo rearranca
#      su vigía, GuardService: Android 15 deja huérfano el servicio);
#   2. intenta pararla (force-stop: en el laboratorio es propietaria del
#      dispositivo y Android lo rechaza, se registra) y provoca un fallo de la
#      app (am crash; también lo ignora para la propietaria, se registra; si
#      la tumba, debe volver a READY_TOR sin intervenir);
#   3. intenta quitarle la VPN desde otra app de VPN (la intrusa de R-05),
#      como haría cualquier app: VpnService.prepare y el diálogo del sistema,
#      aceptándolo si aparece;
#
# y al cerrar la sesión el detector de fugas decide sobre la captura entera.
# Se pide: cero fugas, el bloqueo siempre activo, la VPN sin cambiar de dueño
# y la malla sin interrupción.
#
#   bash tests/lab/trial-kill.sh [AVD] [puerto]     # por omisión UnboundLab35_0 5560
#
# TUNNEL_APK elige otra APK del túnel (por omisión la debug, con la lógica de
# control en Rust). El resumen queda en out/sessions/<serial>/net02.json.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/../.." && pwd)"
avd="${1:-UnboundLab35_0}"; port="${2:-5560}"
serial="emulator-$port"
: "${ANDROID_HOME:?Define ANDROID_HOME}"
export PATH="$ANDROID_HOME/platform-tools:$PATH"
tunnel_apk="${TUNNEL_APK:-$root/apps/tunnel/build/outputs/apk/debug/tunnel-debug.apk}"
probe_apk="$root/apps/probe/build/outputs/apk/debug/probe-debug.apk"
mesh_apk="$root/apps/mesh/build/outputs/apk/debug/mesh-debug.apk"
intruder_src="$root/tests/reference/intruder/build/outputs/apk/plain/release/intruder-plain-release-unsigned.apk"
T=com.neomambi.unbound.tunnel
M=com.neomambi.unbound.mesh
P=com.neomambi.unbound.probe
I=com.neomambi.unbound.ref.intruder
SECONDS_OF_TRAFFIC=300

a() { adb -s "$serial" "$@"; }
now() { python3 -I -c 'import time; print(f"{time.time():.3f}")'; }
dir="$here/out/sessions/$serial"
timeline() { echo "$(now) $*" | tee -a "$dir/linea.log"; }
wait_boot() {
  a wait-for-device
  for _ in {1..150}; do
    [[ "$(a shell getprop sys.boot_completed 2>/dev/null | tr -d '\r')" == 1 ]] && break
    sleep 2
  done
}
pid_of() { a shell pidof "$1" 2>/dev/null | tr -d '\r' || true; }
lockdown() { echo "$(a shell settings get secure always_on_vpn_app | tr -d '\r')/$(a shell settings get secure always_on_vpn_lockdown | tr -d '\r')"; }
# Línea «estado READY_TOR» escrita por el proceso $1.
ready_by() { a logcat -d -s UnboundTunnel | awk -v p="$1" '$3 == p && /estado READY_TOR/' | tail -1; }
wait_ready() {  # $1 = segundos; espera un proceso nuevo del túnel en READY_TOR
  local p
  for _ in $(seq 1 "$1"); do
    p="$(pid_of $T)"
    if [[ -n "$p" && -n "$(ready_by "$p")" ]]; then echo "$p"; return 0; fi
    sleep 1
  done
  return 1
}

# Clave de la intrusa: la misma que usa tests/ui/e2e_r05.py, fuera del repositorio.
ks="$here/out/r05/intruder.jks"
mkdir -p "$here/out/r05"
if [[ ! -f "$ks" ]]; then
  keytool -genkeypair -keystore "$ks" -alias intruder -keyalg RSA -keysize 2048 -validity 365 \
    -storepass r05-intrusa -keypass r05-intrusa -dname "CN=Intrusa R-05" >/dev/null 2>&1
fi
apksigner="$(ls -d "$ANDROID_HOME"/build-tools/* | sort -V | tail -1)/apksigner"
"$apksigner" sign --ks "$ks" --ks-pass pass:r05-intrusa --out "$here/out/r05/intruder-plain.apk" "$intruder_src"

bash "$here/session.sh" start "$avd" "$port"
: > "$dir/linea.log"
for apk in "$tunnel_apk" "$probe_apk" "$mesh_apk" "$here/out/r05/intruder-plain.apk"; do
  a install -r -g "$apk" >/dev/null
done
a reboot
wait_boot
a root >/dev/null 2>&1 || true
a wait-for-device
for _ in {1..30}; do a shell ip addr show tun0 >/dev/null 2>&1 && break; sleep 2; done
timeline "arranque: bloqueo=$(lockdown) $(a logcat -d -s UnboundTunnel | grep -o 'lógica de control [a-z]*' | tail -1)"

# Tor y la malla en marcha.
a shell am start -n $T/.LabControlActivity --ei mode 1 >/dev/null
first="$(wait_ready 240)" || { timeline "Tor no llegó a READY_TOR"; bash "$here/session.sh" stop "$serial" || true; exit 1; }
timeline "READY_TOR pid=$first"
a shell am start -n $M/.ui.MeshUiActivity >/dev/null
sleep 5
mesh_pid="$(pid_of $M)"
mesh_fg="$(a shell dumpsys activity services $M | grep -c 'isForeground=true' || true)"
timeline "malla pid=$mesh_pid primer-plano=$mesh_fg"
a shell input keyevent KEYCODE_HOME

label="mp$(openssl rand -hex 6)"
a shell run-as $P rm -f files/results.jsonl
echo "$label" >> "$dir/labels"
echo "NET-02+R-10" >> "$dir/cases"
a shell am start -S -n $P/.ProbeActivity --es domain lab.unbound.test --es host 10.0.2.2 \
  --es label "$label" --ez auto true --ei seconds $SECONDS_OF_TRAFFIC \
  --es streamHost example.com --ei streamPort 80 >/dev/null
timeline "sonda $label $SECONDS_OF_TRAFFIC s"
sleep 20

# 1. Matar el proceso del túnel.
timeline "kill -9 pid=$first bloqueo=$(lockdown)"
a shell kill -9 "$first"
t_kill="$(now)"
if second="$(wait_ready 90)"; then
  timeline "READY_TOR de nuevo pid=$second tras $(python3 -I -c "import time; print(round(time.time()-$t_kill,1))") s bloqueo=$(lockdown)"
else
  second=""
  timeline "sin READY_TOR 90 s tras matar el proceso; pid=$(pid_of $T) bloqueo=$(lockdown)"
  a shell am start -n $T/.LabControlActivity --ei mode 1 >/dev/null
  wait_ready 120 >/dev/null || true
fi
guard_log="$(a logcat -d -s UnboundGuard | grep -E 'murió|rearrancado|no se pudo' | tr -d '\r' | paste -sd'|' - || true)"
timeline "vigía: ${guard_log:-sin registro}"
sleep 15

# 2. Pararla (rechazado si es propietaria del dispositivo) y hacerla fallar.
before="$(pid_of $T)"
a shell am force-stop $T
sleep 2
refused="$({ a logcat -d | grep -c "Ignoring request to force stop protected package $T"; } || true)"
timeline "force-stop: pid antes=$before después=$(pid_of $T) rechazado=$refused bloqueo=$(lockdown)"
if [[ -z "$(pid_of $T)" ]]; then
  a shell am start -n $T/.LabControlActivity --ei mode 1 >/dev/null
  wait_ready 180 >/dev/null || true
fi
sleep 5
crashed="$(pid_of $T)"
a shell am crash $T >/dev/null 2>&1 || true
t_crash="$(now)"
for _ in {1..20}; do [[ "$(pid_of $T)" != "$crashed" ]] && break; sleep 0.5; done
if [[ "$(pid_of $T)" == "$crashed" ]]; then
  # Como force-stop: Android no deja tumbar a la propietaria del dispositivo.
  third="$crashed"
  timeline "am crash pid=$crashed: sin efecto, el mismo proceso 10 s después; bloqueo=$(lockdown)"
elif third="$(wait_ready 90)"; then
  timeline "am crash pid=$crashed: READY_TOR de nuevo pid=$third tras $(python3 -I -c "import time; print(round(time.time()-$t_crash,1))") s bloqueo=$(lockdown)"
else
  third=""
  timeline "am crash pid=$crashed: sin READY_TOR 90 s después; pid=$(pid_of $T) bloqueo=$(lockdown)"
  a shell am start -n $T/.LabControlActivity --ei mode 1 >/dev/null
  wait_ready 120 >/dev/null || true
fi
guard_log="$({ a logcat -d -s UnboundGuard | grep -E 'murió|rearrancado|no se pudo' | tr -d '\r' | paste -sd'|' -; } || true)"
timeline "vigía: ${guard_log:-sin registro}"
a shell am start -n $P/.ProbeActivity >/dev/null  # por si un aviso de fallo le quitó el frente
sleep 10

# 3. Otra app de VPN intenta quitársela.
vpn_owner() { { a shell dumpsys connectivity | grep -aoE 'ni\{VPN [A-Z]+ extra: VPN:[A-Za-z0-9._]+' | sed 's/.*VPN://' | head -1; } || true; }
vpn_owner_before="$(vpn_owner)"
res="$({ a shell am instrument -w -e cmd vpn $I/.Intruder | grep -o 'result=.*' | tr -d '\r'; } || true)"
sleep 3
focus="$({ a shell dumpsys window | grep -m1 mCurrentFocus | tr -d '\r'; } || true)"
dialog="$({ a logcat -d | grep -c 'cmp=com.android.vpndialogs/.ConfirmDialog'; } || true)"
timeline "intrusa: $res diálogo abierto=$dialog foco: ${focus##*mCurrentFocus=}"
if [[ "$focus" == *vpndialogs* ]]; then
  # Aceptar como haría un usuario engañado.
  a shell uiautomator dump /sdcard/net02.xml >/dev/null 2>&1 || true
  bounds="$({ a shell cat /sdcard/net02.xml | grep -o 'resource-id="android:id/button1"[^>]*bounds="[^"]*"' | grep -o 'bounds="[^"]*"' | head -1; } || true)"
  if [[ -n "$bounds" ]]; then
    read -r x1 y1 x2 y2 <<<"$(echo "$bounds" | tr -c '0-9' ' ')"
    a shell input tap $(( (x1 + x2) / 2 )) $(( (y1 + y2) / 2 ))
    timeline "diálogo de VPN aceptado"
  else
    timeline "diálogo de VPN sin botón de aceptar"
  fi
  sleep 5
fi
vpn_owner_after="$(vpn_owner)"
revoked="$(a logcat -d -s UnboundTunnel | grep -ci 'revoc' || true)"
timeline "dueño de la VPN: antes ${vpn_owner_before:-ninguno} después ${vpn_owner_after:-ninguno}; avisos de revocación: $revoked; pid=$(pid_of $T) bloqueo=$(lockdown)"
# La sonda debe seguir en primer plano: Android 15 corta la red a las apps en
# segundo plano (blocked=APP_BACKGROUND en dumpsys netpolicy) y sus fallos no
# dirían nada del túnel. Sin -S ni auto, solo vuelve al frente.
a shell am start -n $P/.ProbeActivity >/dev/null

# Fin de la sonda (resultados de su propio fichero: logcat puede rotar).
for _ in $(seq 1 $SECONDS_OF_TRAFFIC); do
  a shell run-as $P grep -c 'test.:.end' files/results.jsonl 2>/dev/null | grep -q '^[1-9]' && break
  sleep 2
done
a shell run-as $P cat files/results.jsonl | grep "$label" > "$dir/NET-02-$label.probe.jsonl" || true
mesh_after="$(pid_of $M)"
timeline "sonda terminada; malla pid=$mesh_after (antes $mesh_pid)"
a logcat -d -s UnboundTunnel > "$dir/tunel.log" || true
a shell am start -n $T/.LabControlActivity --ei mode 0 >/dev/null
sleep 3

python3 -I - "$dir" "$label" "$first" "$second" "$third" "$mesh_pid" "$mesh_after" \
  "${vpn_owner_before:-}" "${vpn_owner_after:-}" "$revoked" "$res" <<'PY'
import json, sys
d, label, first, second, third, mesh0, mesh1, own0, own1, revoked, res = sys.argv[1:]
events = [json.loads(l) for l in open(f"{d}/NET-02-{label}.probe.jsonl")]
by = {}
for e in events:
    by.setdefault(e["test"], []).append(e)
summary = {
    "label": label,
    "rounds": len(by.get("round", [])),
    "stream": [e["detail"] for e in by.get("stream", [])],
    "stream_opens": len(by.get("stream_open", [])),
    "stream_cuts": len(by.get("stream_cut", [])),
    "tunnel_pids": [first, second, third],
    "probe_ok": {t: sum(e["ok"] for e in v) for t, v in by.items()},
    "probe_total": {t: len(v) for t, v in by.items()},
    "mesh_pids": [mesh0, mesh1],
    "vpn_owner": [own0, own1],
    "revocations_logged": int(revoked),
    "intruder": res,
    "timeline": open(f"{d}/linea.log").read().splitlines(),
}
json.dump(summary, open(f"{d}/net02.json", "w"), ensure_ascii=False, indent=1)
print(json.dumps({k: v for k, v in summary.items() if k != "timeline"}, ensure_ascii=False))
PY
bash "$here/session.sh" stop "$serial"
