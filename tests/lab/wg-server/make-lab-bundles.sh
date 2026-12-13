#!/usr/bin/env bash
# Convierte las configuraciones de par del servidor de laboratorio en
# paquetes firmados de Unbound (uno por emulador A, B, C).
#
#   bash tests/lab/wg-server/make-lab-bundles.sh [lab-1|lab-2]
#   adb -s emulator-5560 push tests/lab/out/lab-1-peer1.unbound /sdcard/Download/
#
# Los paquetes incluyen la clave privada del par (campo lab_private_key) y
# solo los acepta la variante debug del túnel.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
repo="$(cd "$here/../../.." && pwd)"
server="${1:-lab-1}"
case "$server" in
  lab-1) port=51820 ;;
  lab-2) port=51821 ;;
  *) echo "Servidor desconocido: $server" >&2; exit 2 ;;
esac
# Docker Desktop no monta rutas de /Volumes: UNBOUND_WG_CONFIG permite usar otra.
cfg="${UNBOUND_WG_CONFIG:-$here/config}/$server"
[[ -d "$cfg/peer1" ]] || { echo "Arrancar antes el servidor (docker compose up -d)" >&2; exit 1; }
python3 -I "$repo/tests/lab/bundle/make_bundle.py" keygen >/dev/null
server_pub=$(cat "$cfg/server/publickey-server")
for peer in "$cfg"/peer*/; do
  name=$(basename "$peer")
  conf="$peer/$name.conf"
  priv=$(awk -F' = ' '/^PrivateKey/{print $2}' "$conf")
  addr=$(awk -F' = ' '/^Address/{print $2}' "$conf" | cut -d, -f1)
  dns=$(awk -F' = ' '/^DNS/{print $2}' "$conf" | cut -d, -f1)
  psk=$(awk -F' = ' '/^PresharedKey/{print $2}' "$conf")
  [[ "$addr" == */* ]] || addr="$addr/32"
  args=(bundle --name "$server" --endpoint "10.0.2.2:$port" --server-pub "$server_pub"
        --address "$addr" --dns "$dns" --lab-private-key "$priv"
        --out "$repo/tests/lab/out/$server-$name.unbound")
  [[ -n "$psk" ]] && args+=(--psk "$psk")
  python3 -I "$repo/tests/lab/bundle/make_bundle.py" "${args[@]}"
done
