#!/usr/bin/env python3
"""Cambia el modo del túnel desde la pantalla en Rust (APP-6), como una persona.

Abre `apps/ui-settings`, toca la opción del modo, confirma en el diálogo y
comprueba en el registro de auditoría del túnel (`UnboundControl`) que hubo
exactamente un `setMode`, pedido por esa app y aceptado. No vacía el registro
(el ensayo lo usa para los estados): cuenta las líneas nuevas.

En un teléfono recién instalado (la ROM) la app abre en la bienvenida: el modo
se elige ahí y «Continuar» lo aplica. No ofrece el bloqueo, que es como arranca.

Uso: python3 tests/lab/ui_mode.py <serie> <modo>   (0 bloqueo, 1 Tor, 2 VPN, 3 malla)
"""

from __future__ import annotations

import sys
import time
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(REPO / "tests/ui"))
from device import VARIANTS, Device  # noqa: E402
from e2e_mode import TAG_OF, Screen, poll, set_mode_lines, uid_of  # noqa: E402

DRIVER_APK = REPO / "tests/reference/uidriver/build/outputs/apk/debug/uidriver-debug.apk"


# Opciones de la bienvenida (e2e_setup.py).
WELCOME = {1: "setup-tor", 2: "setup-vpn", 3: "setup-local"}


def main() -> int:
    serial, mode = sys.argv[1], int(sys.argv[2])
    dev = Device(serial)
    rust = VARIANTS["status"]["rust"]
    for pkg, apk in ((rust.package, rust.apk), ("com.neomambi.unbound.uidriver", DRIVER_APK)):
        if dev.sh(f"pm path {pkg}", check=False).strip() == "":
            dev.install(apk)
    b = Screen(dev, "rust")
    tag = TAG_OF[mode]
    opened = b.open(fresh=True)
    welcome = not opened and "setup-continue" in b.sem()
    if welcome and mode == 0:
        print("ui: en la bienvenida, aún sin modo: bloqueado")
        dev.sh("input keyevent KEYCODE_HOME")
        return 0
    if not opened and not welcome:
        print("ui: la pantalla no muestra un estado verificado")
        return 1
    if not welcome and b.checked() == tag:
        print(f"ui: ya en {tag}")
        dev.sh("input keyevent KEYCODE_HOME")
        return 0
    before = len(set_mode_lines(dev))
    t0 = time.time()
    if welcome:
        dev.tap(*b.center(WELCOME[mode]))
        dev.tap(*b.center("setup-continue"))
    elif not b.pick(tag) or not b.press("confirm"):
        print("ui: el diálogo no se abrió o no se cerró")
        return 1
    new = poll(lambda: set_mode_lines(dev)[before:], 5) or []
    want = [(mode, uid_of(dev, rust.package), 0)]
    moved = poll(lambda: b.checked() == tag, 15)
    dev.sh("input keyevent KEYCODE_HOME")
    print(f"ui: {tag} confirmado{' en la bienvenida' if welcome else ''} en {time.time() - t0:.1f} s; setMode {new}; marcado {'sí' if moved else 'no'}")
    return 0 if new == want and moved else 1


if __name__ == "__main__":
    sys.exit(main())
