#!/usr/bin/env python3
"""E2E de APP-1 (estado de Unbound en solo lectura) en el emulador.

Compara la pantalla en Rust (B) con la pantalla Java actual (A) leyendo el
mismo servicio de túnel real, y comprueba la regla decisiva de §25: el
indicador nunca muestra protección tras perder el servicio.

1. Paridad: estado, causa, contadores, aislamiento, aviso y modo de B iguales
   a los de A, campo a campo, para el mismo estado del túnel.
2. Semántica: el indicador es región viva (polite) y el título, encabezado.
3. Muerte del servicio (SIGKILL al proceso del túnel): B registra la pérdida
   de la vinculación y vuelve a mostrar el estado verificado solo con una
   vinculación nueva (época mayor).
4. Servicio inhabilitado (`pm disable-user`): B pasa a «Sin verificar» y se
   queda ahí; no reaparece «Protegido» ni cifras.
5. Rotación y muerte del proceso de B: nada verificado se guarda; tras volver,
   B muestra de nuevo el estado leído del servicio.

Uso: python3 tests/ui/e2e_status.py --serial emulator-5570
Requiere instalados el túnel (apps/tunnel), A (apps/settings) y B (apps/ui-settings).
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
from device import REPO, VARIANTS, Device  # noqa: E402
from semantics import tagged  # noqa: E402

TUNNEL = "com.neomambi.unbound.tunnel"
UNVERIFIED = "Sin verificar"
TUNNEL_MISSING = "El servicio de túnel no está disponible."
JAVA_IDS = {
    "state": "status_label",
    "cause": "status_cause",
    "counters": "status_counters",
    "isolation": "status_isolation",
    "warning": "status_warning",
}
FIELDS = ("state", "cause", "counters", "isolation", "warning", "mode")


class Checks:
    def __init__(self) -> None:
        self.results: list[dict] = []

    def check(self, name: str, ok: bool, detail: str = "") -> bool:
        self.results.append({"check": name, "ok": bool(ok), "detail": detail})
        print(f"   {'ok   ' if ok else 'FALLA'} {name}" + (f" — {detail}" if detail and not ok else ""))
        return ok


def java_view(nodes: list[dict]) -> dict[str, str | None]:
    pkg = VARIANTS["status"]["java"].package
    by = {n["res"]: n for n in nodes if n.get("res")}
    out: dict[str, str | None] = {}
    for key, rid in JAVA_IDS.items():
        n = by.get(f"{pkg}:id/{rid}")
        out[key] = (n.get("text") or None) if n else None
    out["mode"] = next(
        (n.get("text") for r, n in by.items() if r.startswith(f"{pkg}:id/mode_") and n.get("checked")), None
    )
    return out


def rust_view(dev: Device) -> tuple[dict[str, str | None], dict]:
    s = tagged(dev.dump(), dev.density())
    return {k: (s[k]["text"] if k in s else None) for k in FIELDS}, s


def wait_rust(dev: Device, pred, timeout: float) -> tuple[bool, dict, float]:
    t0 = time.time()
    view: dict = {}
    while time.time() - t0 < timeout:
        view, _ = rust_view(dev)
        if pred(view):
            return True, view, time.time() - t0
        time.sleep(0.3)
    return False, view, time.time() - t0


def epochs(dev: Device) -> list[tuple[int, str]]:
    out = dev.adb("logcat", "-d", "-s", "UnboundStatus:I")
    return [(int(m.group(1)), m.group(2)) for m in re.finditer(r"vinculación (\d+) (conectada|perdida)", out)]


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--serial", default="emulator-5570")
    a = ap.parse_args()
    dev = Device(a.serial)
    java, rust = VARIANTS["status"]["java"], VARIANTS["status"]["rust"]
    c = Checks()

    for pkg in (TUNNEL, java.package, rust.package):
        if dev.sh(f"pm path {pkg}", check=False).strip() == "":
            print(f"falta {pkg}")
            return 2
    dev.sh(f"pm enable {TUNNEL}", check=False)
    # La pantalla Java abre el asistente la primera vez: se marca como hecho.
    dev.sh(
        f"run-as {java.package} sh -c 'mkdir -p shared_prefs && printf "
        "\"<?xml version=\\\"1.0\\\" encoding=\\\"utf-8\\\" standalone=\\\"yes\\\" ?>"
        "<map><boolean name=\\\"setup_done\\\" value=\\\"true\\\" /></map>\" > shared_prefs/ui.xml'",
        check=False,
    )
    dev.rotate(0)

    print("== 1. paridad con la pantalla Java")
    dev.sh(f"am force-stop {java.package}")
    dev.start(java)
    time.sleep(2.5)
    a_view = java_view(dev.dump())
    dev.sh(f"am force-stop {rust.package}")
    dev.adb("logcat", "-c")
    dev.start(rust)
    ok, b_view, _ = wait_rust(dev, lambda v: v["state"] not in (None, UNVERIFIED), 8)
    c.check("B recibe una instantánea del túnel", ok, json.dumps(b_view, ensure_ascii=False))
    for k in FIELDS:
        c.check(f"paridad {k}", a_view[k] == b_view[k], f"A={a_view[k]!r} B={b_view[k]!r}")

    print("== 2. semántica")
    _, s = rust_view(dev)
    c.check("indicador como región viva polite", s.get("state", {}).get("live") == 1)
    c.check("título como encabezado", s.get("app", {}).get("heading") is True)

    print("== 3. muerte del servicio")
    before = max((e for e, _ in epochs(dev)), default=0)
    pid = dev.pid(TUNNEL)
    c.check("el túnel corre", pid is not None)
    if pid:
        dev.sh(f"su 0 kill -9 {pid}", check=False)
    ok, view, secs = wait_rust(dev, lambda v: v["state"] not in (None, UNVERIFIED), 20)
    ev = epochs(dev)
    lost = [e for e, k in ev if k == "perdida" and e == before]
    newer = [e for e, k in ev if k == "conectada" and e > before]
    c.check("pérdida de la vinculación registrada", bool(lost), str(ev))
    c.check("reconexión con época nueva", bool(newer), str(ev))
    c.check("estado verificado de nuevo tras reconectar", ok, f"{secs:.1f} s")

    print("== 4. servicio inhabilitado")
    dev.sh(f"pm disable-user --user 0 {TUNNEL}")
    ok, view, secs = wait_rust(dev, lambda v: v["state"] == UNVERIFIED, 10)
    c.check("«Sin verificar» al perder el servicio", ok, f"{secs:.1f} s")
    c.check("causa: servicio no disponible", view.get("cause") == TUNNEL_MISSING, repr(view.get("cause")))
    c.check("sin cifras ni avisos no verificados", all(view.get(k) is None for k in ("counters", "isolation", "warning", "mode")), json.dumps(view, ensure_ascii=False))
    time.sleep(3)
    view, _ = rust_view(dev)
    c.check("sigue «Sin verificar» (nada atrasado lo revierte)", view["state"] == UNVERIFIED, repr(view["state"]))
    dev.sh(f"pm enable {TUNNEL}")

    print("== 5. rotación y muerte del proceso")
    dev.rotate(1)
    ok, view, secs = wait_rust(dev, lambda v: v["state"] not in (None, UNVERIFIED), 10)
    c.check("tras rotar vuelve a leer el servicio", ok, f"{secs:.1f} s")
    dev.rotate(0)
    time.sleep(1.5)
    dev.sh("input keyevent KEYCODE_HOME")
    time.sleep(1.0)
    c.check("proceso de B eliminado en segundo plano", dev.kill_background(rust.package))
    dev.start(rust)
    ok, view, secs = wait_rust(dev, lambda v: v["state"] not in (None, UNVERIFIED), 10)
    c.check("tras recrear el proceso vuelve a leer el servicio", ok, f"{secs:.1f} s")
    dev.sh(f"am start -W -n {java.activity}", check=False)
    time.sleep(2.5)
    a_view = java_view(dev.dump())
    dev.start(rust)
    ok, b_view, _ = wait_rust(dev, lambda v: v["state"] not in (None, UNVERIFIED), 8)
    c.check("paridad tras todo el recorrido", a_view == b_view, f"A={a_view} B={b_view}")

    failed = [r for r in c.results if not r["ok"]]
    out = REPO / "tests/ui/results"
    out.mkdir(parents=True, exist_ok=True)
    path = out / f"e2e-status-{dt.datetime.now():%Y%m%d-%H%M%S}.json"
    path.write_text(json.dumps({"serial": a.serial, "checks": c.results}, ensure_ascii=False, indent=2))
    print(f"== {len(c.results) - len(failed)}/{len(c.results)} comprobaciones → {path}")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
