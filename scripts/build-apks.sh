#!/usr/bin/env bash
# Compila el motor de red (Rust) y las aplicaciones (Gradle) y deja las APK
# listas para la ROM en prebuilt/, con su Android.bp y sumas SHA-256.
#
#   bash scripts/build-apks.sh            # release (para imágenes)
#   VARIANT=debug bash scripts/build-apks.sh
#
# Requisitos: JDK 17+, Android SDK (ANDROID_HOME), NDK y Rust con los
# destinos aarch64-linux-android y x86_64-linux-android.
set -euo pipefail
repo="$(cd "$(dirname "$0")/.." && pwd)"
variant="${VARIANT:-release}"
Variant="$(tr '[:lower:]' '[:upper:]' <<< "${variant:0:1}")${variant:1}"
out="$repo/prebuilt"

if [[ -x "$repo/net/scripts/build-android.sh" || -f "$repo/net/scripts/build-android.sh" ]]; then
  bash "$repo/net/scripts/build-android.sh"
else
  echo "aviso: sin net/scripts/build-android.sh; el túnel quedará sin motor (bloqueo permanente)" >&2
fi

(cd "$repo/apps" && ./gradlew --no-daemon \
  ":tunnel:assemble$Variant" ":settings:assemble$Variant" \
  ":mesh:assemble$Variant" ":probe:assembleDebug")

mkdir -p "$out/apk"
copy() { # módulo nombre variante
  local dir="$repo/apps/$1/build/outputs/apk/$3"
  local apk
  apk=$(ls "$dir"/*.apk 2>/dev/null | head -1 || true)
  if [[ -z "$apk" ]]; then
    echo "sin APK para $1" >&2
    return 1
  fi
  cp "$apk" "$out/apk/$2.apk"
}
copy tunnel UnboundTunnel "$variant"
copy settings UnboundSettings "$variant"
copy mesh UnboundMesh "$variant" || true
copy probe UnboundProbe debug || true

cat > "$out/Android.bp" <<'BP'
// Generado por scripts/build-apks.sh: no editar a mano.
// Las APK se vuelven a firmar con la clave de plataforma del build.

android_app_import {
    name: "UnboundTunnel",
    apk: "apk/UnboundTunnel.apk",
    certificate: "platform",
    privileged: true,
    system_ext_specific: true,
    dex_preopt: { enabled: false },
}

android_app_import {
    name: "UnboundSettings",
    apk: "apk/UnboundSettings.apk",
    certificate: "platform",
    privileged: true,
    system_ext_specific: true,
    dex_preopt: { enabled: false },
    // Clientes de servicios de GrapheneOS: Unbound no usa su infraestructura.
    overrides: ["AppStore", "Auditor", "InfoApp"],
}
BP
if [[ -f "$out/apk/UnboundMesh.apk" ]]; then
cat >> "$out/Android.bp" <<'BP'

android_app_import {
    name: "UnboundMesh",
    apk: "apk/UnboundMesh.apk",
    certificate: "platform",
    privileged: true,
    system_ext_specific: true,
    dex_preopt: { enabled: false },
}
BP
fi
if [[ -f "$out/apk/UnboundProbe.apk" ]]; then
cat >> "$out/Android.bp" <<'BP'

android_app_import {
    name: "UnboundProbe",
    apk: "apk/UnboundProbe.apk",
    certificate: "platform",
    system_ext_specific: true,
    dex_preopt: { enabled: false },
}
BP
fi
(cd "$out/apk" && shasum -a 256 *.apk > SHA256SUMS)
cat "$out/apk/SHA256SUMS"
