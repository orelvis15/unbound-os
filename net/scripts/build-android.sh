#!/usr/bin/env bash
# Compila libunboundnet.so (Rust, release) y libunboundpt.so (Go: transportes
# conectables de Tor, net/pt) para arm64-v8a, armeabi-v7a y x86_64 y las copia
# en apps/tunnel/src/main/jniLibs/<abi>/.
#
# Uso:
#   bash net/scripts/build-android.sh            # todas las ABI
#   bash net/scripts/build-android.sh arm64-v8a  # solo una
#
# Sin Go (1.24+; descarga solo la versión de net/pt/go.mod) se omite
# libunboundpt.so: el túnel funciona igual, pero un puente obfs4 o webtunnel
# deja el modo Tor en BLOCKED pt-unavailable.
#
# NDK: ANDROID_NDK_HOME (o ANDROID_NDK_ROOT); si no está definido se usa el
# NDK más reciente bajo $ANDROID_HOME/ndk, $ANDROID_SDK_ROOT/ndk o
# $HOME/Library/Android/sdk/ndk (macOS) / $HOME/Android/Sdk/ndk (Linux).
set -euo pipefail

# 26 = Android 8.0, el mínimo de las apps (teléfonos antiguos, docs/DISPOSITIVOS.md).
API_LEVEL="${ANDROID_API_LEVEL:-26}"

script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
net_dir="$(cd "$script_dir/.." && pwd)"
repo_dir="$(cd "$net_dir/.." && pwd)"
jni_libs="$repo_dir/apps/tunnel/src/main/jniLibs"
core_natives="$(grep -c 'static native' "$repo_dir/apps/tunnel/src/main/java/com/neomambi/unbound/tunnel/core/NativeCore.java")"

die() { echo "error: $*" >&2; exit 1; }

# --- Localizar el NDK -------------------------------------------------------
newest_ndk_in() {
    local base="$1"
    [[ -d "$base" ]] || return 1
    # Orden de versiones; el último es el más reciente.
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
# armeabi-v7a: muchos teléfonos de 2 GB usan Android de 32 bits aunque el SoC sea de 64.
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
    # Enlazador y compilador C (ring, sqlite y zstd tienen partes en C).
    export "CARGO_TARGET_${triple_env}_LINKER=$clang"
    export "CARGO_TARGET_${triple_env}_RUSTFLAGS=-C link-arg=-Wl,-z,max-page-size=16384 -C link-arg=-Wl,-z,common-page-size=16384 -C link-arg=-Wl,--build-id=sha1"
    export "CC_${triple_cc}=$clang"
    export "CXX_${triple_cc}=${clang}++"
    export "AR_${triple_cc}=$toolchain/bin/llvm-ar"
    export "RANLIB_${triple_cc}=$toolchain/bin/llvm-ranlib"

    (cd "$net_dir" && cargo build --release --locked -p unbound-net --lib --target "$triple")

    so="$net_dir/target/$triple/release/libunboundnet.so"
    [[ -f "$so" ]] || die "no se generó $so"

    mkdir -p "$jni_libs/$abi"
    "$toolchain/bin/llvm-strip" --strip-unneeded -o "$jni_libs/$abi/libunboundnet.so" "$so"

    # Comprobaciones mínimas: símbolos JNI exportados y alineación de 16 KB.
    out="$jni_libs/$abi/libunboundnet.so"
    exported="$("$toolchain/bin/llvm-readelf" --dyn-syms --wide "$out" | grep -c 'Java_com_neomambi_unbound_tunnel_engine_NativeEngine_' || true)"
    [[ "$exported" -ge 8 ]] || die "$abi: solo $exported símbolos JNI exportados"
    # Lógica de control portada (NativeCore); las funciones de diagnóstico son
    # solo para las pruebas en el anfitrión y no deben llegar a la APK.
    syms="$("$toolchain/bin/llvm-readelf" --dyn-syms --wide "$out")"
    # Una por cada método nativo de NativeCore.java: con una de menos, Java
    # cargaría la biblioteca y fallaría al llamar a la que falta.
    core="$(grep -c 'Java_com_neomambi_unbound_tunnel_core_NativeCore_' <<<"$syms" || true)"
    [[ "$core" -eq "$core_natives" ]] \
        || die "$abi: $core símbolos NativeCore exportados; NativeCore.java declara $core_natives"
    if grep -q 'NativeDiagnostics_' <<<"$syms"; then
        die "$abi: la biblioteca incluye las funciones de diagnóstico"
    fi
    exported=$((exported + core))
    if "$toolchain/bin/llvm-readelf" --program-headers --wide "$out" | awk '$1=="LOAD" && $NF!="0x4000" {bad=1} END {exit !bad}'; then
        die "$abi: algún segmento LOAD no está alineado a 16 KB"
    fi
    size="$(wc -c <"$out" | tr -d ' ')"
    echo "    $out ($size octetos, $exported símbolos JNI)"

    # Transportes conectables (Go, c-shared). Mismo nivel de API y páginas de 16 KB.
    pt_out="$jni_libs/$abi/libunboundpt.so"
    if command -v go >/dev/null; then
        case "$abi" in
            arm64-v8a) goarch=arm64 ;;
            armeabi-v7a) goarch=arm ;;
            x86_64) goarch=amd64 ;;
        esac
        (cd "$net_dir/pt" && CGO_ENABLED=1 GOOS=android GOARCH="$goarch" GOARM=7 CC="$clang" \
            go build -buildmode=c-shared -trimpath -buildvcs=false \
            -ldflags="-s -w -buildid= -extldflags=-Wl,-z,max-page-size=16384" \
            -o "$pt_out" .)
        rm -f "${pt_out%.so}.h"
        pt_syms="$("$toolchain/bin/llvm-readelf" --dyn-syms --wide "$pt_out" | grep -cE ' UnboundPt(Start|Stop|Free)$' || true)"
        [[ "$pt_syms" -eq 3 ]] || die "$abi: libunboundpt.so exporta $pt_syms de 3 funciones"
        if "$toolchain/bin/llvm-readelf" --program-headers --wide "$pt_out" | awk '$1=="LOAD" && $NF!="0x4000" {bad=1} END {exit !bad}'; then
            die "$abi: libunboundpt.so no está alineada a 16 KB"
        fi
        echo "    $pt_out ($(wc -c <"$pt_out" | tr -d ' ') octetos)"
    else
        rm -f "$pt_out"
        echo "aviso: sin go; $abi queda sin transportes conectables (pt-unavailable)" >&2
    fi
done
