#!/usr/bin/env python3
"""R-04 (Parte II): cambio de perfil con el lanzador en Rust (APP-5).

Compara el lanzador en Rust (B) con la referencia en Compose (A, que usa
las clases de Launcher3) con un perfil de trabajo de verdad, creado en el
emulador con `pm create-user --profileOf 0 --managed`:

1. Al añadir el perfil, sin reiniciar el lanzador, aparecen sus apps
   (las actividades de inicio de ese usuario). TalkBack las anuncia con el
   perfil, como Launcher3 (`contentDescription` =
   `getUserBadgedLabel(title, user)`, en BaseIconCache).
2. La búsqueda las encuentra mientras el perfil está activo.
3. Pausado (`requestQuietModeEnabled`, como el botón de Launcher3; el
   driver de pruebas lo hace con la identidad del shell), siguen en la
   lista pero desactivadas y la búsqueda ya no las ofrece.
4. Reanudado, vuelven a estar activas y a encontrarse; tocar una abre la
   app en el perfil de trabajo.
5. Al quitar el perfil desaparecen sus filas.

Uso: python3 tests/ui/e2e_profiles.py [--serial emulator-5570]
"""

from __future__ import annotations

import argparse
import base64
import datetime as dt
import json
import re
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from device import DRIVER, REPO, VARIANTS, Device  # noqa: E402
from e2e import Run, wait_for  # noqa: E402
from e2e_launcher import Launcher, app_rows, comp_of, resumed, set_home  # noqa: E402
from semantics import merged_text  # noqa: E402

# Ajustes no tiene actividad de inicio en un perfil de trabajo; la cámara sí.
WORK_APP = "com.android.camera2"
QUERY = "cam"
DISABLED = "Se inhabilitó "


def create_profile(dev: Device) -> int:
    out = dev.sh("pm create-user --profileOf 0 --managed Trabajo")
    uid = int(re.search(r"created user id (\d+)", out).group(1))
    dev.sh(f"am start-user -w {uid}", timeout=120)
    dev.sh(f"pm install-existing --user {uid} {WORK_APP}")
    return uid


def remove_profiles(dev: Device) -> None:
    for m in re.finditer(r"UserInfo\{(\d+):[^:]*:(\w+)\}", dev.sh("pm list users")):
        if m.group(1) != "0":
            dev.sh(f"pm remove-user {m.group(1)}", check=False, timeout=120)


def quiet(dev: Device, user: int, on: bool) -> str:
    out = dev.sh(f"am instrument -w -e cmd quiet -e user {user} -e on {str(on).lower()} {DRIVER}", timeout=60)
    m = re.search(r"quiet=(.*)", out)
    return m.group(1).strip() if m else out[-200:]


def serial_of(dev: Device, user: int) -> str:
    """Número de serie del usuario (lo que llevan las etiquetas de fila)."""
    m = re.search(rf"UserInfo\{{{user}:[^}}]*\}}.*?serialNo=(\d+)", dev.sh("dumpsys user"), re.S)
    return m.group(1) if m else ""


def work_components(dev: Device, user: int) -> list[str]:
    out = dev.sh(f"cmd package query-activities --brief --user {user} -a android.intent.action.MAIN "
                 "-c android.intent.category.LAUNCHER")
    comps = []
    for line in out.splitlines():
        line = line.strip()
        if "/" in line and " " not in line:
            pkg, cls = line.split("/", 1)
            comps.append(f"{pkg}/{pkg + cls if cls.startswith('.') else cls}")
    return comps


def badged(dev: Device, user: int, label: str) -> str:
    """`getUserBadgedLabel(label, perfil)` del sistema (driver de pruebas)."""
    b64 = base64.b64encode(label.encode()).decode()
    out = dev.sh(f"am instrument -w -e cmd badged -e user {user} -e b64 {b64} {DRIVER}", timeout=60)
    m = re.search(r"badged=(\S+)", out)
    return base64.b64decode(m.group(1)).decode() if m else ""


def spoken_desc(nodes: list[dict], i: int) -> str | None:
    """Descripción de la fila: la suya o, en Compose 1.13, la del nodo
    interior con sus mismos límites donde la publica `Modifier.semantics`."""
    n = nodes[i]
    if n.get("desc"):
        return n["desc"]
    for m in nodes[i + 1:]:
        if m["depth"] <= n["depth"]:
            break
        if m.get("desc") and m.get("bounds") == n.get("bounds"):
            return m["desc"]
    return None


