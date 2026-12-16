#!/usr/bin/env python3
"""Salida a Tor por la malla en Ajustes (docs/SALIDA-MALLA.md), en las dos
variantes, contra el túnel y el servicio de malla de verdad.

- A: tests/reference/status-compose (Compose + Material 3).
- B: rust/apps/settings sobre unbound-ui (UnboundSettings).

Para cada variante, con las dos cosas apagadas al empezar:

1. los dos interruptores apagados y activos, con sus explicaciones; semántica y
   geometría frente a A;
2. «Sin red, salir a Tor por un contacto»: un toque, una petición al túnel
   (`setMeshEgress true`, auditoría `UnboundControl`) y el túnel lo guarda;
   otro toque lo apaga con otra. (Dos toques seguidos no se prueban aquí: si
   el túnel contesta antes del segundo, el segundo apaga, y es correcto; que
   no se pida dos veces mientras espera lo prueba rust/apps/settings.)
3. «Compartir mi conexión» pide confirmación: cancelar (y atrás) no pide nada;
   confirmar con dos toques seguidos, una sola petición al servicio de malla
   (`compartir true`, registro `UnboundMesh`), con 200 MB y 24 h; el
   interruptor y la línea de lo gastado lo dicen;
4. apagar compartir no pregunta: una petición.

Al final las dos cosas quedan apagadas.

Diferencia aceptada frente a A: el papel de las dos filas. B usa el Switch de
Android, que TalkBack anuncia como interruptor; la fila `toggleable` de Compose
publica android.view.View sin roleDescription en el árbol. Se comparan sin el
papel y se exige aparte que en B sean `switch` y en las dos marcables.

    python3 tests/ui/e2e_egress.py [--serial emulator-5570]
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
from e2e_setup import MESH, TUNNEL, Checks, Screen, poll, uid_of  # noqa: E402
from semantics import compare, tagged  # noqa: E402

USE_HELP = ("En modo Tor, si el teléfono se queda sin red, Tor sale por un contacto verificado de la malla que "
            "comparta su conexión. Tu contacto ve cuánto tráfico pasa, pero no qué es ni adónde va.")
SHARE_HELP = ("Tus contactos verificados que se queden sin red podrán salir a Tor por este teléfono. Solo llegan a "
              "relés de Tor: no ves lo que hacen.")
SHARE_TITLE = "¿Compartir tu conexión?"
SHARING = f"{SHARE_HELP} Compartiendo: 0 MB de 200 MB usados."
LAB = f"{TUNNEL}/.LabControlActivity"
MESH_LAB = f"{MESH}/.LabMeshActivity"
TAGS = ("mesh-open", "egress-use", "egress-use-help", "egress-share", "egress-share-help")
DIALOG = ("dialog-title", "dialog-text", "confirm", "dismiss")


def tunnel_audit(dev: Device, uid: int) -> list[str]:
    out = dev.adb("logcat", "-d", "-s", "UnboundControl:I")
    return [m[1] for m in re.finditer(r"setMeshEgress (true|false) uid=(\d+)", out) if int(m[2]) == uid]


def mesh_audit(dev: Device, uid: int) -> list[str]:
    out = dev.adb("logcat", "-d", "-s", "UnboundMesh:I")
    return [m[1] for m in re.finditer(r"salida por la malla: compartir (true|false) uid=(\d+)", out) if int(m[2]) == uid]


def stored_use(dev: Device) -> bool | None:
    """Lo que guardó el túnel (registro de LabControlActivity)."""
    dev.adb("logcat", "-c")
    dev.sh(f"am start -n {LAB}")
    line = poll(lambda: re.search(r"salida_malla=(true|false)", dev.adb("logcat", "-d", "-s", "UnboundLab:I")), 8)
    return None if not line else line[1] == "true"


def egress_stats(dev: Device) -> dict | None:
    dev.adb("logcat", "-c")
    dev.sh(f"am start -n {MESH_LAB} --es cmd egress_stats")
    m = poll(lambda: re.search(r"egress_stats (\{.*\})", dev.adb("logcat", "-d", "-s", "UnboundMeshLab:I")), 8)
    return json.loads(m[1]) if m else None


def reset(dev: Device) -> None:
    dev.sh(f"am start -n {LAB} --ez mesh_egress false")
    dev.sh(f"am start -n {MESH_LAB} --es cmd egress --ez on false")
    time.sleep(1.5)


class Egress(Screen):
    def tags(self) -> dict[str, dict]:
        return tagged(self.nodes(), self.dev.density())

    def state(self, tag: str) -> tuple[bool, bool] | None:
        n = self.tags().get(tag)
        return (n["checked"], n["enabled"]) if n else None

    def text(self, tag: str) -> str | None:
        n = self.tags().get(tag)
        return n["text"] if n else None

    def section(self) -> dict[str, dict]:
        """Con la altura contada desde el botón de la malla (la página se desplaza con un gesto)."""
        t = self.tags()
        y0 = t["mesh-open"]["box_dp"][1]
        return {k: {**t[k], "box_dp": [t[k]["box_dp"][0], t[k]["box_dp"][1] - y0, *t[k]["box_dp"][2:]]}
                for k in TAGS if k in t}


def home(s: Egress) -> None:
    s.dev.sh(f"am force-stop {s.v.package}")
    s.dev.start(s.v)
    poll(s.in_main, 10)
    time.sleep(2.0)
    s.scroll_to("egress-share-help")


def double_tap(dev: Device, s: Egress, tag: str) -> None:
    x, y = s.center(tag)
    dev.sh(f"input tap {x} {y} && input tap {x} {y}")


def run_variant(dev: Device, s: Egress, c: Checks, rec: dict) -> None:
    n = s.name
    uid = uid_of(dev, s.v.package)
    print(f"== {n}", flush=True)
    dev.set_setup_done(s.v.package, True)
    reset(dev)
    dev.adb("logcat", "-c")
    home(s)

    # 1. Apagados y activos.
    c.check(f"{n}: «usar» apagado y activo (el túnel contestó)",
            bool(poll(lambda: s.state("egress-use") == (False, True), 10)), str(s.state("egress-use")))
    c.check(f"{n}: «compartir» apagado y activo (hay salida por la malla)",
            bool(poll(lambda: s.state("egress-share") == (False, True), 10)), str(s.state("egress-share")))
    c.check(f"{n}: explica «usar»", s.text("egress-use-help") == USE_HELP, str(s.text("egress-use-help")))
    c.check(f"{n}: explica «compartir»", s.text("egress-share-help") == SHARE_HELP, str(s.text("egress-share-help")))
    rec["section"] = s.section()

    # 2. Usar.
    dev.adb("logcat", "-c")
    dev.tap(*s.center("egress-use"))
    c.check(f"{n}: «usar» se enciende", bool(poll(lambda: s.state("egress-use") == (True, True), 8)),
            str(s.state("egress-use")))
    time.sleep(1.0)
    c.check(f"{n}: una sola petición al túnel", tunnel_audit(dev, uid) == ["true"], str(tunnel_audit(dev, uid)))
    rec["section_use"] = s.section()
    c.check(f"{n}: el túnel lo guardó", stored_use(dev) is True)
    home(s)
    c.check(f"{n}: al volver a abrir sigue encendido",
            bool(poll(lambda: s.state("egress-use") == (True, True), 10)), str(s.state("egress-use")))
    dev.adb("logcat", "-c")
    dev.tap(*s.center("egress-use"))
    c.check(f"{n}: «usar» se apaga", bool(poll(lambda: s.state("egress-use") == (False, True), 8)),
            str(s.state("egress-use")))
    time.sleep(1.0)
    c.check(f"{n}: una petición para apagarlo", tunnel_audit(dev, uid) == ["false"], str(tunnel_audit(dev, uid)))

    # 3. Compartir: confirmación.
    dev.adb("logcat", "-c")
    dev.tap(*s.center("egress-share"))
    c.check(f"{n}: compartir pide confirmación", bool(poll(lambda: s.node("confirm") is not None, 5)))
    time.sleep(0.6)
    rec["dialog"] = {k: v for k, v in s.tags().items() if k in DIALOG}
    c.check(f"{n}: el aviso dice qué se comparte", s.text("dialog-title") == SHARE_TITLE, str(s.text("dialog-title")))
    dev.tap(*s.center("dismiss"))
    time.sleep(1.0)
    c.check(f"{n}: cancelar no pide nada", s.node("confirm") is None and mesh_audit(dev, uid) == [],
            str(mesh_audit(dev, uid)))
    c.check(f"{n}: y sigue apagado", s.state("egress-share") == (False, True), str(s.state("egress-share")))
    dev.tap(*s.center("egress-share"))
    poll(lambda: s.node("confirm") is not None, 5)
    dev.sh("input keyevent 4")
    time.sleep(1.0)
    c.check(f"{n}: atrás cierra el aviso sin pedir nada", s.node("confirm") is None and mesh_audit(dev, uid) == [],
            str(mesh_audit(dev, uid)))
    dev.tap(*s.center("egress-share"))
    poll(lambda: s.node("confirm") is not None, 5)
    time.sleep(0.4)
    t0 = time.time()
    double_tap(dev, s, "confirm")
    c.check(f"{n}: compartir se enciende", bool(poll(lambda: s.state("egress-share") == (True, True), 8)),
            str(s.state("egress-share")))
    time.sleep(1.0)
    c.check(f"{n}: una sola petición al servicio de malla", mesh_audit(dev, uid) == ["true"], str(mesh_audit(dev, uid)))
    c.check(f"{n}: dice lo gastado", s.text("egress-share-help") == SHARING, str(s.text("egress-share-help")))
    rec["section_share"] = s.section()
    st = egress_stats(dev) or {}
    rec["stats"] = st
    expires = st.get("expires_at", 0) / 1000 - t0
    c.check(f"{n}: el servicio comparte con 200 MB", st.get("active") is True and st.get("quota_bytes") == 200_000_000,
            str(st))
    c.check(f"{n}: durante 24 h", abs(expires - 86_400) < 120, f"{expires:.0f} s")

    # 4. Apagar no pregunta.
    home(s)
    poll(lambda: s.state("egress-share") == (True, True), 10)
    dev.adb("logcat", "-c")
    dev.tap(*s.center("egress-share"))
    c.check(f"{n}: compartir se apaga sin preguntar",
            bool(poll(lambda: s.state("egress-share") == (False, True), 8)) and s.node("confirm") is None,
            str(s.state("egress-share")))
    time.sleep(1.0)
    c.check(f"{n}: una petición para dejar de compartir", mesh_audit(dev, uid) == ["false"], str(mesh_audit(dev, uid)))
    c.check(f"{n}: el servicio ya no comparte", (egress_stats(dev) or {}).get("active") is False)


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--serial", default="emulator-5570")
    ap.add_argument("--variants", default="compose,rust")
    a = ap.parse_args()
    dev = Device(a.serial)
    c = Checks()
    names = a.variants.split(",")
    screens = {n: Egress(dev, n) for n in names}
    dev.sh(f"pm enable {TUNNEL}", check=False)
    dev.adb("logcat", "-G", "16M", check=False)
    dev.rotate(0)
    records: dict[str, dict] = {}
    try:
        for n in names:
            records[n] = {}
            try:
                run_variant(dev, screens[n], c, records[n])
            except Exception as e:  # noqa: BLE001
                c.check(f"{n}: la prueba termina", False, repr(e))
                dev.rotate(0)
    finally:
        reset(dev)

    if len(names) == 2 and all("section_share" in records[x] for x in names):
        print("== comparación", flush=True)
        A, B = records["compose"], records["rust"]
        switches = ("egress-use", "egress-share")
        c.check("rust: las dos filas son interruptores", all(B["section"][t]["role"] == "switch" for t in switches),
                str([B["section"][t]["role"] for t in switches]))
        c.check("compose y rust: las dos filas son marcables",
                all(x["section"][t]["checkable"] for x in (A, B) for t in switches))

        def without_role(sem: dict) -> dict:
            return {k: ({**v, "role": "switch"} if k in switches else v) for k, v in sem.items()}

        for k in ("section", "section_use", "dialog", "section_share"):
            behaviour, geometry = compare(without_role(A[k]), without_role(B[k]))
            c.check(f"rust = compose: semántica de {k}", not behaviour, "; ".join(behaviour))
            c.check(f"rust = compose: geometría de {k} (±2 dp)", not geometry, "; ".join(geometry))
    ok = sum(r["ok"] for r in c.results)
    stamp = dt.datetime.now(dt.timezone.utc).strftime("%Y%m%dT%H%M%SZ")
    out = REPO / "tests/ui/results" / f"e2e-egress-{stamp}.json"
    out.write_text(json.dumps({"checks": c.results, "records": records}, ensure_ascii=False, indent=1))
    print(f"== {ok}/{len(c.results)} comprobaciones · {out.relative_to(REPO)}", flush=True)
    return 0 if ok == len(c.results) else 1


if __name__ == "__main__":
    sys.exit(main())
