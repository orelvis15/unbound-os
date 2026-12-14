#!/usr/bin/env bash
# Regenera las secuencias de paridad de las listas perezosas y sus goldens con
# Compose real. Aparte de regenerate.sh: no toca el corpus de árboles.
#
#   1. corpus/lazy.py -> tests/lazy/fixtures/lazy_*.json (casos a mano y
#      secuencias aleatorias deterministas)
#   2. Oráculo LazyOracle.kt (Compose Multiplatform 1.13.0, JVM): ejecuta cada
#      secuencia y escribe tests/lazy/goldens/*.json
#   3. cargo test --test lazy_golden: LazyListState debe reproducir todos los
#      goldens.
#
# Los goldens no se editan a mano: si el paso 3 falla, el fallo está en el
# port. Variables: SEED (semilla del generador), SEQUENCES (secuencias
# aleatorias).
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
crate="$(dirname "$here")"
fixtures="$crate/tests/lazy/fixtures"
goldens="$crate/tests/lazy/goldens"
seed="${SEED:-1592597105}" # 0x5EED1A71
sequences="${SEQUENCES:-400}"

mkdir -p "$fixtures" "$goldens"
rm -f "$fixtures"/*.json "$goldens"/*.json

python3 -I -B "$here/corpus/lazy.py" "$fixtures" "$seed" "$sequences"
(cd "$here" && ./gradlew --no-daemon -q runLazy --args="'$fixtures' '$goldens'")
(cd "$crate" && cargo test -q --test lazy_golden)
