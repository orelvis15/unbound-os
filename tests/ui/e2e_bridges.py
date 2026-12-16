#!/usr/bin/env python3
"""Puentes de Tor en Ajustes, en las dos variantes, contra el túnel de verdad.

- A: tests/reference/status-compose (Compose + Material 3).
- B: rust/apps/settings sobre unbound-ui (UnboundSettings).

Para cada variante, sin puentes al empezar:

1. la sección dice que Tor sale directamente; la pantalla, su semántica y su
   geometría, frente a A;
2. un texto que no es un puente se rechaza con la línea y el motivo, y el
   borrador y el error sobreviven a la rotación;
3. tres puentes (obfs4, webtunnel y snowflake) se guardan con una sola petición aunque se toque
   dos veces, y la sección lo dice;
4. al volver a entrar están los guardados; «Dejar de usar puentes» pide
   confirmación: cancelar no cambia nada y confirmar deja Tor directo;
5. «atrás» cierra la pantalla sin guardar;
6. desde el asistente: guardar vuelve a él y conserva la opción elegida.

Las peticiones se cuentan en la auditoría del túnel (`UnboundControl`). Al
final, con el túnel en Tor, se comprueba que las direcciones de los puentes no
están en logcat, ni en claro en las preferencias, ni en el almacenamiento que
se lee antes del primer desbloqueo, y que al quitarlos se borra su rastro.

    python3 tests/ui/e2e_bridges.py [--serial emulator-5570]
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
from e2e_setup import TUNNEL, Checks, Screen, poll, restore_mode, toasts, uid_of  # noqa: E402
from e2e_setup import START_MODES  # noqa: E402
from semantics import compare, tagged  # noqa: E402

FP = "4352E58420E68F5E40BF7C74FADDCCD9D1349413"
CERT = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8gISIjJCUmJygpKissLS4vMDEyMw"
# TEST-NET-1 (RFC 5737): inalcanzables.
IP1, IP2 = "192.0.2.77", "192.0.2.78"
OBFS4 = f"obfs4 {IP1}:443 {FP} cert={CERT} iat-mode=0"
SITE = "sitio-de-prueba.example"
WEB = f"webtunnel [2001:db8::7]:443 {FP} url=https://{SITE}/Ruta addr={IP2}:443 ver=0.0.3"
BROKER, STUN = "intermediario-de-prueba.example", "stun-de-prueba.example"
SNOW = f"snowflake 192.0.2.79:80 {FP} fingerprint={FP} url=https://{BROKER}/ ice=stun:{STUN}:3478"
SECRETS = (IP1, IP2, SITE, BROKER, STUN)
PASTED = (f"Bridge {OBFS4}\n\nWebTunnel [2001:db8::7]:443 {FP.lower()} ver=0.0.3 addr={IP2}:443"
          f" url=HTTPS://{SITE.title()}/Ruta\nSnowflake 192.0.2.79:80 {FP} ice=STUN:{STUN}:3478"
          f" url=https://{BROKER.upper()}/\n")
STORED = f"{OBFS4}\n{WEB}\n{SNOW}"
DIRECT = "Sin puentes: Tor se conecta directamente y tu red puede ver que lo usas."
OWN3 = "Tor sale por 3 puentes tuyos."
SAVED = "Puentes guardados: Tor solo saldrá a través de ellos."
CLEARED = "Puentes quitados."
BAD = "Línea 2: No es la línea de un puente."
NO_HTTPS = "Línea 1: Falta la dirección web («url=https://…»), o no es válida."
NO_STUN = "Línea 1: Faltan los servidores («ice=stun:…»), o no son válidos."
LAB = f"{TUNNEL}/.LabControlActivity"


def audit(dev: Device, uid: int) -> list[str]:
    out = dev.adb("logcat", "-d", "-s", "UnboundControl:I")
    return [f"{m[1]} {m[3]}" for m in
            re.finditer(r"((?:set|clear)TorBridges) uid=(\d+) (.*?)\s*$", out, re.M) if int(m[2]) == uid]


def notices(evs: list[dict], package: str) -> list[str]:
    """Avisos sin el nombre de la app, que Android 12+ añade si tiene icono propio."""
    return [t.removesuffix(", Unbound") for t in toasts(evs, package)]


def files_with(dev: Device, root: str) -> list[str]:
    """Ficheros bajo `root` con la dirección o el sitio de un puente en claro."""
    return dev.sh(f"su 0 grep -rlaF {' '.join(f'-e {x}' for x in SECRETS)} {root}", check=False).split()


class Bridges(Screen):
    def tags(self) -> dict[str, dict]:
        return tagged(self.nodes(), self.dev.density())

    def text(self, tag: str) -> str | None:
        n = self.node(tag)
        return n.get("text") if n else None

    def press(self, tag: str) -> None:
        self.scroll_to(tag)
        self.dev.tap(*self.center(tag))

    def on_screen(self) -> bool:
        return self.node("bridges-field") is not None

    def open(self) -> bool:
        self.press("bridges-open")
        return bool(poll(self.on_screen, 5))

    def hide_keyboard(self) -> None:
        # Solo si está: si no, «atrás» cerraría la pantalla.
        if "mInputShown=true" in self.dev.sh("dumpsys input_method", check=False):
            self.dev.sh("input keyevent 4")
            time.sleep(0.8)


def from_button(tags: dict[str, dict]) -> dict[str, dict]:
    """Con la altura contada desde el botón de la sección.

    Para verla hay que desplazar la página con un gesto, y dónde se detiene
    depende de él: la altura absoluta no dice nada del diseño.
    """
    y0 = tags["bridges-open"]["box_dp"][1]
    return {k: {**v, "box_dp": [v["box_dp"][0], v["box_dp"][1] - y0, *v["box_dp"][2:]]} for k, v in tags.items()}


def home(s: Bridges, setup: bool = False) -> None:
    s.dev.sh(f"am force-stop {s.v.package}")
    s.dev.start(s.v)
    poll(s.in_setup if setup else s.in_main, 10)
    time.sleep(2.0)


def run_variant(dev: Device, s: Bridges, c: Checks, rec: dict) -> None:
    n = s.name
    uid = uid_of(dev, s.v.package)
    print(f"== {n}", flush=True)
    dev.sh(f"am start -n {LAB} --ez clear true")
    dev.set_setup_done(s.v.package, True)
    time.sleep(1.0)
    dev.adb("logcat", "-c")
    home(s)

    # 1. La sección y la pantalla.
    s.scroll_to("bridges-open")
    poll(lambda: s.text("bridges-summary"), 5)
    c.check(f"{n}: sin puentes, la sección lo dice", s.text("bridges-summary") == DIRECT, str(s.text("bridges-summary")))
    rec["section"] = {k: v for k, v in s.tags().items() if k.startswith("bridges-")}
    c.check(f"{n}: abre la pantalla de los puentes", s.open())
    time.sleep(0.8)
    rec["screen"] = {k: v for k, v in s.tags().items() if k.startswith("bridges-")}
    c.check(f"{n}: sin nada que quitar no ofrece quitarlos", s.node("bridges-clear") is None)

    # 2. Rechazo con línea y motivo.
    dev.a11y_action("bridges-field", "setText", f"{OBFS4}\nhola")
    s.press("bridges-save")
    poll(lambda: s.text("bridges-error"), 5)
    c.check(f"{n}: dice qué línea está mal y por qué", s.text("bridges-error") == BAD, str(s.text("bridges-error")))
    rec["error"] = s.tags().get("bridges-error")
    c.check(f"{n}: rechazado sin guardar nada", audit(dev, uid) == ["setTorBridges puentes=0 motivo=4"], str(audit(dev, uid)))
    dev.rotate(1)
    time.sleep(2.0)
    dev.rotate(0)
    time.sleep(2.0)
    poll(s.on_screen, 5)
    c.check(f"{n}: el borrador sobrevive a la rotación", s.text("bridges-field") == f"{OBFS4}\nhola",
            str(s.text("bridges-field")))
    c.check(f"{n}: y el error también", s.text("bridges-error") == BAD, str(s.text("bridges-error")))

    dev.a11y_action("bridges-field", "setText", WEB.replace("https:", "http:"))
    s.hide_keyboard()
    s.press("bridges-save")
    c.check(f"{n}: un webtunnel sin https se rechaza y lo explica",
            bool(poll(lambda: s.text("bridges-error") == NO_HTTPS, 5)), str(s.text("bridges-error")))
    rec["error_web"] = s.tags().get("bridges-error")
    dev.a11y_action("bridges-field", "setText", SNOW.split(" ice=")[0])
    s.hide_keyboard()
    s.press("bridges-save")
    c.check(f"{n}: un snowflake sin servidores se rechaza y lo explica",
            bool(poll(lambda: s.text("bridges-error") == NO_STUN, 5)), str(s.text("bridges-error")))
    rec["error_stun"] = s.tags().get("bridges-error")

    # 3. Guardar, con dos toques seguidos.
    dev.a11y_action("bridges-field", "setText", PASTED)
    s.hide_keyboard()
    s.scroll_to("bridges-save")
    x, y = s.center("bridges-save")
    dev.adb("logcat", "-c")
    evs = dev.events_during(lambda: dev.sh(f"input tap {x} {y} && input tap {x} {y}"), ms=6000)
    rec["save_toasts"] = notices(evs, s.v.package)
    c.check(f"{n}: avisa de que se guardaron", SAVED in rec["save_toasts"], str(rec["save_toasts"]))
    c.check(f"{n}: una sola petición", audit(dev, uid) == ["setTorBridges puentes=3 motivo=0"], str(audit(dev, uid)))
    c.check(f"{n}: vuelve a Ajustes", bool(poll(lambda: not s.on_screen(), 5)))
    s.scroll_to("bridges-open")
    c.check(f"{n}: la sección dice que se usan", bool(poll(lambda: s.text("bridges-summary") == OWN3, 5)),
            str(s.text("bridges-summary")))
    rec["section_own"] = {k: v for k, v in s.tags().items() if k.startswith("bridges-")}

    # 4. Volver a entrar, cancelar y quitar.
    home(s)
    c.check(f"{n}: se vuelve a abrir", s.open())
    c.check(f"{n}: están los guardados, ya ordenados", bool(poll(lambda: s.text("bridges-field") == STORED, 5)),
            str(s.text("bridges-field")))
    rec["screen_own"] = {k: v for k, v in s.tags().items() if k.startswith("bridges-")}
    dev.adb("logcat", "-c")
    s.press("bridges-clear")
    c.check(f"{n}: quitarlos pide confirmación", bool(poll(lambda: s.node("confirm") is not None, 5)))
    time.sleep(0.6)
    rec["dialog"] = {k: v for k, v in s.tags().items() if k in ("dialog-title", "dialog-text", "confirm", "dismiss")}
    dev.tap(*s.center("dismiss"))
    time.sleep(1.0)
    c.check(f"{n}: cancelar no cambia nada", s.on_screen() and audit(dev, uid) == [], str(audit(dev, uid)))
    s.press("bridges-clear")
    poll(lambda: s.node("confirm") is not None, 5)
    x, y = s.center("confirm")
    dev.adb("logcat", "-c")
    evs = dev.events_during(lambda: dev.sh(f"input tap {x} {y} && input tap {x} {y}"), ms=6000)
    rec["clear_toasts"] = notices(evs, s.v.package)
    c.check(f"{n}: avisa de que se quitaron", CLEARED in rec["clear_toasts"], str(rec["clear_toasts"]))
    c.check(f"{n}: una sola petición de quitarlos", audit(dev, uid) == ["clearTorBridges resultado=0"],
            str(audit(dev, uid)))
    poll(lambda: not s.on_screen(), 5)
    s.scroll_to("bridges-open")
    c.check(f"{n}: Tor vuelve a salir directamente", bool(poll(lambda: s.text("bridges-summary") == DIRECT, 5)),
            str(s.text("bridges-summary")))

    # 5. Atrás.
    s.open()
    dev.a11y_action("bridges-field", "setText", "a medias")
    s.hide_keyboard()
    dev.adb("logcat", "-c")
    dev.sh("input keyevent 4")
    c.check(f"{n}: «atrás» vuelve a Ajustes sin guardar",
            bool(poll(lambda: s.in_main() and not s.on_screen(), 5)) and audit(dev, uid) == [])

    # 6. Desde el asistente.
    dev.set_setup_done(s.v.package, False)
    home(s, setup=True)
    s.press("setup-vpn")
    poll(lambda: s.checked() == "setup-vpn", 4)
    s.scroll_to("bridges-open")
    rec["wizard"] = {k: v for k, v in s.tags().items() if k.startswith("bridges-")}
    c.check(f"{n}: el asistente lleva a los puentes", s.open())
    dev.a11y_action("bridges-field", "setText", PASTED)
    s.hide_keyboard()
    s.press("bridges-save")
    c.check(f"{n}: guardar vuelve al asistente", bool(poll(lambda: s.node("setup-modes") is not None, 6)))
    s.scroll_to("bridges-open")
    c.check(f"{n}: y dice que se usarán", bool(poll(lambda: s.text("bridges-summary") == OWN3, 5)),
            str(s.text("bridges-summary")))
    rec["checked_after"] = s.checked()
    c.check(f"{n}: conserva la opción elegida", rec["checked_after"] == "setup-vpn", str(rec["checked_after"]))
    dev.set_setup_done(s.v.package, True)


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--serial", default="emulator-5570")
    ap.add_argument("--variants", default="compose,rust")
    a = ap.parse_args()
    dev = Device(a.serial)
    c = Checks()
    names = a.variants.split(",")
    screens = {n: Bridges(dev, n) for n in names}
    dev.sh(f"pm enable {TUNNEL}", check=False)
    dev.adb("logcat", "-G", "16M", check=False)
    dev.rotate(0)
    start = Screen(dev, "rust")
    dev.set_setup_done(start.v.package, True)
    dev.start(start.v)
    poll(start.in_main, 10)
    time.sleep(3)
    sem = tagged(start.nodes(), dev.density())
    start_mode = next((k for k in START_MODES if sem.get(k, {}).get("checked")), None)
    print(f"modo de partida {start_mode}", flush=True)
    consent = dev.sh(f"appops get {TUNNEL} ACTIVATE_VPN", check=False).split(":")[-1].split(";")[0].strip()
    records: dict[str, dict] = {}
    leaks: list[str] = []
    try:
        for n in names:
            records[n] = {}
            try:
                run_variant(dev, screens[n], c, records[n])
            except Exception as e:  # noqa: BLE001
                c.check(f"{n}: la prueba termina", False, repr(e))
                dev.rotate(0)
            leaks += [ln for ln in dev.adb("logcat", "-d", "-b", "all").splitlines() if any(x in ln for x in SECRETS)]
        # Con puentes guardados y el túnel en Tor: ni en el registro, ni en
        # claro en las preferencias, ni donde se lee antes de desbloquear (el
        # estado de Tor los nombra).
        dev.adb("logcat", "-c")
        # Lo que dejaba una versión anterior: estado con puentes sin cifrar.
        old = f"/data/user_de/0/{TUNNEL}/no_backup/tor-state"
        owner = dev.sh(f"su 0 stat -c %u /data/user_de/0/{TUNNEL}").strip()
        dev.sh(f"su 0 sh -c 'mkdir -p {old}/state && echo 0123456789abcdef > {old}/unbound-bridge-set"
               f" && echo {IP1} > {old}/state/guards.json && chown -R {owner}:{owner} {old} && restorecon -R {old}'")
        c.check("(preparado) estado antiguo con un puente en claro",
                bool(files_with(dev, f"/data/user_de/0/{TUNNEL}")))
        dev.sh(f"appops set {TUNNEL} ACTIVATE_VPN allow")
        dev.sh(f"am start -n {LAB} --ei mode 1")
        state = poll(lambda: files_with(dev, f"/data/data/{TUNNEL}/no_backup"), 60, 3)
        c.check("Tor arranca con los puentes y guarda su estado cifrado", bool(state), str(state))
        early = files_with(dev, f"/data/user_de/0/{TUNNEL}")
        c.check("nada en el almacenamiento que se lee sin desbloquear", not early, str(early))
        leaks += [ln for ln in dev.adb("logcat", "-d", "-b", "all").splitlines() if any(x in ln for x in SECRETS)]
        c.check("los puentes no aparecen en logcat", not leaks, "; ".join(leaks[:3])[:400])
        plain = files_with(dev, f"/data/data/{TUNNEL}/shared_prefs")
        c.check("ni en claro en las preferencias del túnel", not plain, str(plain))
        dev.sh(f"am start -n {LAB} --ez clear true")
        gone = poll(lambda: not files_with(dev, f"/data/data/{TUNNEL}"), 15, 1)
        c.check("al dejar de usarlos se borra lo que guardó Tor", bool(gone), str(files_with(dev, f"/data/data/{TUNNEL}")))
    finally:
        dev.sh(f"am start -n {LAB} --ez clear true")
        for s in screens.values():
            dev.set_setup_done(s.v.package, True)
        restore_mode(dev, start, start_mode)
        if consent in ("allow", "ignore", "deny", "default"):
            dev.sh(f"appops set {TUNNEL} ACTIVATE_VPN {consent}", check=False)

    if len(names) == 2 and all("wizard" in records[n] for n in names):
        print("== comparación", flush=True)
        A, B = records["compose"], records["rust"]
        for k in ("section", "screen", "section_own", "screen_own", "dialog", "wizard"):
            scrolled = k in ("section", "section_own", "wizard")
            behaviour, geometry = compare(*(from_button(x[k]) if scrolled else x[k] for x in (A, B)))
            c.check(f"rust = compose: semántica de {k}", not behaviour, "; ".join(behaviour))
            # Un botón que asoma por el borde: Compose comunica su zona táctil mínima
            # (48 dp) y unbound-ui lo que se ve (RUST-NATIVO, «Puentes snowflake»).
            peeking = {t for t in set(A[k]) & set(B[k]) if B[k][t]["actionClick"]
                       and B[k][t]["box_dp"][3] < 48 <= A[k][t]["box_dp"][3]}
            if peeking and not scrolled:
                print(f"   aparte, asoman por el borde: {sorted(peeking)}", flush=True)
                geometry = [g for g in geometry if g.split(":")[0] not in peeking]
            c.check(f"rust = compose: geometría de {k} (±2 dp)", not geometry, "; ".join(geometry))
        for k in ("save_toasts", "clear_toasts", "checked_after"):
            c.check(f"rust = compose: {k}", A[k] == B[k], f"{A[k]!r} ≠ {B[k]!r}")
    ok = sum(r["ok"] for r in c.results)
    stamp = dt.datetime.now(dt.timezone.utc).strftime("%Y%m%dT%H%M%SZ")
    out = REPO / "tests/ui/results" / f"e2e-bridges-{stamp}.json"
    out.write_text(json.dumps({"checks": c.results, "records": records}, ensure_ascii=False, indent=1))
    print(f"== {ok}/{len(c.results)} comprobaciones · {out.relative_to(REPO)}", flush=True)
    return 0 if ok == len(c.results) else 1


if __name__ == "__main__":
    sys.exit(main())
