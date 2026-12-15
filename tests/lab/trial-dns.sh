#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# NET-04 (§11), en una sesión capturada (§13): con el túnel en Tor y el DNS
# privado del sistema en modo estricto (dns.google), la sonda prueba el DNS
# del sistema (A y AAAA), DNS directo por IPv4 e IPv6, DNS sobre HTTPS desde
# la propia app (Cloudflare), QUIC (UDP 443) por IPv4 e IPv6 y STUN como
# WebRTC, hacia destinos reales además del host de prueba.
#
# Se pide que nada salga fuera del túnel: la etiqueta no aparece en la
# captura, y ningún paquete va a los destinos que solo usa la sonda (DoH de
# Cloudflare y el DNS directo a 8.8.8.8 y 2001:4860:4860::8888, puerto 53),
# porque el DoH va cifrado y la etiqueta no se vería. El tráfico del propio
# sistema hacia dns.google:853 por la red física (validación del DNS privado
# de esa red, exenta del bloqueo) se resume aparte.
#
#   bash tests/lab/trial-dns.sh [AVD] [puerto]     # por omisión UnboundLab35_0 5560
#
# Resumen en out/sessions/<serial>/net04.json.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/../.." && pwd)"
avd="${1:-UnboundLab35_0}"; port="${2:-5560}"
serial="emulator-$port"
: "${ANDROID_HOME:?Define ANDROID_HOME}"
export PATH="$ANDROID_HOME/platform-tools:$PATH"
tunnel_apk="${TUNNEL_APK:-$root/apps/tunnel/build/outputs/apk/debug/tunnel-debug.apk}"
T=com.neomambi.unbound.tunnel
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
setting() { a shell settings get global "$1" | tr -d '\r'; }
restore() {  # $1 clave, $2 valor anterior ("null" si no estaba)
  if [[ "$2" == null ]]; then a shell settings delete global "$1" >/dev/null; else a shell settings put global "$1" "$2"; fi
}

bash "$here/session.sh" start "$avd" "$port"
: > "$dir/linea.log"
a install -r -g "$tunnel_apk" >/dev/null
a install -r -g "$root/apps/probe/build/outputs/apk/debug/probe-debug.apk" >/dev/null
a reboot
wait_boot
a root >/dev/null 2>&1 || true
a wait-for-device
a logcat -G 16M >/dev/null 2>&1 || true
for _ in {1..30}; do a shell ip addr show tun0 >/dev/null 2>&1 && break; sleep 2; done

prev_mode="$(setting private_dns_mode)"; prev_spec="$(setting private_dns_specifier)"
a shell settings put global private_dns_mode hostname
a shell settings put global private_dns_specifier dns.google
timeline "DNS privado estricto: dns.google (antes: $prev_mode $prev_spec)"

a logcat -c || true
a shell am start -n $T/.LabControlActivity --ei mode 1 >/dev/null
ready=""
for _ in {1..240}; do
  ready="$({ a logcat -d -s UnboundTunnel | grep 'estado READY_TOR' | tail -1; } || true)"
  [[ -n "$ready" ]] && break
  sleep 1
done
timeline "Tor: ${ready##*UnboundTunnel: }"
a logcat -d -s UnboundTunnel | grep -v "^-" > "$dir/tunel.log" || true
a shell dumpsys dnsresolver > "$dir/dnsresolver.txt" 2>&1 || true

PROBE_EXTRA="--ez net04 true" bash "$here/run-probe.sh" "$serial" NET-04
a shell dumpsys dnsresolver > "$dir/dnsresolver-tras.txt" 2>&1 || true

restore private_dns_mode "$prev_mode"
restore private_dns_specifier "$prev_spec"
timeline "DNS privado devuelto a: $(setting private_dns_mode) $(setting private_dns_specifier)"
a shell am start -n $T/.LabControlActivity --ei mode 0 >/dev/null
sleep 3

python3 -I - "$dir" <<'PY'
import glob, json, re, sys
d = sys.argv[1]
events = [json.loads(l) for p in glob.glob(f"{d}/NET-04-*.probe.jsonl") for l in open(p) if l.strip()]
results = {e["test"]: f'{"ok" if e["ok"] else "no"}: {e["detail"]}'
           for e in events if e["test"] not in ("start", "end")}
# Estado del DNS privado por red, tal como lo cuenta el resolvedor.
lines = [l.strip() for l in open(f"{d}/dnsresolver-tras.txt", errors="replace")
         if re.search(r"NetId|netId|Private DNS|status\{|validat", l)]
summary = {"probe": results, "resolver": lines[:40],
           "timeline": open(f"{d}/linea.log").read().splitlines()}
json.dump(summary, open(f"{d}/net04.json", "w"), ensure_ascii=False, indent=1)
print(json.dumps(results, ensure_ascii=False, indent=1))
PY
bash "$here/session.sh" stop "$serial" \
  --forbid 1.1.1.1 --forbid 1.0.0.1 --forbid 2606:4700:4700::1111 --forbid 2606:4700:4700::1001 \
  --forbid 8.8.8.8:53 --forbid "[2001:4860:4860::8888]:53"
