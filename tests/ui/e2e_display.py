#!/usr/bin/env python3
"""R-07 en el emulador: escala de fuente y escritura de derecha a izquierda.

Para cada configuración (escala de fuente del sistema y, por app, un idioma
RTL con `cmd locale set-app-locales`), abre la referencia en Compose (A) y la
versión en Rust (B) de cada pantalla y compara lo que percibe una persona:

- comportamiento (texto, descripción, habilitado, encabezado, región viva,
  acción de clic): debe ser igual (falla si no);
- los controles esenciales quedan dentro de la pantalla y se pueden activar;
- geometría: se informa la mayor diferencia en dp; con más de 2 dp se lista.

Deja el sistema como estaba (escala 1,0, sin idioma por app).

Uso: python3 tests/ui/e2e_display.py --serial emulator-5570 [--apps counter,status]
"""

from __future__ import annotations

import argparse
import datetime as dt
import json
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from device import REPO, VARIANTS, Device  # noqa: E402
from semantics import compare, tagged  # noqa: E402

CONFIGS = [
    ("1.0", None),
    ("1.3", None),
    ("2.0", None),
    ("1.0", "ar-EG"),
    ("1.5", "ar-EG"),
]
# Controles que deben poder activarse en cada pantalla. En APP-2, las opciones
# no elegidas: la elegida no se ofrece para pulsar (como en Compose).
ESSENTIAL = {"counter": ["add", "reset"], "status": [], "appearance": ["theme-light", "theme-dark"]}
# Nodos que deben verse enteros.
VISIBLE = {"counter": ["title", "count", "add", "reset"], "status": ["app", "state", "cause"],
           "appearance": ["title", "theme-system"]}
# Apps con preferencias guardadas: se borran para que manden el sistema y el
# idioma de la app (en árabe, APP-2 arranca en árabe y de derecha a izquierda).
FRESH = {"appearance"}


def screen_dp(dev: Device) -> tuple[float, float]:
    out = dev.sh("wm size")
    w, h = map(int, out.strip().split()[-1].split("x"))
    d = dev.density()
    rot = dev.sh("settings get system user_rotation").strip()
    if rot in ("1", "3"):
        w, h = h, w
    return w / d, h / d


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--serial", default="emulator-5570")
    ap.add_argument("--apps", default="counter,status,appearance")
    ap.add_argument("--no-install", action="store_true")
    a = ap.parse_args()
    dev = Device(a.serial)
    if not a.no_install:
        # Las APK que se miden, no las que hubiera en el emulador.
        for app in a.apps.split(","):
            for v in VARIANTS[app].values():
                dev.install(v.apk)
    dev.rotate(0)
    sw, sh = screen_dp(dev)
    results: list[dict] = []
    failures = 0
    try:
        for scale, locale in CONFIGS:
            dev.sh(f"settings put system font_scale {scale}")
            for app in a.apps.split(","):
                vs = {n: VARIANTS[app][n] for n in ("compose", "rust")}
                for v in vs.values():
                    if app in FRESH:
                        dev.sh(f"pm clear {v.package}")
                    dev.sh(f"cmd locale set-app-locales {v.package} --locales {locale or ''}", check=False)
                    dev.sh(f"am force-stop {v.package}")
                snaps = {}
                for name, v in vs.items():
                    dev.start(v)
                    time.sleep(2.5)
                    snaps[name] = tagged(dev.dump(), dev.density())
                behaviour, geometry = compare(snaps["compose"], snaps["rust"])
                problems = list(behaviour)
                for name, s in snaps.items():
                    for tag in VISIBLE[app]:
                        if tag not in s:
                            problems.append(f"{name}: falta {tag}")
                            continue
                        x, y, w, h = s[tag]["box_dp"]
                        if x < -0.5 or y < -0.5 or x + w > sw + 0.5 or y + h > sh + 0.5 or w <= 0 or h <= 0:
                            problems.append(f"{name}: {tag} fuera de pantalla {s[tag]['box_dp']}")
                    for tag in ESSENTIAL[app]:
                        if tag in s and not s[tag]["actionClick"] and s[tag]["enabled"]:
                            problems.append(f"{name}: {tag} sin acción de clic")
                deltas = [
                    max(abs(p - q) for p, q in zip(snaps["compose"][t]["box_dp"], snaps["rust"][t]["box_dp"]))
                    for t in snaps["compose"]
                    if t in snaps["rust"]
                ]
                max_delta = round(max(deltas), 1) if deltas else None
                label = f"escala {scale}" + (f", {locale}" if locale else "")
                ok = not problems
                failures += 0 if ok else 1
                print(f"   {'ok   ' if ok else 'FALLA'} {app} {label}: máx. Δ geometría {max_delta} dp"
                      + ("" if ok else " — " + "; ".join(problems)))
                for g in geometry:
                    print(f"      geometría {g}")
                results.append({"app": app, "font_scale": float(scale), "locale": locale, "ok": ok,
                                "problems": problems, "max_delta_dp": max_delta, "geometry": geometry,
                                "snapshots": snaps})
    finally:
        dev.sh("settings put system font_scale 1.0")
        for app in a.apps.split(","):
            for v in VARIANTS[app].values():
                dev.sh(f"cmd locale set-app-locales {v.package} --locales ''", check=False)
    out = REPO / "tests/ui/results"
    out.mkdir(parents=True, exist_ok=True)
    path = out / f"e2e-display-{dt.datetime.now():%Y%m%d-%H%M%S}.json"
    path.write_text(json.dumps({"serial": a.serial, "screen_dp": [sw, sh], "results": results},
                               ensure_ascii=False, indent=1))
    print(f"== {len(results) - failures}/{len(results)} configuraciones sin diferencias → {path}")
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
