#!/usr/bin/env bash
# Compila las apps de unbound-ui (rust/apps/<app>, cdylib) para Android y
# copia libunbound_app_<app>.so en apps/ui-<app>/src/main/jniLibs/<abi>/ (o en
# apps/<app>/ si la app no tiene módulo ui-<app> propio).
#
# Uso:
#   bash rust/scripts/build-ui-apps.sh counter                 # todas las ABI
#   bash rust/scripts/build-ui-apps.sh counter x86_64 arm64-v8a
#
# NDK: ANDROID_NDK_HOME (o ANDROID_NDK_ROOT); si no, el más reciente bajo
# $ANDROID_HOME/ndk o $HOME/Library/Android/sdk/ndk.
set -euo pipefail

API_LEVEL="${ANDROID_API_LEVEL:-26}"
script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
rust_dir="$(cd "$script_dir/.." && pwd)"
repo_dir="$(cd "$rust_dir/.." && pwd)"

die() { echo "error: $*" >&2; exit 1; }

app="${1:-}"
[[ -n "$app" ]] || die "uso: $0 <app> [abi…]"
shift
[[ -f "$rust_dir/apps/$app/Cargo.toml" ]] || die "no existe rust/apps/$app"
crate="unbound-app-$app"
lib="libunbound_app_${app//-/_}.so"
# Una app que comparte proceso con su servicio (la malla) vive en apps/<app>.
if [[ -d "$repo_dir/apps/ui-$app" ]]; then
    jni_libs="$repo_dir/apps/ui-$app/src/main/jniLibs"
elif [[ -d "$repo_dir/apps/$app" ]]; then
    jni_libs="$repo_dir/apps/$app/src/main/jniLibs"
else
    die "no existe apps/ui-$app ni apps/$app"
fi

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
    for base in "${ANDROID_HOME:-}/ndk" "${ANDROID_SDK_ROOT:-}/ndk" "$HOME/Library/Android/sdk/ndk" "$HOME/Android/Sdk/ndk"; do
        [[ "$base" == "/ndk" ]] && continue
        ndk="$(newest_ndk_in "$base")" && break
        ndk=""
    done
fi
[[ -n "$ndk" && -d "$ndk" ]] || die "no se encontró el NDK; define ANDROID_NDK_HOME"
case "$(uname -s)" in
    Darwin) host_tag="darwin-x86_64" ;;
    Linux) host_tag="linux-x86_64" ;;
    *) die "sistema anfitrión no soportado: $(uname -s)" ;;
esac
toolchain="$ndk/toolchains/llvm/prebuilt/$host_tag"
[[ -d "$toolchain/bin" ]] || die "toolchain del NDK no encontrada en $toolchain"

abis=("$@")
[[ ${#abis[@]} -gt 0 ]] || abis=(arm64-v8a armeabi-v7a x86_64)
installed_targets="$(rustup target list --installed)"

for abi in "${abis[@]}"; do
    case "$abi" in
        arm64-v8a) triple="aarch64-linux-android"; clang_triple="$triple" ;;
        armeabi-v7a) triple="armv7-linux-androideabi"; clang_triple="armv7a-linux-androideabi" ;;
        x86_64) triple="x86_64-linux-android"; clang_triple="$triple" ;;
        *) die "ABI no soportada: $abi" ;;
    esac
    grep -qx "$triple" <<<"$installed_targets" || die "falta el objetivo $triple: rustup target add $triple"
    clang="$toolchain/bin/${clang_triple}${API_LEVEL}-clang"
    [[ -x "$clang" ]] || die "no existe $clang"
    triple_env="$(tr '[:lower:]-' '[:upper:]_' <<<"$triple")"
    export "CARGO_TARGET_${triple_env}_LINKER=$clang"
    export "CARGO_TARGET_${triple_env}_RUSTFLAGS=-C link-arg=-Wl,-z,max-page-size=16384 -C link-arg=-Wl,-z,common-page-size=16384 -C link-arg=-Wl,--build-id=sha1"

    echo "==> $app $abi ($triple)"
    (cd "$rust_dir" && cargo build --release --locked -p "$crate" --lib --target "$triple")
    so="$rust_dir/target/$triple/release/$lib"
    [[ -f "$so" ]] || die "no se generó $so"
    mkdir -p "$jni_libs/$abi"
    out="$jni_libs/$abi/$lib"
    "$toolchain/bin/llvm-strip" --strip-unneeded -o "$out" "$so"

    exported="$("$toolchain/bin/llvm-readelf" --dyn-syms --wide "$out" | grep -c 'Java_com_neomambi_unbound_ui_NativeUi_' || true)"
    [[ "$exported" -eq 13 ]] || die "$abi: $exported de 13 símbolos JNI exportados"
    if "$toolchain/bin/llvm-readelf" --program-headers --wide "$out" | awk '$1=="LOAD" && $NF!="0x4000" {bad=1} END {exit !bad}'; then
        die "$abi: algún segmento LOAD no está alineado a 16 KB"
    fi
    echo "    $out ($(wc -c <"$out" | tr -d ' ') octetos, $exported símbolos JNI)"
done
