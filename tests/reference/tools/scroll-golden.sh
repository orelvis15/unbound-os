#!/usr/bin/env bash
# Regenera los valores de referencia del desplazamiento táctil (fling, velocidad
# y pendiente) a partir de las clases originales de androidx (Compose 1.13.0:
# ui, foundation, animation, animation-core, runtime), tomadas de la caché de
# Gradle, y los deja en apps/uihost/src/test/resources/:
#   fling-decay-golden.txt   DecayAnimation + SplineBasedFloatDecayAnimationSpec
#   fling-frames-golden.txt  DefaultFlingBehavior.performFling fotograma a fotograma
#   velocity-golden.txt      VelocityTracker como lo usa DragGestureNode
#   touchslop-golden.txt     TouchSlopDetector vertical
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
repo="$(cd "$here/../../.." && pwd)"
out="$repo/apps/uihost/src/test/resources"
c="$HOME/.gradle/caches/modules-2/files-2.1"
v=1.13.0
aar() { find "$c/$1" -path "*/$v/*" -name "*.aar" | head -1; }
newest() { find "$c/$1" -name "$2" ! -name "*sources*" ! -name "*-all.jar" | sort -V | tail -1; }
aars=(
  "$(aar androidx.compose.ui/ui-android)"
  "$(aar androidx.compose.ui/ui-unit-android)"
  "$(aar androidx.compose.ui/ui-geometry-android)"
  "$(aar androidx.compose.ui/ui-util-android)"
  "$(aar androidx.compose.foundation/foundation-android)"
  "$(aar androidx.compose.animation/animation-android)"
  "$(aar androidx.compose.animation/animation-core-android)"
  "$(aar androidx.compose.runtime/runtime-android)"
)
kt=$(newest org.jetbrains.kotlin/kotlin-stdlib "kotlin-stdlib-2.*.jar")
kx=$(newest org.jetbrains.kotlinx/kotlinx-coroutines-core-jvm "kotlinx-coroutines-core-jvm-1.*.jar")
col=$(newest androidx.collection/collection-jvm "collection-jvm-1.*.jar")
for f in "${aars[@]}" "$kt" "$kx" "$col"; do
  [[ -n "$f" && -f "$f" ]] || { echo "Falta en la caché de Gradle: Compose $v (ui, foundation, animation, runtime), kotlin-stdlib, kotlinx-coroutines-core-jvm o collection-jvm" >&2; exit 1; }
done
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cp="$kt:$kx:$col"
i=0
for f in "${aars[@]}"; do
  mkdir -p "$work/aar$i"
  (cd "$work/aar$i" && unzip -q "$f" classes.jar)
  cp="$cp:$work/aar$i/classes.jar"
  i=$((i + 1))
done
mkdir -p "$work/classes"
# Sustitutos mínimos de android.* (stubs/): rozamiento, Looper y Parcelable.
javac -nowarn -cp "$cp" -d "$work/classes" $(find "$here/stubs" -name "*.java") "$here/ScrollGolden.java"
run() { java -cp "$work/classes:$cp" "$@"; }

{
  echo "# DecayAnimation(splineBasedDecay) de animation 1.13.0."
  echo "# rozamiento densidad velocidad valorInicial duraciónNs destino : (tNs valor velocidad)..."
  echo "# floats como bits IEEE en hexadecimal (floatToIntBits)."
  run -Dunbound.scrollFriction=0.015 ScrollGolden decay main
  run -Dunbound.scrollFriction=0.009 ScrollGolden decay alt
  run -Dunbound.scrollFriction=0.025 ScrollGolden decay alt
} > "$out/fling-decay-golden.txt"
{
  echo "# DefaultFlingBehavior.performFling de foundation 1.13.0 con splineBasedDecay(densidad)."
  echo "# R rozamiento t0(ns del primer fotograma)"
  echo "# P patrón pasos(ns, cíclicos desde t0)"
  echo "# F densidad velocidad patrón topes fotogramas velocidadSobrante delta..."
  run ScrollGolden fling
} > "$out/fling-frames-golden.txt"
{
  echo "# VelocityTracker de ui 1.13.0 (Lsq2VelocityTracker) alimentado como en DragGestureNode."
  echo "# T nombre máximo; luego D/M/U tiempoMs y [historial tiempo y]... = velocidadRecortada velocidadLibre"
  run ScrollGolden velocity
} > "$out/velocity-golden.txt"
{
  echo "# TouchSlopDetector(Vertical) de foundation 1.13.0."
  echo "# S pendiente x0 y0 | x y desbordeY ('-' si no se cruzó)..."
  run ScrollGolden slop
} > "$out/touchslop-golden.txt"
for f in fling-decay-golden.txt fling-frames-golden.txt velocity-golden.txt touchslop-golden.txt; do
  echo "$f: $(grep -vc '^#' "$out/$f") líneas"
done
