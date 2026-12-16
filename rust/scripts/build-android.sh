#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Neo Mambi, LLC
#
# Compila libunbound_mesh.so (rust/mesh con la característica jni, release) para
# arm64-v8a, armeabi-v7a y x86_64 con páginas de 16 KB, la deja en un directorio
# de preparación (por defecto rust/target/android-staging/<abi>/) y la copia en
# apps/mesh/src/main/jniLibs/<abi>/, de donde la empaqueta UnboundMesh. Sin ella
# el servicio de malla usaría el protocolo de Java.
#
# Uso:
#   bash rust/scripts/build-android.sh            # todas las ABI
#   bash rust/scripts/build-android.sh arm64-v8a  # solo una
#   STAGING_DIR=/ruta bash rust/scripts/build-android.sh
#
# NDK: ANDROID_NDK_HOME (o ANDROID_NDK_ROOT); si no está definido se usa el
# NDK más reciente bajo $ANDROID_HOME/ndk, $ANDROID_SDK_ROOT/ndk o
# $HOME/Library/Android/sdk/ndk (macOS) / $HOME/Android/Sdk/ndk (Linux).
# Igual que net/scripts/build-android.sh.
set -euo pipefail

# 26 = Android 8.0, el mínimo de las apps (docs/DISPOSITIVOS.md).
API_LEVEL="${ANDROID_API_LEVEL:-26}"

script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
rust_dir="$(cd "$script_dir/.." && pwd)"
target_dir="${CARGO_TARGET_DIR:-$rust_dir/target}"
staging="${STAGING_DIR:-$target_dir/android-staging}"
app_jni="$rust_dir/../apps/mesh/src/main/jniLibs"

die() { echo "error: $*" >&2; exit 1; }

# --- Localizar el NDK -------------------------------------------------------
newest_ndk_in() {
    local base="$1"
    [[ -d "$base" ]] || return 1
    local newest
    newest="$(ls -1 "$base" 2>/dev/null | grep -E '^[0-9]+\.' | sort -t. -k1,1n -k2,2n -k3,3n | tail -n 1)"
    [[ -n "$newest" && -d "$base/$newest" ]] || return 1
    echo "$base/$newest"
}

ndk="${ANDROID_NDK_HOME:-${ANDROID_NDK_ROOT:-}}"
if [[ -z "$ndk" ]]; then
    for base in \
        "${ANDROID_HOME:-}/ndk" \
        "${ANDROID_SDK_ROOT:-}/ndk" \
        "$HOME/Library/Android/sdk/ndk" \
        "$HOME/Android/Sdk/ndk"; do
        [[ "$base" == "/ndk" ]] && continue
        if ndk="$(newest_ndk_in "$base")"; then
            break
        fi
        ndk=""
    done
fi
[[ -n "$ndk" && -d "$ndk" ]] || die "no se encontró el NDK; define ANDROID_NDK_HOME"

case "$(uname -s)" in
    Darwin) host_tag="darwin-x86_64" ;;   # también en Apple Silicon
    Linux) host_tag="linux-x86_64" ;;
    *) die "sistema anfitrión no soportado: $(uname -s)" ;;
esac
toolchain="$ndk/toolchains/llvm/prebuilt/$host_tag"
[[ -d "$toolchain/bin" ]] || die "toolchain del NDK no encontrada en $toolchain"
echo "NDK: $ndk (API $API_LEVEL)"

command -v cargo >/dev/null || die "falta cargo"
command -v rustup >/dev/null || die "falta rustup"

