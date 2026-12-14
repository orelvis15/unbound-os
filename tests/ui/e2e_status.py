#!/usr/bin/env python3
"""E2E de APP-1 (estado de Unbound en solo lectura) en el emulador.

Compara la pantalla en Rust (B) con la pantalla Java actual (A) leyendo el
mismo servicio de túnel real, y comprueba la regla decisiva de §25: el
indicador nunca muestra protección tras perder el servicio.

1. Paridad: estado, causa, contadores, aislamiento, aviso y modo de B iguales
   a los de la pantalla Java actual (A'), campo a campo, para el mismo estado
   del túnel; y semántica y geometría iguales a la referencia en Compose (A).
2. Semántica: el indicador es región viva (polite) y el título, encabezado.
3. Muerte del servicio (SIGKILL al proceso del túnel): B registra la pérdida
   de la vinculación y vuelve a mostrar el estado verificado solo con una
   vinculación nueva (época mayor).
4. Servicio inhabilitado (`pm disable-user`): B pasa a «Sin verificar» y se
   queda ahí; no reaparece «Protegido» ni cifras.
5. Rotación y muerte del proceso de B: nada verificado se guarda; tras volver,
   B muestra de nuevo el estado leído del servicio.
6. Lector de pantalla (§25): con cada variante delante se mata el túnel y se
   capturan los eventos de accesibilidad que recibe TalkBack; el indicador
   debe anunciar los cambios de texto como región viva «polite».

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
from semantics import compare, tagged  # noqa: E402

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
# Desde APP-6 el modo es la opción marcada del grupo (mode-*).
MODE_TAGS = ("mode-tor", "mode-vpn", "mode-local", "mode-block")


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
    v = {k: (s[k]["text"] if k in s else None) for k in FIELDS if k != "mode"}
    v["mode"] = next((s[t]["text"] for t in MODE_TAGS if s.get(t, {}).get("checked")), None)
    return v, s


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
    ref = VARIANTS["status"]["compose"]
    c = Checks()

    for pkg in (TUNNEL, java.package, rust.package, ref.package):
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

    dev.sh(f"am force-stop {ref.package}")
    dev.start(ref)
    time.sleep(2.5)
    a_sem = tagged(dev.dump(), dev.density())
    dev.start(rust)
    time.sleep(1.5)
    b_sem = tagged(dev.dump(), dev.density())
    behaviour, geometry = compare(a_sem, b_sem)
    c.check("semántica igual a Compose", not behaviour, "; ".join(behaviour))
    for g in geometry:
        print(f"   geometría (informativa) {g}")
    # El texto cambió desde «Conectando…»: un ancho distinto del de Compose
    # delata una medida en caché del texto anterior (recortaría uno más largo).
    for tag in ("state", "cause"):
        if tag in a_sem and tag in b_sem:
            wa, wb = a_sem[tag]["box_dp"][2], b_sem[tag]["box_dp"][2]
            c.check(f"{tag}: ancho medido con el texto actual", abs(wa - wb) <= 2.0, f"A={wa} B={wb} dp")
    report_ab = {"compose": a_sem, "rust": b_sem, "behaviour": behaviour, "geometry": geometry}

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

    print("== 3 bis. muerte del servicio con la pantalla Java delante")
    dev.start(java)
    time.sleep(2.0)
    pid = dev.pid(TUNNEL)
    if pid:
        dev.sh(f"su 0 kill -9 {pid}", check=False)
    t0 = time.time()
    seen_unverified = False
    while time.time() - t0 < 20:
        v = java_view(dev.dump())
        if v["state"] == UNVERIFIED:
            seen_unverified = True
        elif seen_unverified and v["state"]:
            break
        time.sleep(0.3)
    a_view = java_view(dev.dump())
    c.check("A muestra de nuevo el estado tras reconectar", a_view["state"] not in (None, UNVERIFIED), repr(a_view["state"]))
    dev.start(rust)
    time.sleep(1.0)

    print("== 4. servicio inhabilitado")
    dev.sh(f"pm disable-user --user 0 {TUNNEL}")
    ok, view, secs = wait_rust(dev, lambda v: v["state"] == UNVERIFIED, 10)
    c.check("«Sin verificar» al perder el servicio", ok, f"{secs:.1f} s")
    c.check("causa: servicio no disponible", view.get("cause") == TUNNEL_MISSING, repr(view.get("cause")))
    c.check("sin cifras ni avisos no verificados", all(view.get(k) is None for k in ("counters", "isolation", "warning", "mode")), json.dumps(view, ensure_ascii=False))
    time.sleep(3)
    view, _ = rust_view(dev)
    c.check("sigue «Sin verificar» (nada atrasado lo revierte)", view["state"] == UNVERIFIED, repr(view["state"]))
    dev.sh(f"am force-stop {java.package}")
    dev.start(java)
    time.sleep(2.5)
    a_view = java_view(dev.dump())
    c.check("la pantalla Java coincide sin servicio", a_view == view, f"A={a_view} B={view}")
    dev.start(rust)
    time.sleep(1.0)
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

    print("== 6. lector de pantalla")
    announce_ids = {"compose": "state", "rust": "state", "java": f"{java.package}:id/status_label"}
    announcements = {}
    for name in ("compose", "java", "rust"):
        v = VARIANTS["status"][name]
        dev.sh(f"am force-stop {v.package}")
        dev.start(v)
        time.sleep(2.5)

        def kill_tunnel() -> None:
            time.sleep(0.5)
            pid = dev.pid(TUNNEL)
            if pid:
                dev.sh(f"su 0 kill -9 {pid}", check=False)

        # Con un lector activo, como TalkBack: sin él Compose no emite estos eventos.
        with dev.screen_reader():
            evs = dev.events_during(kill_tunnel, 9000)
        # TalkBack lee una región viva en cualquier TYPE_WINDOW_CONTENT_CHANGED
        # de su nodo: las vistas lo marcan como TEXT y Compose como UNDEFINED
        # (y además SUBTREE). Se cuenta un anuncio por cada texto nuevo.
        mine = [e for e in evs if e.get("res") == announce_ids[name] and e["type"] == 2048]
        texts: list[str] = []
        for e in mine:
            if e.get("srcText") and (not texts or texts[-1] != e["srcText"]):
                texts.append(e["srcText"])
        announcements[name] = texts
        c.check(f"{name}: el indicador anuncia el cambio de texto", len(texts) >= 1,
                f"{len(evs)} eventos; ninguno del indicador")
        c.check(f"{name}: anunciado como región viva polite", bool(mine) and all(e["live"] == 1 for e in mine),
                str(sorted({e["live"] for e in mine})))
        print(f"   {name}: {len(texts)} anuncios del indicador: {texts}")
    report_ab["announcements"] = announcements
    for name in ("java", "rust"):
        c.check(f"{name}: mismos anuncios que Compose", announcements[name] == announcements["compose"],
                f"compose={announcements['compose']} {name}={announcements[name]}")

    failed = [r for r in c.results if not r["ok"]]
    out = REPO / "tests/ui/results"
    out.mkdir(parents=True, exist_ok=True)
    path = out / f"e2e-status-{dt.datetime.now():%Y%m%d-%H%M%S}.json"
    path.write_text(json.dumps({"serial": a.serial, "checks": c.results, "ab": report_ab}, ensure_ascii=False, indent=2))
    print(f"== {len(c.results) - len(failed)}/{len(c.results)} comprobaciones → {path}")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
