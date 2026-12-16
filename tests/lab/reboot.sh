# shellcheck shell=bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Para incluir con «source» en los ensayos; usa $serial.
# shellcheck disable=SC2154

# Reinicia el emulador y espera a que arranque. `adb reboot` vuelve antes de
# que el sistema se apague, y sys.boot_completed del que se va también es 1:
# se espera primero a que cambie el identificador de arranque del núcleo.
reboot_device() {
  local before after="" i
  before="$(adb -s "$serial" shell cat /proc/sys/kernel/random/boot_id | tr -d '\r')"
  [[ -n "$before" ]] || { echo "$serial no responde" >&2; return 1; }
  adb -s "$serial" reboot
  for ((i = 0; i < 180; i++)); do
    after="$(adb -s "$serial" shell cat /proc/sys/kernel/random/boot_id 2>/dev/null | tr -d '\r' || true)"
    [[ -n "$after" && "$after" != "$before" ]] && break
    sleep 1
  done
  [[ -n "$after" && "$after" != "$before" ]] || { echo "$serial no reinició" >&2; return 1; }
  for ((i = 0; i < 150; i++)); do
    [[ "$(adb -s "$serial" shell getprop sys.boot_completed 2>/dev/null | tr -d '\r' || true)" == 1 ]] && break
    sleep 2
  done
  ((i < 150)) || { echo "$serial no terminó de arrancar" >&2; return 1; }
  # A veces el emulador reinicia sin red: ni un paquete en toda la captura. El
  # túnel bloquea, que es lo correcto, pero el ensayo ya no prueba nada.
  for ((i = 0; i < 45; i++)); do
    active_networks | grep -vq '^VPN$' && return 0
    sleep 2
  done
  echo "$serial arrancó sin red: el ensayo no es concluyente, hay que repetirlo" >&2
  return 1
}

# Redes activas, una por línea (MOBILE, WIFI, VPN…).
# Formato de Android 10+: "ni{WIFI ..."; de Android 8–9: "ni{[type: WIFI[]".
# Según la versión, ni{ va justo tras "NetworkAgentInfo{" o tras network{} y handle{}.
active_networks() {
  { adb -s "$serial" shell dumpsys connectivity 2>/dev/null \
      | grep -E "^ *NetworkAgentInfo\{" \
      | grep -oE "ni\{(\[type: )?[A-Z]+" \
      | grep -oE "[A-Z]+$" | sort -u; } || true
}

# ¿Es una imagen de Unbound OS? Ahí las apps son del sistema, firmadas con la
# clave de plataforma: se ensayan las suyas, sin instalar las de laboratorio.
unbound_rom() { [[ -n "$(adb -s "$serial" shell getprop ro.unbound.version | tr -d '\r')" ]]; }

# Como reboot_device, dentro de una sesión: si no arranca bien, la cierra y sale
# con 2 (no concluyente; 1 es un ensayo fallido). Necesita $here.
reboot_session() {
  reboot_device && return
  bash "$here/session.sh" stop "$serial" >/dev/null 2>&1 || true
  exit 2
}
