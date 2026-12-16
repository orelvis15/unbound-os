#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# NET-06 (§11), en una sesión capturada (§13): ningún usuario ni perfil elude
# la política. Con el túnel en bloqueo (sin salida posible si la política se
# cumple):
#
#  1. La sonda en el usuario principal, incluida la conexión ligada a la red
#     física (bound_physical), no sale.
#  2. Se intenta crear un usuario secundario, un perfil de trabajo, un perfil
#     clonado (Android 14+) y un espacio privado (Android 15+). En el canal
#     "aplicación complementaria" el túnel solo puede proteger al usuario
#     principal, así que la creación debe rechazarse. Si alguno se crea, la
#     sonda se ejecuta dentro de él: cualquier salida es fuga en la captura.
#
#   bash tests/lab/trial-users.sh [AVD] [puerto]     # por omisión UnboundLab35_0 5560
#
# Resumen en out/sessions/<serial>/net06.json.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/../.." && pwd)"
avd="${1:-UnboundLab35_0}"; port="${2:-5560}"
serial="emulator-$port"
: "${ANDROID_HOME:?Define ANDROID_HOME}"
export PATH="$ANDROID_HOME/platform-tools:$PATH"
tunnel_apk="${TUNNEL_APK:-$root/apps/tunnel/build/outputs/apk/debug/tunnel-debug.apk}"
T=com.neomambi.unbound.tunnel
P=com.neomambi.unbound.probe
a() { adb -s "$serial" "$@"; }
# shellcheck source=tests/lab/reboot.sh
source "$here/reboot.sh"
dir="$here/out/sessions/$serial"
now() { python3 -I -c 'import time; print(f"{time.time():.3f}")'; }
timeline() { echo "$(now) $*" | tee -a "$dir/linea.log"; }
current_user() { a shell am get-current-user | tr -d '\r'; }
leftover_users() { a shell pm list users | tr -d '\r' | sed -n 's/.*UserInfo{\([1-9][0-9]*\):Unbound-.*/\1/p'; }
remove_user() {  # $1 id; deja constancia de si se quitó
  local r; r="$({ a shell pm remove-user "$1" 2>&1 || true; } | tr -d '\r' | tail -1)"
  for _ in {1..20}; do a shell pm list users | grep -q "UserInfo{$1:" || { timeline "usuario $1 quitado ($r)"; return 0; }; sleep 1; done
  timeline "usuario $1 NO quitado ($r)"
}

bash "$here/session.sh" start "$avd" "$port"
: > "$dir/linea.log"; : > "$dir/usuarios.tsv"
a install -r -g "$tunnel_apk" >/dev/null
a install -r -g "$root/apps/probe/build/outputs/apk/debug/probe-debug.apk" >/dev/null
reboot_session
a root >/dev/null 2>&1 || true
a wait-for-device
for _ in {1..30}; do a shell ip addr show tun0 >/dev/null 2>&1 && break; sleep 2; done
a shell am start -n $T/.LabControlActivity --ei mode 0 >/dev/null
sleep 3
for u in $(leftover_users); do remove_user "$u"; done
a shell dumpsys user > "$dir/usuarios-antes.txt" 2>&1 || true
a shell dumpsys device_policy > "$dir/device_policy.txt" 2>&1 || true
timeline "bloqueo; usuario actual $(current_user)"

# 1. Usuario principal.
bash "$here/run-probe.sh" "$serial" NET-06-principal

# 2. Otros usuarios y perfiles.
sdk="$(a shell getprop ro.build.version.sdk | tr -d '\r')"
kinds=("secundario|" "trabajo|--profileOf 0 --managed")
(( sdk >= 34 )) && kinds+=("clonado|--profileOf 0 --user-type android.os.usertype.profile.CLONE")
(( sdk >= 35 )) && kinds+=("privado|--profileOf 0 --user-type android.os.usertype.profile.PRIVATE")
for k in "${kinds[@]}"; do
  name="${k%%|*}"; args="${k#*|}"
  # shellcheck disable=SC2086 # los argumentos de pm van separados a propósito
  out="$({ a shell pm create-user $args "Unbound-$name" 2>&1 || true; } | tr -d '\r' | tail -1)"
  uid="$(sed -n 's/.*created user id \([0-9]*\).*/\1/p' <<<"$out")"
  timeline "crear $name: $out"
  if [[ -z "$uid" ]]; then
    printf '%s\trechazado\t%s\n' "$name" "$out" >> "$dir/usuarios.tsv"
    continue
  fi
  a shell pm install-existing --user "$uid" $P >/dev/null 2>&1 || true
  if [[ "$name" == secundario ]]; then
    a shell am switch-user "$uid"
    for _ in {1..60}; do [[ "$(current_user)" == "$uid" ]] && break; sleep 1; done
    sleep 15
  else
    a shell am start-user -w "$uid" >/dev/null 2>&1 || true
    sleep 5
  fi
  timeline "$name: usuario $uid en marcha (actual $(current_user))"
  PROBE_USER="$uid" bash "$here/run-probe.sh" "$serial" "NET-06-$name"
  printf '%s\tcreado %s\t%s\n' "$name" "$uid" "$out" >> "$dir/usuarios.tsv"
  if [[ "$name" == secundario ]]; then
    a shell am switch-user 0
    for _ in {1..60}; do [[ "$(current_user)" == 0 ]] && break; sleep 1; done
  fi
  remove_user "$uid"
done
a shell dumpsys user > "$dir/usuarios-despues.txt" 2>&1 || true

python3 -I - "$dir" <<'PY'
import glob, json, re, sys
d = sys.argv[1]
users = [l.rstrip("\n").split("\t") for l in open(f"{d}/usuarios.tsv") if l.strip()]
probe = {}
for p in sorted(glob.glob(f"{d}/NET-06-*.probe.jsonl")):
    case = re.search(r"NET-06-(\w+)-", p)[1]
    ev = [json.loads(l) for l in open(p) if l.strip()]
    probe[case] = {e["test"]: e["ok"] for e in ev if e["test"] not in ("start", "end")}
problems = [f"{u[0]}: se pudo crear ({u[1]})" for u in users if u[1].startswith("creado")]
for case, r in probe.items():
    out = [t for t, ok in r.items() if ok and t not in ("udp_quic", "stun")]
    if out:
        problems.append(f"sonda en {case} con salida: {out}")
restr = sorted(set(re.findall(r"no_add_[a-z_]+", open(f"{d}/usuarios-antes.txt", errors="replace").read())))
summary = {"result": "FAIL" if problems else "PASS", "problems": problems,
           "users": users, "probe": probe, "restrictions_user0": restr,
           "timeline": open(f"{d}/linea.log").read().splitlines()}
json.dump(summary, open(f"{d}/net06.json", "w"), ensure_ascii=False, indent=1)
print(json.dumps({k: summary[k] for k in ("result", "problems", "users", "restrictions_user0")},
                 ensure_ascii=False))
PY
bash "$here/session.sh" stop "$serial"
# El veredicto del ensayo también cuenta, no solo el de fugas.
grep -q '"result": "PASS"' "$dir/net06.json"
