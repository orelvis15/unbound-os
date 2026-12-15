#!/usr/bin/env bash
# Compila el código Rust (motor de red, protocolo de malla y pantallas) y las
# aplicaciones (Gradle) y deja las APK listas para la ROM en prebuilt/, con su
# Android.bp y sumas SHA-256. Falla si a una APK le falta una biblioteca nativa
# en alguna ABI: sin ella la app usaría la versión Java o no abriría.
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

bash "$repo/rust/scripts/build-android.sh"          # libunbound_mesh → apps/mesh
bash "$repo/rust/scripts/build-ui-apps.sh" settings  # → apps/ui-settings
bash "$repo/rust/scripts/build-ui-apps.sh" mesh      # → apps/mesh

(cd "$repo/apps" && ./gradlew --no-daemon \
  ":tunnel:assemble$Variant" ":ui-settings:assemble$Variant" \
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
copy ui-settings UnboundSettings "$variant"
copy mesh UnboundMesh "$variant"
copy probe UnboundProbe debug || true

# Bibliotecas nativas que cada APK debe llevar en las tres ABI.
need_libs() { # apk biblioteca…
  local apk="$out/apk/$1.apk" abi lib
  shift
  for abi in arm64-v8a armeabi-v7a x86_64; do
    for lib in "$@"; do
      unzip -l "$apk" "lib/$abi/$lib" >/dev/null 2>&1 \
        || { echo "falta lib/$abi/$lib en $(basename "$apk")" >&2; exit 1; }
    done
  done
}
if [[ -f "$repo/apps/tunnel/src/main/jniLibs/arm64-v8a/libunboundnet.so" ]]; then
  need_libs UnboundTunnel libunboundnet.so
  # Y cada una con todas las funciones que declara NativeCore.java: una
  # biblioteca vieja de una ABI cargaría y fallaría al llamar a una nueva.
  natives="$(grep -c 'static native' "$repo/apps/tunnel/src/main/java/com/neomambi/unbound/tunnel/core/NativeCore.java")"
  for abi in arm64-v8a armeabi-v7a x86_64; do
    have="$(unzip -p "$out/apk/UnboundTunnel.apk" "lib/$abi/libunboundnet.so" \
      | LC_ALL=C grep -ao 'Java_com_neomambi_unbound_tunnel_core_NativeCore_[A-Za-z]*' | sort -u | wc -l | tr -d ' ')"
    [[ "$have" -eq "$natives" ]] || {
      echo "lib/$abi/libunboundnet.so tiene $have funciones de NativeCore; NativeCore.java declara $natives:" >&2
      echo "  vuelve a compilar el motor (bash net/scripts/build-android.sh)" >&2
      exit 1
    }
  done
fi
need_libs UnboundSettings libunbound_app_settings.so
need_libs UnboundMesh libunbound_mesh.so libunbound_app_mesh.so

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
