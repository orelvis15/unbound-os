#!/usr/bin/env bash
# Regenera los casos de paridad y sus goldens con Compose real.
#
#   1. Casos a mano: corpus/handwritten.py -> tests/fixtures/NN_*.json
#   2. Árboles aleatorios: examples/gen_random_fixtures.rs (semilla fija)
#      -> tests/fixtures/random_NN.json
#   3. Oráculo (Compose Multiplatform 1.13.0, JVM): mide cada caso y escribe
#      tests/goldens/*.json
#   4. cargo test --test golden: el motor debe reproducir todos los goldens.
#
# Los goldens no se editan a mano: si el paso 4 falla, el fallo está en el
# port. Variables: SEED (semilla del generador), TREES (número de árboles).
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
crate="$(dirname "$here")"
fixtures="$crate/tests/fixtures"
goldens="$crate/tests/goldens"
seed="${SEED:-1592597104}" # 0x5EED1A70
trees="${TREES:-2000}"

mkdir -p "$fixtures" "$goldens"
rm -f "$fixtures"/*.json "$goldens"/*.json

python3 -I -B "$here/corpus/handwritten.py" "$fixtures"
(cd "$crate" && cargo run -q --example gen_random_fixtures -- "$fixtures" "$seed" "$trees")
(cd "$here" && ./gradlew --no-daemon -q run --args="'$fixtures' '$goldens'")
(cd "$crate" && cargo test -q --test golden)
