#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
#
# Regenera los resultados de referencia del lector QR (tests/golden/decode/)
# con ZXing 3.5.4 en la JVM y deja todas las imágenes de caja negra de ZXing
# en <dir>, para comprobarlas con:
#
#   UNBOUND_QR_CORPUS=<dir> cargo test -p unbound-qr --test decode_golden
#
# Uso: tools/decode-corpus.sh <dir>
#
# Variables opcionales:
#   ZXING_JAR  jar de com.google.zxing:core:3.5.4 (si no, el de la caché de
#              Gradle o, si no está, se descarga de Maven Central)
#   ZXING_SRC  árbol de fuentes de ZXing 3.5.4 ya extraído (si no, se descarga
#              el tar.gz de la etiqueta zxing-3.5.4 de GitHub, ~130 MB, y se
#              extrae solo core/src/test/resources/blackbox)
#   JAVA       java de un JDK 11 o posterior (si no, $JAVA_HOME/bin/java o java)
#
# Las imágenes de caja negra de ZXing son Apache-2.0 (ver NOTICE).

set -eu

if [ $# -ne 1 ]; then
  echo "uso: $0 <dir>" >&2
  exit 2
fi
full=$1
here=$(cd "$(dirname "$0")/.." && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

jar_sha1=955fcd6bcd0723ddfb8ee6ed502d5fdf0e9676a9
if [ -z "${ZXING_JAR:-}" ]; then
  for j in "$HOME"/.gradle/caches/modules-2/files-2.1/com.google.zxing/core/3.5.4/*/core-3.5.4.jar; do
    [ -f "$j" ] && ZXING_JAR=$j
  done
fi
if [ -z "${ZXING_JAR:-}" ]; then
  ZXING_JAR=$tmp/core-3.5.4.jar
  curl -fsSL -o "$ZXING_JAR" \
    https://repo1.maven.org/maven2/com/google/zxing/core/3.5.4/core-3.5.4.jar
fi
if [ "$(shasum -a 1 "$ZXING_JAR" | cut -d' ' -f1)" != "$jar_sha1" ]; then
  echo "$ZXING_JAR no es core-3.5.4.jar (SHA-1 distinto)" >&2
  exit 1
fi

if [ -z "${ZXING_SRC:-}" ]; then
  curl -fsSL -o "$tmp/zxing.tar.gz" \
    https://github.com/zxing/zxing/archive/refs/tags/zxing-3.5.4.tar.gz
  tar -xzf "$tmp/zxing.tar.gz" -C "$tmp" zxing-zxing-3.5.4/core/src/test/resources/blackbox
  ZXING_SRC=$tmp/zxing-zxing-3.5.4
fi
blackbox=$ZXING_SRC/core/src/test/resources/blackbox

if [ -z "${JAVA:-}" ]; then
  if [ -n "${JAVA_HOME:-}" ]; then
    JAVA=$JAVA_HOME/bin/java
  else
    JAVA=java
  fi
fi

mkdir -p "$full"
cd "$here"
"$JAVA" -Djava.awt.headless=true -cp "$ZXING_JAR" tools/QrDecodeGolden.java \
  --blackbox "$blackbox" --full "$full" --out tests/golden/decode
