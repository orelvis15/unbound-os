#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
set -eu
: "${SITE_HOST:?}" "${SITE_PATH:?}"
d=/var/lib/tor
if [ ! -f "$d/site.pem" ]; then
  openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes -days 365 \
    -subj "/CN=$SITE_HOST" -addext "subjectAltName=DNS:$SITE_HOST" \
    -keyout "$d/site.key" -out "$d/site.pem" 2>/dev/null
fi
chown -R tor "$d"; chmod 700 "$d"; chmod 600 "$d/site.key"
cat > /etc/tor/torrc <<CONF
User tor
DataDirectory $d
Log notice stdout
SocksPort 0
BridgeRelay 1
# Solo para el laboratorio: no se anuncia a nadie ni comprueba si se le ve.
PublishServerDescriptor 0
AssumeReachable 1
Address 192.0.2.1
ORPort 127.0.0.1:9001
ExtORPort auto
ExitPolicy reject *:*
Nickname UnboundLab
ServerTransportPlugin webtunnel exec /usr/local/bin/webtunnel-server
ServerTransportListenAddr webtunnel 127.0.0.1:15000
ServerTransportOptions webtunnel url=https://$SITE_HOST$SITE_PATH
CONF
cat > /etc/nginx/nginx.conf <<CONF
user nginx;
events {}
http {
  access_log off;
  server {
    listen 8443 ssl;
    server_name $SITE_HOST;
    ssl_certificate $d/site.pem;
    ssl_certificate_key $d/site.key;
    location / { default_type text/html; return 200 "<h1>Sitio de laboratorio</h1>"; }
    location = $SITE_PATH {
      proxy_pass http://127.0.0.1:15000;
      proxy_http_version 1.1;
      proxy_set_header Upgrade \$http_upgrade;
      proxy_set_header Connection "upgrade";
      proxy_set_header Accept-Encoding "";
      proxy_set_header Host \$host;
      proxy_buffering off;
      proxy_read_timeout 1h;
    }
  }
}
CONF
nginx
exec tor -f /etc/tor/torrc