# --- ABI a compilar ----------------------------------------------------------
abis=("$@")
[[ ${#abis[@]} -gt 0 ]] || abis=(arm64-v8a armeabi-v7a x86_64)

installed_targets="$(rustup target list --installed)"

for abi in "${abis[@]}"; do
    case "$abi" in
        arm64-v8a) triple="aarch64-linux-android"; clang_triple="$triple" ;;
        armeabi-v7a) triple="armv7-linux-androideabi"; clang_triple="armv7a-linux-androideabi" ;;
        x86_64) triple="x86_64-linux-android"; clang_triple="$triple" ;;
        *) die "ABI no soportada: $abi (usa arm64-v8a, armeabi-v7a o x86_64)" ;;
    esac
    grep -qx "$triple" <<<"$installed_targets" \
        || die "falta el objetivo de Rust $triple: rustup target add $triple"

    clang="$toolchain/bin/${clang_triple}${API_LEVEL}-clang"
    [[ -x "$clang" ]] || die "no existe $clang"

    triple_env="$(tr '[:lower:]-' '[:upper:]_' <<<"$triple")"
    triple_cc="${triple//-/_}"

    echo "==> $abi ($triple)"
    # Enlazador y compilador C. DEFLATE usa la libz.so del sistema (libz-sys la
    # enlaza directamente en Android): la misma que java.util.zip del dispositivo.
    export "CARGO_TARGET_${triple_env}_LINKER=$clang"
    export "CARGO_TARGET_${triple_env}_RUSTFLAGS=-C link-arg=-Wl,-z,max-page-size=16384 -C link-arg=-Wl,-z,common-page-size=16384 -C link-arg=-Wl,--build-id=sha1"
    export "CC_${triple_cc}=$clang"
    export "AR_${triple_cc}=$toolchain/bin/llvm-ar"
    export "RANLIB_${triple_cc}=$toolchain/bin/llvm-ranlib"

    # opt-level 3 solo para unbound-mesh, que es la raíz del LTO: con el "s" del
    # espacio de trabajo ChaCha20-Poly1305 va 3,5 veces más lento (y Noise, el
    # doble que BouncyCastle); el .so crece unos 40 KB (rust/mesh/README.md).
    (cd "$rust_dir" && cargo build --release --locked -p unbound-mesh --features jni --lib \
        --config 'profile.release.package.unbound-mesh.opt-level=3' \
        --target "$triple" --target-dir "$target_dir")

    so="$target_dir/$triple/release/libunbound_mesh.so"
    [[ -f "$so" ]] || die "no se generó $so"

    mkdir -p "$staging/$abi"
    out="$staging/$abi/libunbound_mesh.so"
    "$toolchain/bin/llvm-strip" --strip-unneeded -o "$out" "$so"

    # Comprobaciones: símbolos JNI exportados, alineación de 16 KB y dependencias.
    readelf="$toolchain/bin/llvm-readelf"
    # Uno por cada método nativo de NativeMeshNode, NativeMessageLog, NativeServiceRules,
    # NativeBleLinks y NativeEgress: con uno de menos, Java cargaría la biblioteca y
    # fallaría al llamarlo.
    syms="$("$readelf" --dyn-syms --wide "$out")"
    exported=0
    for cls in NativeMeshNode NativeMessageLog NativeServiceRules NativeBleLinks NativeEgress; do
        have="$(grep -c "Java_com_neomambi_unbound_meshcore_${cls}_" <<<"$syms" || true)"
        want="$(grep -c ' native ' "$rust_dir/../apps/meshcore/src/main/java/com/neomambi/unbound/meshcore/$cls.java")"
        [[ "$have" -eq "$want" ]] || die "$abi: $have símbolos de $cls exportados; $cls.java declara $want"
        exported=$((exported + have))
    done
    if "$readelf" --program-headers --wide "$out" | awk '$1=="LOAD" && $NF!="0x4000" {bad=1} END {exit !bad}'; then
        die "$abi: algún segmento LOAD no está alineado a 16 KB"
    fi
    needed="$("$readelf" --dynamic --wide "$out" | sed -n 's/.*(NEEDED).*\[\(.*\)\]/\1/p' | sort | tr '\n' ' ')"
    for lib in $needed; do
        case "$lib" in
            libc.so|libm.so|libdl.so|libz.so|liblog.so) ;;
            *) die "$abi: dependencia inesperada $lib" ;;
        esac
    done
    size="$(wc -c <"$out" | tr -d ' ')"
    mkdir -p "$app_jni/$abi"
    cp "$out" "$app_jni/$abi/libunbound_mesh.so"
    echo "    $out → apps/mesh ($size octetos, $exported símbolos JNI, depende de: $needed)"
done
