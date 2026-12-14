#!/usr/bin/env bash
# Compila el oráculo de Launcher3 contra android.jar y lo convierte en
# build/l3oracle.dex con d8. Fuentes:
#   - src/com/android/launcher3/...: StringMatcherUtility.java,
#     LabelComparator.java, IntArray.java y Thunk.java copiados sin ningún
#     cambio de GrapheneOS platform_packages_apps_Launcher3
#     e3be6e904c587478030223d378af71462b85306b (Apache-2.0).
#   - src/androidx/annotation/Nullable.java: sustituto mínimo de la anotación
#     de androidx (solo documenta), para no depender de androidx.
#   - src/l3oracle/Main.java: lee el corpus y escribe los resultados.
#
# Uso: bash tests/reference/launcher-oracle/build.sh
# Variables: ANDROID_HOME (por defecto ~/Library/Android/sdk), ANDROID_PLATFORM
# (android-35), BUILD_TOOLS (la versión 37.x o 36.x más reciente instalada).
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
sdk="${ANDROID_HOME:-$HOME/Library/Android/sdk}"
platform="${ANDROID_PLATFORM:-android-35}"
android_jar="$sdk/platforms/$platform/android.jar"
[[ -f "$android_jar" ]] || { echo "error: no existe $android_jar" >&2; exit 1; }
if [[ -z "${BUILD_TOOLS:-}" ]]; then
    BUILD_TOOLS="$(ls -1 "$sdk/build-tools" | grep -E '^3[67]\.' | sort -V | tail -n 1)"
fi
d8="$sdk/build-tools/$BUILD_TOOLS/d8"
[[ -x "$d8" ]] || { echo "error: no existe $d8" >&2; exit 1; }

out="$here/build"
rm -rf "$out/classes" "$out/dex"
mkdir -p "$out/classes" "$out/dex"

# java.* se resuelve con la API de Java 11 del JDK (las lambdas necesitan su
# LambdaMetafactory; d8 las reescribe) y android.* con android.jar. Solo se usan
# clases de java.* que también existen en Android.
find "$here/src" -name '*.java' >"$out/sources.txt"
javac -nowarn -encoding UTF-8 --release 11 -classpath "$android_jar" \
    -d "$out/classes" @"$out/sources.txt"

find "$out/classes" -name '*.class' >"$out/classes.txt"
"$d8" --release --min-api 35 --lib "$android_jar" --output "$out/dex" @"$out/classes.txt"
mv "$out/dex/classes.dex" "$out/l3oracle.dex"
echo "$out/l3oracle.dex"