def rows_of(L: Launcher, serial: str) -> dict[str, dict]:
    """Filas del perfil de trabajo, con lo que percibe una persona."""
    seen: dict[str, dict] = {}
    for _ in range(200):
        nodes = L.d.dump()
        more = False
        for i, n in enumerate(nodes):
            res = n.get("res") or ""
            if res == "apps":
                more = bool(n.get("scrollForward"))
            if res.startswith("app-") and res.endswith(f"#{serial}") and res not in seen:
                seen[res] = {"text": merged_text(nodes, i), "desc": spoken_desc(nodes, i),
                             "desc_on_row": bool(n.get("desc")), "enabled": n.get("enabled"),
                             "actionClick": n.get("actionClick")}
        if not more:
            break
        L.d.a11y_action("apps", "scrollForward")
        L.d.wait_idle(0.3)
    L.home()
    return seen


def search(L: Launcher, q: str) -> list[str]:
    s = L.type(q)
    out = [t for t in app_rows(s)]
    L.type("")
    return out


def script(r: Run, rec: dict) -> None:
    d, v = r.dev, r.v
    L = Launcher(r)
    remove_profiles(d)
    d.sh(f"pm clear {v.package}")
    d.rotate(0)
    r.check("lanzador del sistema", set_home(d, v.package))
    L.home()
    time.sleep(2)

    # 1. Perfil nuevo con el lanzador abierto.
    user = create_profile(d)
    serial = serial_of(d, user)
    rec["serial"] = serial
    time.sleep(3)
    L.home()
    want = sorted(work_components(d, user))
    rows = wait_for(lambda: (lambda x: x if sorted(comp_of(t) for t in x) == want else None)(rows_of(L, serial)),
                    timeout=20) or rows_of(L, serial)
    rec["rows_active"] = rows
    r.check("aparecen las apps del perfil nuevo", sorted(comp_of(t) for t in rows) == want,
            f"{sorted(comp_of(t) for t in rows)} ≠ {want}")
    r.check("activas", bool(rows) and all(x["enabled"] for x in rows.values()), str(rows))
    expect = {t: badged(d, user, x["text"]) for t, x in rows.items()}
    rec["badged"] = expect
    r.check("anunciadas con el perfil (getUserBadgedLabel)", bool(rows) and all(
        x["desc"] == expect[t] and expect[t] != x["text"] for t, x in rows.items()),
        str({t.split("/")[0]: (x["desc"], expect[t]) for t, x in list(rows.items())[:3]}))
    rec["search_active"] = search(L, QUERY)
    work_hits = [t for t in rec["search_active"] if t.endswith(f"#{serial}")]
    r.check("la búsqueda las encuentra", bool(work_hits), str(rec["search_active"]))

    # 3. En pausa.
    rec["quiet_on"] = quiet(d, user, True)
    time.sleep(3)
    rows = wait_for(lambda: (lambda x: x if x and not any(y["enabled"] for y in x.values()) else None)(
        rows_of(L, serial)), timeout=15) or rows_of(L, serial)
    rec["rows_paused"] = rows
    r.check("en pausa siguen en la lista", sorted(comp_of(t) for t in rows) == want, str(sorted(rows)))
    r.check("en pausa, desactivadas", bool(rows) and not any(x["enabled"] for x in rows.values()), str(rows))
    r.check("en pausa, «Se inhabilitó …» con el perfil (disabled_app_label)", bool(rows) and all(
        x["desc"] == DISABLED + expect.get(t, "?") for t, x in rows.items()),
        str({t.split("/")[0]: x["desc"] for t, x in list(rows.items())[:3]}))
    rec["search_paused"] = search(L, QUERY)
    r.check("en pausa, la búsqueda no las ofrece",
            not [t for t in rec["search_paused"] if t.endswith(f"#{serial}")], str(rec["search_paused"]))

    # 4. Reanudar y abrir.
    rec["quiet_off"] = quiet(d, user, False)
    time.sleep(3)
    rows = wait_for(lambda: (lambda x: x if x and all(y["enabled"] for y in x.values()) else None)(
        rows_of(L, serial)), timeout=15) or rows_of(L, serial)
    rec["rows_resumed"] = rows
    r.check("reanudado, activas otra vez", bool(rows) and all(x["enabled"] for x in rows.values()), str(rows))
    r.check("reanudado, otra vez solo con el perfil", bool(rows) and all(
        x["desc"] == expect.get(t) for t, x in rows.items()))
    rec["search_resumed"] = search(L, QUERY)
    hits = [t for t in rec["search_resumed"] if t.endswith(f"#{serial}")]
    r.check("reanudado, la búsqueda las encuentra", bool(hits), str(rec["search_resumed"]))
    if hits:
        s = L.type(QUERY)
        x, y = r.center(s, hits[0])
        d.tap(x, y)
        top = wait_for(lambda: (lambda o: o if re.search(rf" u{user} {re.escape(WORK_APP)}/", o) else None)(
            d.sh("dumpsys activity activities | grep -E 'topResumedActivity|mResumedActivity'")), timeout=8)
        r.check("tocarla abre la app en el perfil de trabajo", bool(top), resumed(d))
        L.home()
        L.type("")

    # 5. Quitar el perfil.
    d.sh(f"pm remove-user {user}", timeout=120)
    time.sleep(3)
    L.home()
    rows = wait_for(lambda: (lambda x: x if not x else None)(rows_of(L, serial)), timeout=15)
    r.check("al quitar el perfil desaparecen sus filas", rows == {} or rows is None,
            str(rows_of(L, serial)))


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--serial", default="emulator-5570")
    ap.add_argument("--variants", default="compose,rust")
    a = ap.parse_args()
    dev = Device(a.serial)
    density = dev.density()
    system_home = dev.sh("cmd package resolve-activity --brief -a android.intent.action.MAIN "
                         "-c android.intent.category.HOME").strip().splitlines()[-1]
    system_pkg = system_home.split("/")[0]
    names = a.variants.split(",")
    runs: dict[str, Run] = {}
    recs: dict[str, dict] = {}
    try:
        for name in names:
            v = VARIANTS["launcher"][name]
            print(f"== {name} ({v.package})", flush=True)
            r = Run(dev, v, density)
            recs[name] = {}
            try:
                script(r, recs[name])
            except Exception as e:  # noqa: BLE001
                r.check("guion completo", False, repr(e))
            runs[name] = r
    finally:
        remove_profiles(dev)
        set_home(dev, system_pkg)
        dev.rotate(0)
        dev.sh("input keyevent KEYCODE_HOME", check=False)

    failures = [(n, c) for n, r in runs.items() for c in r.checks if not c[1]]
    if "compose" in recs and "rust" in recs:
        A, B = recs["compose"], recs["rust"]

        def norm(rows: dict, serial: str) -> dict:
            # Dónde queda la descripción no se compara: Compose 1.13 la
            # publica en un nodo interior con los límites de la fila, las
            # vistas (Launcher3, B) en la propia fila.
            return {t.rsplit("#", 1)[0]: {k: v for k, v in x.items() if k != "desc_on_row"}
                    for t, x in (rows or {}).items()}

        def hits(xs: list[str], serial: str) -> list[str]:
            return [t.rsplit("#", 1)[0] + ("#trabajo" if t.endswith(f"#{serial}") else "") for t in xs or []]

        print("== A/B", flush=True)
        for k in ("rows_active", "rows_paused", "rows_resumed"):
            ok = norm(A.get(k), A.get("serial")) == norm(B.get(k), B.get("serial"))
            print(f"   {'ok   ' if ok else 'FALLA'} {k}" + ("" if ok else f" A={A.get(k)} B={B.get(k)}"), flush=True)
            if not ok:
                failures.append(("A/B", (k, False, "")))
        for k in ("search_active", "search_paused", "search_resumed"):
            ok = hits(A.get(k), A.get("serial")) == hits(B.get(k), B.get("serial"))
            print(f"   {'ok   ' if ok else 'FALLA'} {k}" + ("" if ok else f" A={A.get(k)} B={B.get(k)}"), flush=True)
            if not ok:
                failures.append(("A/B", (k, False, "")))

    total = sum(len(r.checks) for r in runs.values())
    stamp = dt.datetime.now(dt.timezone.utc).strftime("%Y%m%dT%H%M%SZ")
    out = REPO / "tests/ui/results" / f"e2e-profiles-{stamp}.json"
    out.write_text(json.dumps({
        "checks": {n: [{"name": c[0], "ok": c[1], "detail": c[2]} for c in r.checks] for n, r in runs.items()},
        "records": recs, "failures": [[n, c[0]] for n, c in failures],
    }, ensure_ascii=False, indent=1))
    print(f"== {total - len([f for f in failures if f[0] != 'A/B'])}/{total} comprobaciones, "
          f"{len([f for f in failures if f[0] == 'A/B'])} diferencias A/B · {out.relative_to(REPO)}", flush=True)
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
