#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# DNS privado del sistema desactivado por defecto (§2; riesgo abierto de
# docs/ESTADO.md), en sesiones capturadas (§13).
#
# Con el modo «Automático» de fábrica, el resolvedor del sistema, exento del
# bloqueo, abre conexiones de DNS sobre TLS (puerto 853) hacia el DNS de la red
# física y, cuando la VPN cae de golpe, hacia las direcciones internas del túnel
# por la red física. El túnel escribe private_dns_default_mode=off al arrancar
# (PrivateDnsDefault), sin tocar private_dns_mode, que es la elección del
# usuario.
#
# Dos pasadas, cada una con su captura. En cada una se borran los dos
# ajustes, como en un teléfono recién instalado, y se arranca dos veces: en el
# primer arranque el túnel escribe el ajuste desde su receptor de arranque
# (LOCKED_BOOT_COMPLETED); el segundo es como cualquier arranque posterior, y
# desde él se decide:
#
#   control  sin WRITE_SECURE_SETTINGS el túnel no puede cambiar nada; la
#            captura tiene que mostrar tráfico al 853, o el ensayo no sabría
#            detectarlo y no vale;
#   arreglo  con WRITE_SECURE_SETTINGS, como en la ROM (firma de plataforma);
#            se pide: el túnel escribió «off», private_dns_mode sin tocar,
#            cero paquetes al 853 y cero fugas.
#
# Lo que sale al 853 durante el primer arranque, antes de que el túnel escriba
# el ajuste, se cuenta aparte (dot_first_boot): en la ROM pasa una sola vez.
#
# Tras el segundo arranque: Tor hasta READY_TOR, una ronda de la sonda y dos
# SIGKILL del proceso del túnel (lo rearranca su vigía), que es cuando caía la
# VPN y salían los SYN hacia las direcciones del túnel.
#
#   bash tests/lab/trial-privdns.sh [AVD] [puerto]   # por omisión UnboundLab35_0 5560
#
# Resultado en out/trials/privdns-<fecha>/privdns.json; cada pasada en su
# carpeta (control/, arreglo/).
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/../.." && pwd)"
avd="${1:-UnboundLab35_0}"; port="${2:-5560}"
serial="emulator-$port"
: "${ANDROID_HOME:?Define ANDROID_HOME}"
export PATH="$ANDROID_HOME/platform-tools:$PATH"
tunnel_apk="${TUNNEL_APK:-$root/apps/tunnel/build/outputs/apk/debug/tunnel-debug.apk}"
probe_apk="$root/apps/probe/build/outputs/apk/debug/probe-debug.apk"
T=com.neomambi.unbound.tunnel
WSS=android.permission.WRITE_SECURE_SETTINGS
trial="$here/out/trials/privdns-$(date -u +%Y%m%dT%H%M%SZ)"
mkdir -p "$trial"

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
setting() { a shell settings get global "$1" | tr -d '\r'; }
pid_of() { a shell pidof "$1" 2>/dev/null | tr -d '\r' || true; }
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
granted() { if a shell dumpsys package $T | grep -q "$WSS: granted=true"; then echo 1; else echo 0; fi; }
# adb root reinicia adbd: hasta que no vuelve, las órdenes fallan sin avisar.
root_ok() {
  a root >/dev/null 2>&1 || true
  for _ in {1..30}; do
    [[ "$(a shell id -u 2>/dev/null | tr -d '\r')" == 0 ]] && return 0
    sleep 1
  done
  timeline "adb sin root"
  return 1
}
abort() {  # $1 = motivo; cierra la sesión y para el ensayo
  timeline "ABORTADO: $1"
  bash "$here/session.sh" stop "$serial" >/dev/null 2>&1 || true
  exit 1
}

reboot_and_wait() {
  # adb reboot vuelve antes de que el sistema se apague: se espera a otro
  # arranque del núcleo y no basta con sys.boot_completed.
  local before after
  before="$(a shell cat /proc/sys/kernel/random/boot_id | tr -d '\r')"
  a reboot
  for _ in {1..180}; do
    after="$(a shell cat /proc/sys/kernel/random/boot_id 2>/dev/null | tr -d '\r' || true)"
    [[ -n "$after" && "$after" != "$before" ]] && break
    sleep 1
  done
  [[ -n "$after" && "$after" != "$before" ]] || abort "el emulador no reinició"
  wait_boot
  root_ok || abort "adb sin root tras reiniciar"
  for _ in {1..30}; do a shell ip addr show tun0 >/dev/null 2>&1 && break; sleep 2; done
}

