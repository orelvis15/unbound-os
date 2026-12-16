# SPDX-License-Identifier: GPL-3.0-or-later
# Puente webtunnel de laboratorio: tor como puente sin publicar, el servidor
# webtunnel oficial y nginx delante con un certificado propio. Ver start.sh.
FROM golang:1.26-alpine AS build
RUN GOBIN=/out go install gitlab.torproject.org/tpo/anti-censorship/pluggable-transports/webtunnel/main/server@v0.0.7

FROM alpine:3.22
RUN apk add --no-cache tor nginx openssl
COPY --from=build /out/server /usr/local/bin/webtunnel-server
COPY entrypoint.sh /entrypoint.sh
VOLUME /var/lib/tor
EXPOSE 8443
ENTRYPOINT ["sh", "/entrypoint.sh"]
