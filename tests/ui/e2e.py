#!/usr/bin/env python3
"""Pruebas de extremo a extremo de UI-1 (Parte II §25) en el emulador.

Ejecuta el mismo guion sobre la referencia oficial (A, Jetpack Compose) y sobre
unbound-ui (B, Rust): tocar físicamente, activar con accesibilidad como
TalkBack, rotar, recomponer sin cambios sin dibujar, matar el proceso en
segundo plano y recuperar, y reiniciar. Falla si B no se comporta como A o si
alguna comprobación no se cumple; las diferencias de geometría se informan.

Uso:
    python3 tests/ui/e2e.py --serial emulator-5570 [--variants compose,rust] [--no-install]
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
from device import REPO, VARIANTS, Device, Variant  # noqa: E402
from semantics import compare, tagged  # noqa: E402


class Run:
    def __init__(self, dev: Device, v: Variant, density: float):
        self.dev, self.v, self.density = dev, v, density
        self.checks: list[tuple[str, bool, str]] = []
        self.snapshots: dict[str, dict] = {}

    def check(self, name: str, ok: bool, detail: str = "") -> None:
        self.checks.append((name, bool(ok), detail))
        mark = "ok   " if ok else "FALLA"
        print(f"  [{self.v.name}] {mark} {name} {detail}")

    def snap(self, step: str) -> dict:
        nodes = self.dev.dump()
        s = tagged(nodes, self.density)
        self.snapshots[step] = s
        return s

    def center(self, s: dict, tag: str) -> tuple[int, int]:
        x, y, w, h = s[tag]["box_dp"]
        return round((x + w / 2) * self.density), round((y + h / 2) * self.density)

    def frames(self) -> int:
        out = self.dev.sh(f"dumpsys gfxinfo {self.v.package}")
        m = re.search(r"Total frames rendered: (\d+)", out)
        return int(m.group(1)) if m else -1

    def logs(self, pattern: str) -> int:
        out = self.dev.adb("logcat", "-d", "-s", f"{self.v.log_tag}:D")
        return len(re.findall(pattern, out))


def wait_for(fn, timeout=8.0, step=0.3):
    end = time.time() + timeout
    last = None
    while time.time() < end:
        last = fn()
        if last:
            return last
        time.sleep(step)
    return last


def counter_script(r: Run) -> None:
    d, v = r.dev, r.v
    d.sh(f"pm clear {v.package}")
    d.rotate(0)
    d.sh(f"setprop log.tag.{v.log_tag} DEBUG")
    st = d.start(v)
    r.check("arranca", st.get("Status") == "ok", f"TotalTime={st.get('TotalTime')} ms")
    d.wait_idle(1.5)

    s = r.snap("inicio")
    r.check("título como encabezado", s.get("title", {}).get("heading") is True, str(s.get("title")))
    c = s.get("count", {})
    r.check("valor inicial anunciado", c.get("text") == "0" and c.get("desc") == "Valor: 0", str(c))
    r.check("valor como región activa", c.get("live") == 1)
    r.check("Sumar accionable", s.get("add", {}).get("actionClick") is True and s.get("add", {}).get("text") == "Sumar")
    r.check("Reiniciar deshabilitado en 0", s.get("reset", {}).get("enabled") is False and not s.get("reset", {}).get("actionClick"))
    r.check("tamaños no nulos", all(n["box_dp"][2] > 0 and n["box_dp"][3] > 0 for n in s.values()), str({k: n["box_dp"] for k, n in s.items()}))

    x, y = r.center(s, "add")
    for _ in range(3):
        d.tap(x, y)
        time.sleep(0.35)
    s = wait_for(lambda: (lambda t: t if t.get("count", {}).get("text") == "3" else None)(r.snap("tres toques")))
    r.check("tres toques físicos → 3", bool(s), str((s or r.snapshots["tres toques"]).get("count")))
    r.check("Reiniciar habilitado", bool(s) and s["reset"]["enabled"] and s["reset"]["actionClick"])

    r.check("ACTION_CLICK de accesibilidad", d.a11y_click("add"))
    s = wait_for(lambda: (lambda t: t if t.get("count", {}).get("text") == "4" else None)(r.snap("accesibilidad")))
    r.check("activación por accesibilidad → 4", bool(s))

    d.rotate(1)
    time.sleep(2.5)
    s = r.snap("horizontal")
    r.check("rotación conserva el valor", s.get("count", {}).get("text") == "4", str(s.get("count")))
    r.check("rotación: pantalla horizontal", s.get("title", {}).get("box_dp", [0, 0, 0, 0])[0] > 0)
    d.rotate(0)
    time.sleep(2.5)
    s = r.snap("vertical")
    r.check("vuelta a vertical conserva el valor", s.get("count", {}).get("text") == "4")

    # Recomposición sin cambios (§30): el latido sigue, no se dibuja nada.
    d.adb("logcat", "-c")
    time.sleep(1.0)
    f0 = r.frames()
    time.sleep(3.0)
    f1 = r.frames()
    beats = r.logs(r"latido|sin cambios")
    r.check("latido activo en reposo", beats >= 4, f"{beats} latidos en ~4 s")
    r.check("reposo sin fotogramas nuevos", f0 >= 0 and f1 == f0, f"{f0} → {f1}")

    # Suspender y recuperar: proceso muerto en segundo plano.
    d.sh("input keyevent KEYCODE_HOME")
    time.sleep(1.5)
    r.check("proceso muerto en segundo plano", d.kill_background(v.package))
    d.start(v)
    d.wait_idle(1.5)
    s = r.snap("recuperado")
    r.check("estado recuperado tras muerte del proceso", s.get("count", {}).get("text") == "4", str(s.get("count")))

    x, y = r.center(s, "reset")
    d.tap(x, y)
    s = wait_for(lambda: (lambda t: t if t.get("count", {}).get("text") == "0" else None)(r.snap("reiniciado")))
    r.check("Reiniciar → 0", bool(s))
    r.check("Reiniciar vuelve a deshabilitarse", bool(s) and s["reset"]["enabled"] is False)


SCRIPTS = {"counter": counter_script}


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--serial", default="emulator-5570")
    ap.add_argument("--app", default="counter", choices=sorted(SCRIPTS))
    ap.add_argument("--variants", default="compose,rust")
    ap.add_argument("--no-install", action="store_true")
    ap.add_argument("--out", type=Path, default=REPO / "tests/ui/results")
    a = ap.parse_args()

    dev = Device(a.serial)
    density = dev.density()
    driver = REPO / "tests/reference/uidriver/build/outputs/apk/debug/uidriver-debug.apk"
    if not a.no_install:
        dev.install(driver)
    runs: dict[str, Run] = {}
    for name in a.variants.split(","):
        v = VARIANTS[a.app][name]
        if not a.no_install:
            dev.install(v.apk)
        print(f"== {a.app} / {name} ({v.package})")
        r = Run(dev, v, density)
        try:
            SCRIPTS[a.app](r)
        except Exception as e:  # noqa: BLE001 - se informa como fallo de la variante
            r.check("guion completo", False, repr(e))
        runs[name] = r
    dev.rotate(0)

    failures = [(n, c) for n, r in runs.items() for c in r.checks if not c[1]]
    report = {
        "app": a.app,
        "serial": a.serial,
        "density": density,
        "when": dt.datetime.now().isoformat(timespec="seconds"),
        "checks": {n: [{"name": c[0], "ok": c[1], "detail": c[2]} for c in r.checks] for n, r in runs.items()},
        "snapshots": {n: r.snapshots for n, r in runs.items()},
    }
    if "compose" in runs and "rust" in runs:
        diffs = {}
        for step in runs["compose"].snapshots:
            if step in runs["rust"].snapshots:
                beh, geo = compare(runs["compose"].snapshots[step], runs["rust"].snapshots[step])
                diffs[step] = {"behaviour": beh, "geometry": geo}
                for b in beh:
                    failures.append(("A/B", (f"{step}: {b}", False, "")))
        report["ab"] = diffs
        print("== A/B")
        for step, dd in diffs.items():
            for b in dd["behaviour"]:
                print(f"  COMPORTAMIENTO {step}: {b}")
            for g in dd["geometry"]:
                print(f"  geometría {step}: {g}")
    a.out.mkdir(parents=True, exist_ok=True)
    path = a.out / f"e2e-{a.app}-{dt.datetime.now():%Y%m%d-%H%M%S}.json"
    path.write_text(json.dumps(report, ensure_ascii=False, indent=1))
    total = sum(len(r.checks) for r in runs.values())
    print(f"== {total - len([f for f in failures if f[0] != 'A/B'])}/{total} comprobaciones; "
          f"{len([f for f in failures if f[0] == 'A/B'])} diferencias A/B de comportamiento → {path}")
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