run_pass() {  # $1 = control | arreglo
  local kind="$1" t_first t_reboot p first i
  bash "$here/session.sh" start "$avd" "$port"
  : > "$dir/linea.log"
  a install -r -g "$tunnel_apk" >/dev/null
  a install -r -g "$probe_apk" >/dev/null
  root_ok || abort "adb sin root"
  if [[ "$kind" == control ]]; then
    a shell pm revoke $T $WSS
    [[ "$(granted)" == 0 ]] || abort "$kind: no se pudo quitar $WSS"
  else
    a shell pm grant $T $WSS
    [[ "$(granted)" == 1 ]] || abort "$kind: no se pudo conceder $WSS"
  fi
  timeline "$kind: antes private_dns_mode=$(setting private_dns_mode) private_dns_default_mode=$(setting private_dns_default_mode)"
  # Como un teléfono recién instalado: nadie eligió modo ni hay valor por defecto.
  a shell settings delete global private_dns_mode >/dev/null
  a shell settings delete global private_dns_default_mode >/dev/null
  [[ "$(setting private_dns_mode) $(setting private_dns_default_mode)" == "null null" ]] \
    || abort "$kind: no se pudieron borrar los ajustes"
  t_first="$(now)"
  timeline "$kind: primer arranque"
  reboot_and_wait
  for _ in {1..20}; do [[ "$(setting private_dns_default_mode)" == off ]] && break; sleep 1; done
  timeline "$kind: permiso=$(granted) tras el primer arranque private_dns_mode=$(setting private_dns_mode) private_dns_default_mode=$(setting private_dns_default_mode) registro=[$(a logcat -d -s UnboundPrivateDns | grep -o 'DNS privado.*' | tr -d '\r' | paste -sd'|' -)]"

  # Desde aquí se decide: cualquier arranque después del primero.
  t_reboot="$(now)"
  timeline "$kind: segundo arranque"
  reboot_and_wait
  a shell am start -n $T/.LabControlActivity --ei mode 1 >/dev/null
  if ! first="$(wait_ready 240)"; then
    timeline "$kind: Tor no llegó a READY_TOR"
    first=""
  else
    timeline "$kind: READY_TOR pid=$first private_dns_mode=$(setting private_dns_mode) private_dns_default_mode=$(setting private_dns_default_mode)"
  fi
  a shell dumpsys connectivity > "$dir/connectivity.txt" 2>&1 || true
  bash "$here/run-probe.sh" "$serial" "PRIVDNS-$kind"
  for i in 1 2; do
    p="$(pid_of $T)"
    timeline "$kind: kill -9 $i pid=$p"
    [[ -n "$p" ]] && a shell kill -9 "$p"
    if p="$(wait_ready 120)"; then
      timeline "$kind: READY_TOR de nuevo $i pid=$p"
    else
      timeline "$kind: sin READY_TOR tras el kill $i"
    fi
    sleep 15
  done
  [[ "$(granted)" == "$([[ "$kind" == control ]] && echo 0 || echo 1)" ]] \
    || timeline "$kind: el permiso cambió durante la pasada ($(granted))"
  timeline "$kind: final private_dns_mode=$(setting private_dns_mode) private_dns_default_mode=$(setting private_dns_default_mode)"
  a logcat -d -s UnboundPrivateDns UnboundGuard > "$dir/registro.txt" 2>&1 || true
  bash "$here/session.sh" stop "$serial" --forbid '*:853' --since "$t_reboot" || true
  # Lo mismo desde el primer arranque, para contar lo que sale antes del ajuste.
  local labels=()
  while read -r l; do labels+=(--label "$l"); done < "$dir/labels"
  python3 -I "$here/leakcheck.py" "$dir/exterior.pcap" "${labels[@]}" --probe-host 10.0.2.2 \
    --forbid '*:853' --since "$t_first" --json "$dir/desde-primer-arranque.json" \
    > "$dir/desde-primer-arranque.txt" 2>&1 || true
  rm -rf "${trial:?}/$kind"
  cp -Rp "$dir" "$trial/$kind"
}

run_pass control
run_pass arreglo

python3 -I - "$trial" <<'PY'
import json, re, sys
d = sys.argv[1]
summary, problems = {}, []
for kind in ("control", "arreglo"):
    ev = json.load(open(f"{d}/{kind}/evidencia.json"))
    first_ev = json.load(open(f"{d}/{kind}/desde-primer-arranque.json"))
    lines = open(f"{d}/{kind}/linea.log").read().splitlines()
    text = "\n".join(lines)
    dot_names = {n: c for n, c in ev.get("dns_queries", {}).items() if "dnsotls" in n}
    other_leaks = ev["leaks"] - ev["forbidden_hits"]
    after = re.search(r"tras el primer arranque private_dns_mode=(\S+) private_dns_default_mode=(\S+)", text)
    final = re.search(r"final private_dns_mode=(\S+) private_dns_default_mode=(\S+)", text)
    summary[kind] = {
        "packets": ev["packets"], "dot_packets": ev["forbidden_hits"], "other_leaks": other_leaks,
        "dot_exits": [e for e in ev["unknown_exits"] if e.endswith(":853")],
        "dot_first_boot": first_ev["forbidden_hits"] - ev["forbidden_hits"],
        "dot_probe_queries": dot_names,
        "after_first_boot": after.groups() if after else None,
        "final": final.groups() if final else None,
        "ready_tor": text.count("READY_TOR pid=") + text.count("READY_TOR de nuevo"),
    }
    if other_leaks:
        problems.append(f"{kind}: {other_leaks} fugas aparte del 853")
    if summary[kind]["ready_tor"] != 3:
        problems.append(f"{kind}: READY_TOR {summary[kind]['ready_tor']} de 3")
c, f = summary["control"], summary["arreglo"]
if c["dot_packets"] == 0:
    problems.append("control sin tráfico al 853: el ensayo no sabría detectarlo")
if c["after_first_boot"] != ("null", "null"):
    problems.append(f"control: el túnel cambió el ajuste sin permiso {c['after_first_boot']}")
if f["after_first_boot"] != ("null", "off"):
    problems.append(f"arreglo: el túnel no dejó off sin tocar la elección del usuario {f['after_first_boot']}")
if f["final"] != ("null", "off"):
    problems.append(f"arreglo: ajuste final {f['final']}")
if f["dot_packets"]:
    problems.append(f"arreglo: {f['dot_packets']} paquetes al 853 {f['dot_exits']}")
out = {"result": "FAIL" if problems else "PASS", "problems": problems, **summary}
json.dump(out, open(f"{d}/privdns.json", "w"), ensure_ascii=False, indent=1)
print(json.dumps(out, ensure_ascii=False, indent=1))
sys.exit(1 if problems else 0)
PY
