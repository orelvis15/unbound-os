#!/usr/bin/env python3
"""Batería y reenvío para otros, con las reglas del servicio de malla en Rust.

`MeshService` recibe `ACTION_BATTERY_CHANGED`; las reglas del servicio (en
Rust desde el 2026-12-15, `rust/mesh/src/service.rs`) sacan el porcentaje y
si el teléfono carga, y el nodo suspende el reenvío para otros por debajo del
20 % salvo cargando (o con la batería llena). `dumpsys battery` simula los
avisos del sistema y la orden `queue` del adaptador de laboratorio dice si el
nodo reenvía (`relaying`).

Uso: python3 tests/ui/e2e_mesh_battery.py [--serial emulator-5570]

Requiere la app de la malla debug instalada (tests/ui/install.sh).
"""

from __future__ import annotations

import argparse
import datetime as dt
import json
import re
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from device import REPO, Device  # noqa: E402
from e2e_mode import Checks  # noqa: E402
from e2e_upgrade import MESH, lab  # noqa: E402

# BatteryManager.BATTERY_STATUS_*: 2 cargando, 3 descargando, 4 sin cargar, 5 llena.
CASES = [
    # (nivel, estado, reenvía)
    (80, 3, True),
    (5, 3, False),
    (20, 3, True),  # el umbral se incluye
    (19, 3, False),
    (5, 2, True),  # cargando
    (5, 5, True),  # llena
    (5, 4, False),  # enchufado pero sin cargar
    (1, 3, False),  # no 0: sin cargar, Android apaga el teléfono
    (100, 3, True),
]


def relaying(dev: Device) -> bool | None:
    line = next((x for x in lab(dev, "--es cmd queue") if x.startswith("queue ")), None)
    if line is None:
        return None
    try:
        return bool(json.loads(line[len("queue "):]).get("relaying"))
    except ValueError:
        return None


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--serial", default="emulator-5570")
    a = ap.parse_args()
    dev = Device(a.serial)
    c = Checks()
    report: dict = {"cases": []}

    # El servicio se arranca de nuevo para leer qué reglas usa.
    dev.sh(f"am force-stop {MESH}")
    dev.adb("logcat", "-c")
    lab(dev, "--es cmd relay --ez on true")
    log = dev.adb("logcat", "-d", "-s", "UnboundMesh:I")
    m = re.search(r"reglas del servicio (\w+)", log)
    c.check("la malla usa las reglas del servicio en Rust", bool(m) and m.group(1) == "rust",
            m.group(0) if m else "sin registro")
    try:
        dev.sh("dumpsys battery unplug")
        for level, status, want in CASES:
            dev.sh(f"dumpsys battery set status {status}")
            dev.sh(f"dumpsys battery set level {level}")
            got = None
            end = time.time() + 10
            while time.time() < end:
                got = relaying(dev)
                if got == want:
                    break
                time.sleep(0.5)
            report["cases"].append({"level": level, "status": status, "want": want, "got": got})
            c.check(f"batería {level} %, estado {status}: {'reenvía' if want else 'no reenvía'}", got == want,
                    str(got))
    finally:
        dev.sh("dumpsys battery reset")
        lab(dev, "--es cmd relay --ez on false")
    c.check("tras restablecer la batería del emulador, reenvío desactivado", relaying(dev) is False)

    failed = [r for r in c.results if not r["ok"]]
    out = REPO / "tests/ui/results"
    out.mkdir(parents=True, exist_ok=True)
    path = out / f"e2e-mesh-battery-{dt.datetime.now():%Y%m%d-%H%M%S}.json"
    path.write_text(json.dumps({"checks": c.results, **report}, ensure_ascii=False, indent=2))
    print(f"== {len(c.results) - len(failed)}/{len(c.results)} comprobaciones → {path}")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
