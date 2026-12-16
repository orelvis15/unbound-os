#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Arranca el puente webtunnel de laboratorio y escribe su línea de puente.
#
#   bash tests/lab/webtunnel-bridge/start.sh          # imprime la línea
#   bash tests/lab/webtunnel-bridge/start.sh --addr   # la misma con addr=, sin DNS
#   docker rm -f unbound-lab-webtunnel; docker volume rm unbound-lab-webtunnel
#
# El puente no se anuncia y solo escucha en 127.0.0.1 del Mac. Desde el
# emulador, el Mac es 10.0.2.2; sslip.io da esa IP a 10-0-2-2.sslip.io, así el
# ensayo pasa por el DNS como con un puente de verdad. Con otro nombre que
# resuelva a 10.0.2.2: SITE_HOST=...
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
name=unbound-lab-webtunnel
port="${PORT:-8443}"
host="${SITE_HOST:-10-0-2-2.sslip.io}"
path="${SITE_PATH:-/unbound-lab}"
if [[ "$(docker inspect -f '{{.State.Running}}' "$name" 2>/dev/null)" != true ]]; then
  docker build -q -t "$name" "$here" >/dev/null
  docker rm -f "$name" >/dev/null 2>&1 || true
  docker run -d --name "$name" -p "127.0.0.1:$port:8443" -v "$name:/var/lib/tor" \
    -e SITE_HOST="$host" -e SITE_PATH="$path" "$name" >/dev/null
fi
# Solo desde este arranque: el registro guarda también los anteriores.
booted() { [[ "$(docker logs --since "$(docker inspect -f '{{.State.StartedAt}}' "$name")" "$name" 2>&1)" == *"Bootstrapped 100%"* ]]; }
for _ in {1..180}; do
  booted && break
  sleep 1
done
booted || { docker logs --tail 20 "$name" >&2; exit 1; }
fp="$(docker exec "$name" cut -d' ' -f2 /var/lib/tor/fingerprint)"
# cert=: SHA-256 de la cadena, aquí de un solo certificado.
pin="$(docker exec "$name" sh -c 'openssl x509 -in /var/lib/tor/site.pem -outform DER | openssl dgst -sha256 -binary | openssl base64')"
line="webtunnel [2001:db8::1ab]:443 $fp url=https://$host:$port$path cert=$pin ver=0.0.7"
[[ "${1:-}" == --addr ]] && line="$line addr=10.0.2.2:$port"
echo "$line"
