#!/usr/bin/env bash
# Qué variante de Unbound OS corresponde a un teléfono conectado por adb
# (docs/DISPOSITIVOS.md). Solo lee propiedades; no cambia nada.
#
#   bash scripts/device-tier.sh [serial]
set -euo pipefail

adb_() { if [[ -n "${1:-}" ]]; then adb -s "$serial" "${@:2}"; else adb "${@:2}"; fi; }
serial="${1:-}"
p() { adb_ "$serial" shell getprop "$1" 2>/dev/null | tr -d '\r'; }

adb_ "$serial" get-state >/dev/null 2>&1 || { echo "No hay teléfono accesible por adb" >&2; exit 2; }

model="$(p ro.product.model)"; maker="$(p ro.product.manufacturer)"
device="$(p ro.product.device)"; sdk="$(p ro.build.version.sdk)"; release="$(p ro.build.version.release)"
abis="$(p ro.product.cpu.abilist)"; treble="$(p ro.treble.enabled)"
vndk="$(p ro.vndk.version)"; vendor_sdk="$(p ro.vendor.build.version.sdk)"
dyn="$(p ro.boot.dynamic_partitions)"; lowram="$(p ro.config.low_ram)"
unlock="$(p ro.oem_unlock_supported)"
mem_kb="$(adb_ "$serial" shell cat /proc/meminfo 2>/dev/null | tr -d '\r' | awk '/^MemTotal:/ {print $2}')"
mem_gb="$(awk -v k="${mem_kb:-0}" 'BEGIN {printf "%.1f", k/1048576}')"
# ≤ 3 GiB, el mismo umbral que usa el túnel (DeviceProfile).
small=false
if [[ "$lowram" == true ]] || (( ${mem_kb:-0} > 0 && ${mem_kb:-0} <= 3145728 )); then small=true; fi

echo "Teléfono: $maker $model ($device), Android $release (API $sdk), RAM ${mem_gb} GiB"
echo "ABI: $abis | Treble: ${treble:-no} | VNDK: ${vndk:-—} | vendor API: ${vendor_sdk:-—} | particiones dinámicas: ${dyn:-no}"
echo

# Pixel que admite GrapheneOS 17-qpr2 (vendor/adevtool/config/device).
pixels=" oriole raven bluejay panther cheetah lynx felix tangorpro shiba husky akita tokay caiman komodo comet tegu frankel blazer mustang rango stallion cubs grizzly kodiak yogi "
if [[ "$maker" == Google && "$pixels" == *" $device "* ]]; then
  echo "Nivel 1: Unbound OS completo"
  echo "  lunch $device-cur-user, firmado con claves propias y cargador de arranque bloqueado de nuevo."
  exit 0
fi

(( ${sdk:-0} >= 26 )) || { echo "No compatible: Unbound necesita Android 8.0 (API 26) o posterior." ; exit 1; }

vendor_api="${vndk:-$vendor_sdk}"
[[ "$vendor_api" =~ ^[0-9]+$ ]] || vendor_api=0
if [[ "$treble" == true && "$dyn" == true ]] && (( vendor_api >= 31 )) && [[ "$unlock" != 0 ]]; then
  if [[ ",$abis," == *",arm64-v8a,"* ]]; then
    if [[ "$small" == true ]]; then product=unbound_gsi_arm64_lite; else product=unbound_gsi_arm64; fi
    echo "Nivel 2: imagen genérica (GSI) $product"
  elif [[ ",$abis," == *",armeabi-v7a,"* ]]; then
    product=unbound_gsi_arm_lite
    echo "Nivel 2 (EXPERIMENTAL): imagen genérica de 32 bits $product"
  else
    product=""
  fi
  if [[ -n "$product" ]]; then
    echo "  Requiere desbloquear el cargador de arranque (borra el teléfono); queda desbloqueado."
    [[ "$unlock" == 1 ]] || echo "  El teléfono no dice si se puede desbloquear: mirar \"Desbloqueo OEM\" en Opciones para desarrolladores."
    echo "  Si la GSI no arranca, usar el nivel 3 sobre el sistema de fábrica."
    exit 0
  fi
fi

echo "Nivel 3: apps de Unbound sobre el Android de fábrica"
reasons=()
[[ "$treble" == true ]] || reasons+=("sin Project Treble")
[[ "$dyn" == true ]] || reasons+=("sin particiones dinámicas")
(( vendor_api >= 31 )) || reasons+=("vendor anterior a Android 12")
[[ "$unlock" != 0 ]] || reasons+=("cargador de arranque no desbloqueable")
[[ ${#reasons[@]} -gt 0 ]] && echo "  No apto para GSI: $(IFS=,; echo "${reasons[*]}" | sed 's/,/, /g')."
if [[ "$small" == true ]]; then echo "  El túnel usará el perfil de poca memoria."; fi
if (( sdk < 29 )); then
  echo "  Android 8–9: aislamiento de circuitos por app mediante /proc/net (ver docs/DISPOSITIVOS.md)."
fi
