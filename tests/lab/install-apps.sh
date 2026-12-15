#!/usr/bin/env bash
# Instala las APK de laboratorio de Unbound en un emulador de fábrica y
# provisiona el túnel como propietario del dispositivo, lo que impone
# "VPN siempre activa" + "bloquear conexiones sin VPN", prohíbe configurar
# otras VPN y el tethering (§2, §5.1).
#
#   bash tests/lab/install-apps.sh emulator-5560
#
# Requisitos: AVD nuevo sin cuentas (dpm lo exige) y APK compiladas con
#   (cd apps && ./gradlew assembleDebug)
set -euo pipefail
serial="${1:?Uso: install-apps.sh <serial>}"
repo="$(cd "$(dirname "$0")/../.." && pwd)"
apps="$repo/apps"
adb_() { adb -s "$serial" "$@"; }
for m in tunnel ui-settings probe mesh; do
  apk="$apps/$m/build/outputs/apk/debug/$m-debug.apk"
  if [[ -f "$apk" ]]; then
    adb_ install -r -g "$apk" >/dev/null && echo "instalada $m"
  else
    echo "sin APK para $m (compilar con ./gradlew :$m:assembleDebug)"
  fi
done
# Propietario del dispositivo: tras el arranque el sistema puede tardar en
# aceptar dpm ("already some accounts"), así que se reintenta.
for _ in {1..10}; do
  # dumpsys en vez de "dpm list-owners", que no existe en Android 8–9.
  if adb_ shell dumpsys device_policy 2>/dev/null | grep -A3 -i "device owner" \
      | grep -q "com.neomambi.unbound.tunnel"; then
    echo "el túnel es propietario del dispositivo"
    break
  fi
  adb_ shell dpm set-device-owner com.neomambi.unbound.tunnel/.AdminReceiver >/dev/null 2>&1 || true
  sleep 5
done
# VPN permanente con bloqueo, igual que el parche de frameworks/base en la ROM:
# se escribe el ajuste y se reinicia para que Vpn.java lo cargue al arrancar
# el usuario (NET-01). El sistema arranca TunnelService por sí mismo.
adb_ shell settings put secure always_on_vpn_app com.neomambi.unbound.tunnel
adb_ shell settings put secure always_on_vpn_lockdown 1
# `adb reboot` vuelve antes de que el sistema se apague: se espera a un
# arranque nuevo (otro boot_id), no al sys.boot_completed del anterior.
boot_id() { adb_ shell cat /proc/sys/kernel/random/boot_id 2>/dev/null | tr -d '\r' || true; }
old_boot="$(boot_id)"
adb_ reboot
for _ in {1..120}; do
  new_boot="$(boot_id)"
  [[ -n "$new_boot" && "$new_boot" != "$old_boot" ]] && break
  sleep 2
done
adb_ wait-for-device
for _ in {1..90}; do
  [[ "$(adb_ shell getprop sys.boot_completed 2>/dev/null | tr -d '\r')" == 1 ]] && break
  sleep 2
done
for _ in {1..30}; do
  if adb_ shell dumpsys activity services com.neomambi.unbound.tunnel 2>/dev/null | grep -q TunnelService; then
    echo "TunnelService activo"
    break
  fi
  sleep 2
done
adb_ shell ip addr show tun0 2>/dev/null | grep -E "inet6? " | sed 's/^ */tun0: /' || echo "sin tun0"
