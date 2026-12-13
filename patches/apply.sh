#!/usr/bin/env bash
# Aplica la serie de parches de Unbound sobre un árbol GrapheneOS sincronizado.
# Cada subdirectorio de patches/ refleja la ruta del proyecto en el árbol
# (p. ej. patches/frameworks/base/*.patch → frameworks/base). Es idempotente:
# un parche ya aplicado se omite.
#
#   source build/envsetup.sh && bash vendor/unbound/patches/apply.sh
set -euo pipefail
top="${ANDROID_BUILD_TOP:-$(pwd)}"
here="$(cd "$(dirname "$0")" && pwd)"
status=0
while IFS= read -r -d '' patch; do
  rel="${patch#"$here"/}"
  project="$(dirname "$rel")"
  dir="$top/$project"
  [[ -d "$dir/.git" || -f "$dir/.git" ]] || { echo "FALTA $project"; status=1; continue; }
  if git -C "$dir" apply --reverse --check "$patch" 2>/dev/null; then
    echo "ya aplicado  $rel"
  elif git -C "$dir" apply --check "$patch" 2>/dev/null; then
    git -C "$dir" apply "$patch"
    echo "aplicado     $rel"
  else
    echo "CONFLICTO    $rel (revisar tras actualizar GrapheneOS)"
    status=1
  fi
done < <(find "$here" -name '*.patch' -print0 | sort -z)
exit "$status"
