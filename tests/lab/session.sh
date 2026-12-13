#!/usr/bin/env bash
# Sesión de ensayo con captura completa del enlace exterior (§11, §13).
#
#   bash tests/lab/session.sh start UnboundLab35_0 5560   # arranque en frío con -tcpdump
#   bash tests/lab/run-probe.sh emulator-5560 NET-01      # uno o más ensayos
#   bash tests/lab/session.sh stop emulator-5560 [opciones de leakcheck]
#
# La captura cubre desde el arranque en frío (NET-01), y solo es fiable tras
# cerrar el emulador: la especificación exige cerrar antes de analizar. Al
# cerrar se analiza con todas las etiquetas de la sesión.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
: "${ANDROID_HOME:?Define ANDROID_HOME}"
export PATH="$ANDROID_HOME/platform-tools:$ANDROID_HOME/emulator:$PATH"
sessions="$here/out/sessions"
cmd="${1:?start|stop}"
case "$cmd" in
  start)
    avd="${2:?Falta el AVD}"; port="${3:?Falta el puerto}"
    serial="emulator-$port"
    if adb devices | grep -q "^$serial[[:space:]]"; then
      echo "Puerto ocupado por $serial" >&2; exit 1
    fi
    dir="$sessions/$serial"
    rm -rf "$dir" && mkdir -p "$dir"
    echo "$avd" > "$dir/avd"
    date -u +%Y-%m-%dT%H:%M:%SZ > "$dir/started"
    emulator -avd "$avd" -port "$port" -no-snapshot -no-window -feature -WiFiPacketStream -feature -VirtioWifi \
      -tcpdump "$dir/exterior.pcap" > "$dir/emulator.log" 2>&1 &
    echo $! > "$dir/pid"
    for _ in {1..150}; do
      kill -0 "$(cat "$dir/pid")" 2>/dev/null || { tail "$dir/emulator.log"; exit 1; }
      [[ "$(adb -s "$serial" shell getprop sys.boot_completed 2>/dev/null | tr -d '\r')" == 1 ]] && break
      sleep 2
    done
    # El Wi-Fi del emulador (virtio-wifi, y por defecto netsim) sale por un
    # camino que -tcpdump no ve: con Wi-Fi la captura sería parcial y un PASS
    # no valdría nada (lo demostró el control negativo: la consulta DNS directa
    # a 8.8.8.8 por Wi-Fi no aparecía). Se arranca sin Wi-Fi
    # (-feature -WiFiPacketStream -feature -VirtioWifi) y se comprueba que la
    # única red es la móvil (eth0), que sí se captura entera.
    if grep -q "initialized netsim WiFi" "$dir/emulator.log"; then
      echo "El Wi-Fi sale por netsim: la captura no sería completa" >&2
      exit 1
    fi
    adb -s "$serial" shell dumpsys connectivity 2>/dev/null \
      | grep -oE "^ *NetworkAgentInfo\{.*ni\{[A-Z]+" | grep -oE "[A-Z]+$" | sort -u \
      | paste -sd, - > "$dir/networks"
    if grep -q WIFI "$dir/networks"; then
      echo "Hay una red Wi-Fi fuera de la captura: $(cat "$dir/networks")" >&2
      exit 1
    fi
    adb -s "$serial" shell getprop ro.build.fingerprint > "$dir/fingerprint"
    echo "sesión abierta en $serial ($avd), captura $dir/exterior.pcap"
    ;;
  stop)
    serial="${2:?Falta el serial}"; shift 2
    dir="$sessions/$serial"
    [[ -f "$dir/pid" ]] || { echo "Sin sesión para $serial" >&2; exit 2; }
    name="$(adb -s "$serial" emu avd name 2>/dev/null | head -1 | tr -d '\r')"
    [[ "$name" == "$(cat "$dir/avd")" ]] || { echo "El emulador no coincide: $name" >&2; exit 2; }
    adb -s "$serial" emu kill >/dev/null
    pid="$(cat "$dir/pid")"
    for _ in {1..30}; do kill -0 "$pid" 2>/dev/null || break; sleep 1; done
    labels=()
    if [[ -f "$dir/labels" ]]; then
      while read -r l; do labels+=(--label "$l"); done < "$dir/labels"
    fi
    if [[ ${#labels[@]} -eq 0 ]]; then
      echo "Sesión sin ensayos de sonda: nada que analizar" >&2; exit 2
    fi
    set +e
    python3 -I "$here/leakcheck.py" "$dir/exterior.pcap" "${labels[@]}" --probe-host 10.0.2.2 \
      --case "$(cat "$dir/cases" 2>/dev/null | paste -sd+ -)" --json "$dir/evidencia.json" "$@"
    ;;
  *) echo "Uso: session.sh start|stop ..." >&2; exit 2 ;;
esac
