# shellcheck shell=bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Ensayos por fases en una sesión capturada: marcas de tiempo que después lee
# phases.py. Se incluye tras definir `a` (adb), `serial`, `here`, `dir`, `T` y
# `PIN`; incluye reboot.sh.
# shellcheck disable=SC2154 source=tests/lab/reboot.sh
source "$here/reboot.sh"

now() { python3 -I -c 'import time; print(f"{time.time():.3f}")'; }
timeline() { echo "$(now) $*" | tee -a "$dir/linea.log"; }
# El reloj de la captura va hasta un segundo por detrás del anfitrión: sin la
# pausa, lo primero que hace cada fase quedaría fuera de ella.
phase_start() { timeline "inicio $1"; sleep 2; }
# Guarda el registro del túnel de la fase.
phase_end() { a logcat -d -s UnboundTunnel UnboundBoot UnboundControl UnboundLab > "$dir/fase-$1.log" 2>&1 || true; timeline "fin $1"; }
# Cuándo arrancó el kernel. Hasta entonces el teléfono seguía desbloqueado y lo
# que salía era del arranque anterior.
mark_boot() {
  local up; up="$(a shell cat /proc/uptime | tr -d '\r' | cut -d' ' -f1)"
  python3 -I -c 'import sys, time; print(f"{time.time() - float(sys.argv[1]):.3f} arranque {sys.argv[2]}")' "$up" "$1" | tee -a "$dir/linea.log"
}
user_state() { a shell am get-started-user-state 0 | tr -d '\r'; }
lab() { a shell "am start -n $T/.LabControlActivity $*" >/dev/null; }
ready() {  # $1 = segundos como mucho; sigue igual si no llega: lo dirá el análisis
  for ((i = 0; i < $1; i += 2)); do
    a logcat -d -s UnboundTunnel | grep -q READY_TOR && return 0
    sleep 2
  done
}
abort() {
  timeline "ABORTADO: $1"
  a shell locksettings clear --old "$PIN" >/dev/null 2>&1 || true
  bash "$here/session.sh" stop "$serial" >/dev/null 2>&1 || true
  exit 2  # no concluyente; 1 es un ensayo fallido
}
reboot_locked() {  # reinicia y comprueba que el usuario sigue sin desbloquear
  reboot_device || abort "el emulador no reinició bien"
  [[ "$(user_state)" == RUNNING_LOCKED ]] || abort "el usuario no está bloqueado: $(user_state)"
  mark_boot "$1"
}
unlock() {
  a shell locksettings verify --old "$PIN" >/dev/null
  for _ in {1..30}; do [[ "$(user_state)" == RUNNING_UNLOCKED ]] && break; sleep 1; done
  [[ "$(user_state)" == RUNNING_UNLOCKED ]] || abort "el usuario no se desbloqueó: $(user_state)"
}
