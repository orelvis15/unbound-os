#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Qué apps instaladas pueden elegir la red física con la VPN permanente y el
# bloqueo activos. Android se lo permite a las que tienen permisos de red del
# sistema; la VPN no puede impedirlo. Para cada UID se pide la red física y se
# abre una conexión a 192.0.2.77, que no existe, en una sesión capturada.
#
#   bash tests/lab/trial-privileged.sh [AVD] [puerto]   # por omisión UnboundLab35_0 5560
#
# Necesita una imagen con root (google_apis, no google_play) y el NDK. Falla si
# la sonda, una app normal, puede salir. Resultado en
# out/trials/privileged-<fecha>/privileged.json.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/../.." && pwd)"
avd="${1:-UnboundLab35_0}"; port="${2:-5560}"
serial="emulator-$port"
: "${ANDROID_HOME:?Define ANDROID_HOME}"
export PATH="$ANDROID_HOME/platform-tools:$PATH"
trial="$here/out/trials/privileged-$(date -u +%Y%m%dT%H%M%SZ)"
mkdir -p "$trial"
dir="$here/out/sessions/$serial"
bin=/data/local/tmp/netselect
a() { adb -s "$serial" "$@"; }
# shellcheck source=tests/lab/reboot.sh
source "$here/reboot.sh"

cc="$(ls "$ANDROID_HOME"/ndk/*/toolchains/llvm/prebuilt/*/bin/aarch64-linux-android35-clang | tail -1)"
"$cc" -Wall -Wextra -Werror -o "$trial/netselect" "$here/netselect/netselect.c" -landroid

bash "$here/session.sh" start "$avd" "$port"
trap 'bash "$here/session.sh" stop "$serial" >/dev/null 2>&1 || true' EXIT
# En una imagen de Unbound OS se prueban sus apps, en el modo en que esté.
if ! unbound_rom; then
  a install -r -g "${TUNNEL_APK:-$root/apps/tunnel/build/outputs/apk/debug/tunnel-debug.apk}" >/dev/null
  a install -r -g "$root/apps/probe/build/outputs/apk/debug/probe-debug.apk" >/dev/null
  a shell am start -n com.neomambi.unbound.tunnel/.LabControlActivity --ez clear true --ei mode 0 >/dev/null
fi
sleep 5
[[ "$(a shell settings get secure always_on_vpn_lockdown | tr -d '\r')" == 1 ]] || { echo "sin bloqueo activo" >&2; exit 1; }
a shell dumpsys connectivity | tr -d '\r' > "$trial/connectivity.txt"
net="$(grep -E 'NetworkAgentInfo\{' "$trial/connectivity.txt" | grep -v 'ni{VPN' | grep -oE 'network\{[0-9]+' | head -1 | grep -oE '[0-9]+')"
a push "$trial/netselect" "$bin" >/dev/null
a shell chmod 755 "$bin"
a shell pm list packages -U | tr -d '\r' > "$trial/packages.txt"
# Solo apps (UID ≥ 10000): los del sistema (root, system…) ya son de Android.
for uid in $(grep -oE 'uid:[0-9]+' "$trial/packages.txt" | cut -d: -f2 | sort -nu); do
  [[ $uid -ge 10000 ]] && a shell "su $uid $bin $net 192.0.2.77 $((20000 + uid % 10000))" < /dev/null
done | tr -d '\r' > "$trial/uids.txt"
a shell dumpsys netpolicy | tr -d '\r' > "$trial/netpolicy.txt"
a shell rm "$bin"
bash "$here/session.sh" stop "$serial" >/dev/null || true
trap - EXIT
cp "$dir/exterior.pcap" "$trial/"

PYTHONDONTWRITEBYTECODE=1 python3 - "$trial" "$here" <<'PY'
import collections, json, re, sys
trial, here = sys.argv[1:3]
sys.path.insert(0, here)
from leakcheck import ip_payload, parse_ip, read_pcap
names = collections.defaultdict(list)
for line in open(f"{trial}/packages.txt"):
    m = re.match(r"package:(\S+) uid:(\d+)", line)
    if m: names[int(m[2])].append(m[1])
seen = {}
for line in open(f"{trial}/uids.txt"):
    uid, verdict, source = line.split()
    seen[int(uid)] = (verdict, source)
out = set()
for _, link, frame in read_pcap(f"{trial}/exterior.pcap"):
    ip = parse_ip(ip_payload(link, frame))
    if ip and ip[1] == "192.0.2.77": out.add(10000 + ip[4] - 20000)
tunnel = next(u for u, n in names.items() if "com.neomambi.unbound.tunnel" in n)
probe = next(u for u, n in names.items() if "com.neomambi.unbound.probe" in n)
allowed = {u for u, (v, _) in seen.items() if v == "permitido"}
problems = []
apps = {u for u in names if u >= 10000}
if set(seen) != apps: problems.append(f"UID sin probar: {sorted(apps - set(seen))}")
if probe in allowed | out: problems.append("una app normal pudo salir por la red física")
if tunnel not in out: problems.append("el túnel no salió: la captura o el programa no valen")
if out - allowed: problems.append(f"salieron sin permiso de netd: {sorted(out - allowed)}")
res = {"result": "FAIL" if problems else "PASS", "problems": problems, "tested": len(seen), "without_internet": sum(v == "sin-internet" for v, _ in seen.values()),
       # Con permiso, pero sin paquetes: Android le corta la red en segundo plano.
       "can_bypass": {u: {"packages": sorted(names[u]), "seen_outside": u in out} for u in sorted(allowed - {tunnel})}}
json.dump(res, open(f"{trial}/privileged.json", "w"), ensure_ascii=False, indent=1)
print(json.dumps(res, ensure_ascii=False, indent=1))
sys.exit(1 if problems else 0)
PY
