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
    # Formato de Android 10+: "ni{WIFI ..."; de Android 8–9: "ni{[type: WIFI[]".
    # Según la versión, ni{ va justo tras "NetworkAgentInfo{" o tras network{} y handle{}.
    # sys.boot_completed llega antes que las redes: se espera hasta 60 s.
    for _ in {1..30}; do
      { adb -s "$serial" shell dumpsys connectivity 2>/dev/null \
          | grep -E "^ *NetworkAgentInfo\{" \
          | grep -oE "ni\{(\[type: )?[A-Z]+" \
          | grep -oE "[A-Z]+$" | sort -u | paste -sd, - > "$dir/networks"; } || true
      [[ -s "$dir/networks" ]] && break
      sleep 2
    done
    [[ -s "$dir/networks" ]] || { echo "No se pudieron leer las redes activas" >&2; exit 1; }
    # Imágenes Android ≤ 9 con qemu.wifi: el Wi-Fi (wlan0) y la radio (radio0)
    # terminan en el espacio de red "router" del propio invitado, cuya única
    # salida es eth0, la virtio-net que -tcpdump captura. Se exige exactamente
    # eso aunque el Wi-Fi aún no se haya conectado (en Android 8 se conecta
    # unos segundos después del arranque). El control negativo en Android 8
    # lo confirmó (docs/LABORATORIO.md).
    sdk="$(adb -s "$serial" shell getprop ro.build.version.sdk | tr -d '\r')"
    if [[ "$sdk" -le 28 ]] && grep -q "qemu.wifi=1" "$dir/emulator.log"; then
      adb -s "$serial" root >/dev/null 2>&1; sleep 3
      adb -s "$serial" wait-for-device
      ext="$(adb -s "$serial" shell ip netns exec router ip -o -4 addr 2>/dev/null | tr -d '\r' \
        | awk '$4 !~ /^(127|192\.168)\./ {print $2}' | sort -u | paste -sd, -)"
      if [[ "$ext" != eth0 ]]; then
        echo "Wi-Fi en el invitado sin salida única por eth0 (sdk $sdk, salida: ${ext:-ninguna})" >&2
        exit 1
      fi
      echo "wifi=en-invitado (router → eth0, sdk $sdk)" >> "$dir/networks"
    elif grep -q WIFI "$dir/networks"; then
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
