#!/usr/bin/env bash
# Regenera los valores de referencia de la escala de fuente no lineal a partir
# de la clase original de androidx (ui-unit 1.13.0), tomada de la caché de
# Gradle, y los deja en apps/uihost/src/test/resources/fontscale-golden.txt.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
repo="$(cd "$here/../../.." && pwd)"
c="$HOME/.gradle/caches/modules-2/files-2.1"
aar=$(find "$c/androidx.compose.ui" -path "*ui-unit-android/1.13.0*" -name "*.aar" | head -1)
kt=$(find "$c/org.jetbrains.kotlin/kotlin-stdlib" -name "kotlin-stdlib-2.*.jar" ! -name "*sources*" | sort | tail -1)
col=$(find "$c/androidx.collection/collection-jvm" -name "collection-jvm-1.*.jar" ! -name "*sources*" | sort | tail -1)
[[ -n "$aar" && -n "$kt" && -n "$col" ]] || { echo "Falta ui-unit 1.13.0, kotlin-stdlib o collection-jvm en la caché de Gradle" >&2; exit 1; }
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
(cd "$work" && unzip -q "$aar" classes.jar)
cp="$work/classes.jar:$kt:$col"
javac -nowarn -cp "$cp" -d "$work" "$here/FontScaleGolden.java" 2>/dev/null
java -cp "$work:$cp" FontScaleGolden > "$repo/apps/uihost/src/test/resources/fontscale-golden.txt"
echo "$(grep -vc '^#' "$repo/apps/uihost/src/test/resources/fontscale-golden.txt") valores"
