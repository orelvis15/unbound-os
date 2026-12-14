#!/usr/bin/env python3
"""APP-8: asistente de primera ejecución y malla local de Ajustes, en las
tres variantes, contra el túnel y el servicio de malla de verdad.

- A: tests/reference/status-compose (Compose + Material 3).
- A': apps/settings (Java), `SetupActivity` y `MeshSection`: oráculo de
  comportamiento.
- B: rust/apps/settings sobre unbound-ui.

Para cada variante, con el asistente sin hacer (`setup_done` borrado):

1. el asistente: textos, Tor marcado, semántica y geometría frente a A;
2. elegir otra opción sobrevive a la rotación;
3. «Continuar» dos veces seguidas: el consentimiento VPN del sistema se abre
   (el túnel pierde el permiso con `appops`); rechazarlo avisa y no cambia el
   modo;
4. aceptarlo pide exactamente un `setMode` del modo elegido a ese uid
   (registro `UnboundControl` del túnel) y abre Ajustes; al volver a abrir la
   app ya no hay asistente;
5. la sección de malla: el mismo resumen que A' (el mismo servicio) y el
   botón abre la app de mensajes locales.

Al final se devuelve el túnel al modo y al permiso que tenía, y las tres
variantes quedan con el asistente hecho.

    python3 tests/ui/e2e_setup.py [--serial emulator-5570]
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

TUNNEL = "com.neomambi.unbound.tunnel"
MESH = "com.neomambi.unbound.mesh"
CONSENT = "com.android.vpndialogs"
TOAST_EVENT = 64

SETUP_TITLE = "Bienvenido a Unbound OS"
NEEDS_CONSENT = "Hace falta autorizar la VPN de Unbound."
MESH_OPEN = "Abrir mensajes locales"
MESH_UNAVAILABLE = "Servicio de malla no disponible."
MODES = {"setup-tor": 1, "setup-vpn": 2, "setup-local": 3}
SETUP_TAGS = ("setup-title", "setup-intro", "setup-choose", "setup-modes", "setup-tor", "setup-tor-desc",
              "setup-vpn", "setup-vpn-desc", "setup-local", "setup-local-desc", "setup-limits", "setup-continue")
JAVA_IDS = {"setup-tor": "setup_tor", "setup-vpn": "setup_vpn", "setup-local": "setup_local",
            "setup-continue": "setup_continue"}
MESH_RE = re.compile(r"^\d+ contactos verificados\. ")


class Checks:
    def __init__(self) -> None:
        self.results: list[dict] = []

    def check(self, name: str, ok: bool, detail: str = "") -> bool:
        self.results.append({"check": name, "ok": bool(ok), "detail": detail})
        print(f"   {'ok   ' if ok else 'FALLA'} {name}" + (f" — {detail}" if detail and not ok else ""), flush=True)
        return ok


def poll(fn, timeout: float, step: float = 0.3):
    t0 = time.time()
    v = fn()
    while not v and time.time() - t0 < timeout:
        time.sleep(step)
        v = fn()
    return v


def resumed(dev: Device) -> str:
    out = dev.sh("dumpsys activity activities")
    m = re.search(r"(?:mResumedActivity|topResumedActivity)[=:].*? ([\w.]+)/", out)
    return m.group(1) if m else ""


def consent_dialogs(dev: Device) -> int:
    """Diálogos de consentimiento VPN abiertos (uno por petición)."""
    out = dev.sh("dumpsys activity activities")
    return len(re.findall(r"\* ActivityRecord\{[^}]* com\.android\.vpndialogs/\.ConfirmDialog", out))


def deny_all_consent(dev: Device) -> int:
    """Rechaza con «Cancelar» todas las peticiones abiertas; cuántas había."""
    n = 0
    for _ in range(12):
        if resumed(dev) != CONSENT:
            break
        dev.a11y_click("android:id/button2")
        n += 1
        time.sleep(1.0)
    return n


def dialog_button(dev: Device, rid: str) -> tuple[int, int] | None:
    """Centro de un botón del diálogo de consentimiento (antes de capturar:
    el driver no atiende dos órdenes a la vez)."""
    for n in dev.dump():
        if n.get("res") == rid:
            l, t, r, b = n["bounds"]
            return (l + r) // 2, (t + b) // 2
    return None


def set_mode_lines(dev: Device) -> list[tuple[int, int, int]]:
    out = dev.adb("logcat", "-d", "-s", "UnboundControl:I")
    return [tuple(map(int, m.groups())) for m in re.finditer(r"setMode modo=(-?\d+) uid=(\d+) resultado=(-?\d+)", out)]


def uid_of(dev: Device, package: str) -> int:
    m = re.search(rf"package:{re.escape(package)} uid:(\d+)", dev.sh(f"pm list packages -U {package}"))
    return int(m.group(1)) if m else -1


def toasts(evs: list[dict], package: str) -> list[str]:
    out = []
    for e in evs:
        if e["type"] == TOAST_EVENT and e.get("pkg") == package:
            t = e["text"][1:-1]
            # Desde Android 12 el sistema añade el nombre de la app con icono propio.
            out.append(t.split(", ")[0] if t.startswith(NEEDS_CONSENT) else t)
    return out


class Screen:
    def __init__(self, dev: Device, name: str):
        self.dev, self.name = dev, name
        self.v: Variant = VARIANTS["status"][name]

    def nodes(self) -> list[dict]:
        return self.dev.dump()

    def res(self, tag: str) -> str:
        return f"{self.v.package}:id/{JAVA_IDS[tag]}" if self.name == "java" else tag

    def node(self, tag: str, nodes: list[dict] | None = None) -> dict | None:
        r = self.res(tag)
        return next((n for n in (nodes or self.nodes()) if n.get("res") == r), None)

    def in_setup(self, nodes: list[dict] | None = None) -> bool:
        return any(n.get("text") == SETUP_TITLE for n in (nodes or self.nodes()))

    def in_main(self, nodes: list[dict] | None = None) -> bool:
        nodes = nodes or self.nodes()
        want = f"{self.v.package}:id/status_label" if self.name == "java" else "state"
        return any(n.get("res") == want for n in nodes)

    def texts(self) -> list[str]:
        """Textos visibles del asistente, en orden, como los lee una persona."""
        return [n["text"] for n in self.nodes() if n.get("text") and n.get("visible", True)
                and n.get("pkg", self.v.package) == self.v.package and n.get("text") != "Estado (Compose)"]

    def checked(self) -> str | None:
        nodes = self.nodes()
        if self.name == "java":
            return next((t for t in MODES if (self.node(t, nodes) or {}).get("checked")), None)
        s = tagged(nodes, self.dev.density())
        return next((t for t in MODES if s.get(t, {}).get("checked")), None)

    def center(self, tag: str) -> tuple[int, int]:
        prev = None
        for _ in range(10):
            n = self.node(tag)
            cur = n["bounds"] if n else None
            if cur is not None and cur == prev:
                l, t, r, b = cur
                return (l + r) // 2, (t + b) // 2
            prev = cur
            time.sleep(0.4)
        raise KeyError(f"{self.name}: no está {tag}")

    def scroll_to(self, tag: str) -> None:
        w, h = self.dev.screen_px()
        for _ in range(4):
            n = self.node(tag)
            if n is not None and n.get("visible", True) and n["bounds"][3] < h - 150:
                return
            self.dev.swipe(w // 2, int(h * 0.75), int(h * 0.3), 300)
            time.sleep(0.8)

    def mesh(self) -> tuple[str | None, bool | None]:
        """(resumen, botón activo) de la sección de malla."""
        nodes = self.nodes()
        if self.name == "java":
            text = next((n["text"] for n in nodes if n.get("text")
                         and (MESH_RE.match(n["text"]) or n["text"] == MESH_UNAVAILABLE)), None)
            btn = next((n for n in nodes if n.get("text") == MESH_OPEN), None)
            return text, (btn or {}).get("enabled")
        s = tagged(nodes, self.dev.density())
        return s.get("mesh-summary", {}).get("text"), s.get("mesh-open", {}).get("enabled")

    def mesh_button(self) -> tuple[int, int] | None:
        for n in self.nodes():
            if (n.get("res") == "mesh-open" or (self.name == "java" and n.get("text") == MESH_OPEN
                                                and "Button" in (n.get("class") or ""))):
                l, t, r, b = n["bounds"]
                return (l + r) // 2, (t + b) // 2
        return None


def gfx_reset(dev: Device, pkg: str) -> None:
    dev.sh(f"dumpsys gfxinfo {pkg} reset", check=False)


def pss_kb(dev: Device, package: str) -> int | None:
    m = re.search(r"TOTAL PSS:\s+(\d+)", dev.sh(f"dumpsys meminfo {package}", check=False))
    return int(m.group(1)) if m else None


def run_variant(dev: Device, s: Screen, c: Checks, target: str, rec: dict) -> None:
    name = s.name
    print(f"== {name}", flush=True)
    dev.set_setup_done(s.v.package, False)
    out = dev.start(s.v)
    rec["cold_ms"] = int(out.get("TotalTime", "0") or 0)
    c.check(f"{name}: abre el asistente", bool(poll(s.in_setup, 8)))
    time.sleep(0.8)
    rec["texts"] = s.texts()
    rec["checked_initial"] = s.checked()
    c.check(f"{name}: Tor marcado al empezar", rec["checked_initial"] == "setup-tor", str(rec["checked_initial"]))
    if name != "java":
        rec["sem"] = {k: v for k, v in tagged(s.nodes(), dev.density()).items() if k in SETUP_TAGS}
    rec["pss_setup"] = pss_kb(dev, s.v.package)

    # 2. Elegir y rotar.
    x, y = s.center(target)
    dev.tap(x, y)
    c.check(f"{name}: marca la opción elegida", bool(poll(lambda: s.checked() == target, 4)), str(s.checked()))
    dev.rotate(1)
    time.sleep(2.0)
    poll(s.in_setup, 6)
    # En horizontal la opción puede quedar por debajo del borde.
    s.scroll_to(target)
    rot = poll(s.checked, 6)
    dev.rotate(0)
    time.sleep(2.0)
    s.scroll_to(target)
    back = poll(s.checked, 6)
    c.check(f"{name}: la elección sobrevive a la rotación (ida y vuelta)", rot == back == target, f"{rot} / {back}")
    rec["checked_rotated"] = [rot, back]

    # 3. Dos toques en «Continuar» y rechazar.
    dev.sh(f"appops set {TUNNEL} ACTIVATE_VPN ignore")
    dev.adb("logcat", "-c")
    s.scroll_to("setup-continue")
    x, y = s.center("setup-continue")
    dev.sh(f"input tap {x} {y} && input tap {x} {y}")
    opened = poll(lambda: resumed(dev) == CONSENT, 8)
    c.check(f"{name}: «Continuar» abre el consentimiento VPN del sistema", bool(opened), resumed(dev))
    time.sleep(1.5)
    rec["consent_dialogs_after_double_tap"] = consent_dialogs(dev)
    # Si hay más de una petición, las de encima se rechazan antes; el aviso
    # de la última se captura.
    for _ in range(max(0, rec["consent_dialogs_after_double_tap"] - 1)):
        dev.a11y_click("android:id/button2")
        time.sleep(1.2)
    xy = dialog_button(dev, "android:id/button2")
    evs = dev.events_during(lambda: xy and dev.tap(*xy), ms=6000) if xy else []
    rec["deny_toasts"] = toasts(evs, s.v.package)
    deny_all_consent(dev)
    c.check(f"{name}: rechazarlo avisa «{NEEDS_CONSENT}»", NEEDS_CONSENT in rec["deny_toasts"], str(rec["deny_toasts"]))
    c.check(f"{name}: rechazarlo deja el asistente", bool(poll(s.in_setup, 5)))
    uid = uid_of(dev, s.v.package)
    c.check(f"{name}: rechazarlo no cambia el modo", not [m for m in set_mode_lines(dev) if m[1] == uid])

    # 4. Aceptar.
    dev.sh(f"appops set {TUNNEL} ACTIVATE_VPN ignore")
    dev.adb("logcat", "-c")
    x, y = s.center("setup-continue")
    dev.tap(x, y)
    c.check(f"{name}: el consentimiento vuelve a abrirse", bool(poll(lambda: resumed(dev) == CONSENT, 8)))
    time.sleep(1.0)
    xy = dialog_button(dev, "android:id/button1")
    t0 = time.time()
    evs = dev.events_during(lambda: xy and dev.tap(*xy), ms=6000) if xy else []
    rec["accept_toasts"] = toasts(evs, s.v.package)
    main_ok = poll(s.in_main, 10)
    rec["accept_to_main_s"] = round(time.time() - t0, 2)
    lines = [m for m in set_mode_lines(dev) if m[1] == uid]
    rec["set_mode"] = lines
    c.check(f"{name}: aceptar pide un solo setMode del modo elegido", len(lines) == 1 and lines[0][0] == MODES[target],
            str(lines))
    c.check(f"{name}: y abre Ajustes", bool(main_ok))
    dev.sh(f"am force-stop {s.v.package}")
    dev.start(s.v)
    c.check(f"{name}: al volver ya no hay asistente", bool(poll(s.in_main, 8)) and not s.in_setup())

    # 5. Malla local.
    time.sleep(4.0)
    s.scroll_to("mesh-open" if name != "java" else "setup-continue")
    if name == "java":
        w, h = dev.screen_px()
        for _ in range(3):
            dev.swipe(w // 2, int(h * 0.75), int(h * 0.3), 300)
            time.sleep(0.8)
    summary, enabled = poll(lambda: (lambda m: m if m[0] and m[0] != MESH_UNAVAILABLE else None)(s.mesh()), 8) \
        or s.mesh()
    rec["mesh_summary"], rec["mesh_enabled"] = summary, enabled
    c.check(f"{name}: resumen de la malla", bool(summary and MESH_RE.match(summary)), str(summary))
    c.check(f"{name}: «{MESH_OPEN}» activo", enabled is True, str(enabled))
    xy = s.mesh_button()
    if xy:
        dev.tap(*xy)
        c.check(f"{name}: abre la app de mensajes locales", bool(poll(lambda: resumed(dev) == MESH, 6)), resumed(dev))
        dev.sh(f"am force-stop {MESH}")
    else:
        c.check(f"{name}: abre la app de mensajes locales", False, "sin botón")


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--serial", default="emulator-5570")
    ap.add_argument("--variants", default="compose,java,rust")
    a = ap.parse_args()
    dev = Device(a.serial)
    c = Checks()
    names = a.variants.split(",")
    screens = {n: Screen(dev, n) for n in names}
    for s in screens.values():
        if dev.sh(f"pm path {s.v.package}", check=False).strip() == "":
            print(f"falta {s.v.package}")
            return 2
    for pkg in (TUNNEL, MESH):
        if dev.sh(f"pm path {pkg}", check=False).strip() == "":
            print(f"falta {pkg}")
            return 2
    dev.sh(f"pm enable {TUNNEL}", check=False)
    dev.rotate(0)
    consent_before = dev.sh(f"appops get {TUNNEL} ACTIVATE_VPN", check=False).split(":")[-1].split(";")[0].strip()
    deny_all_consent(dev)
    # Modo de partida, leído en la app Java con el asistente hecho.
    j = Screen(dev, "java")
    dev.set_setup_done(j.v.package, True)
    dev.start(j.v)
    poll(j.in_main, 8)
    time.sleep(3)
    start_mode = next((k for k, rid in {"mode-tor": 1, "mode-vpn": 2, "mode-local": 3, "mode-block": 0}.items()
                       if any(n.get("res") == f"{j.v.package}:id/{k.replace('-', '_')}" and n.get("checked")
                              for n in j.nodes())), None)
    start_num = {"mode-tor": 1, "mode-vpn": 2, "mode-local": 3, "mode-block": 0}.get(start_mode, 0)
    target = "setup-local" if start_num != 3 else "setup-tor"
    print(f"modo de partida {start_mode}; el asistente elegirá {target}", flush=True)

    records: dict[str, dict] = {}
    try:
        for n in names:
            records[n] = {}
            try:
                run_variant(dev, screens[n], c, target, records[n])
            except Exception as e:  # noqa: BLE001
                c.check(f"{n}: la prueba termina", False, repr(e))
                dev.rotate(0)
                deny_all_consent(dev)
    finally:
        # Volver al modo de partida desde la app Java (sin confirmación en
        # Java hace falta pasar por el diálogo).
        dev.sh(f"appops set {TUNNEL} ACTIVATE_VPN allow")
        for s in screens.values():
            dev.set_setup_done(s.v.package, True)
        restore_mode(dev, j, start_mode)
        if consent_before in ("allow", "ignore", "deny", "default"):
            dev.sh(f"appops set {TUNNEL} ACTIVATE_VPN {consent_before}", check=False)

    print("== comparación", flush=True)
    if "rust" in records:
        B = records["rust"]
        for o in (n for n in names if n != "rust"):
            O = dict(records[o])
            # A' lleva el nombre de la app en su barra de acción; A y B, sin barra.
            O["texts"] = [t for t in O.get("texts", []) if t != "Unbound"] if o == "java" else O.get("texts")
            c.check(f"rust = {o}: textos del asistente", B.get("texts") == O.get("texts"),
                    f"solo rust {[t for t in B.get('texts', []) if t not in O.get('texts', [])]} · "
                    f"solo {o} {[t for t in O.get('texts', []) if t not in B.get('texts', [])]}")
            for k in ("checked_initial", "checked_rotated", "deny_toasts", "accept_toasts", "mesh_enabled",
                      "consent_dialogs_after_double_tap"):
                c.check(f"rust = {o}: {k}", B.get(k) == O.get(k), f"{B.get(k)!r} ≠ {O.get(k)!r}")
            c.check(f"rust = {o}: resumen de la malla", B.get("mesh_summary") == O.get("mesh_summary"),
                    f"{B.get('mesh_summary')!r} ≠ {O.get('mesh_summary')!r}")
        if "compose" in records:
            A = records["compose"]
            behaviour, geometry = compare(A.get("sem", {}), B.get("sem", {}))
            c.check("rust = compose: semántica del asistente", not behaviour, "; ".join(behaviour))
            c.check("rust = compose: geometría del asistente (±2 dp)", not geometry, "; ".join(geometry))
            c.check("rust = compose: un solo consentimiento con dos toques",
                    A.get("consent_dialogs_after_double_tap") == B.get("consent_dialogs_after_double_tap") == 1,
                    f"A={A.get('consent_dialogs_after_double_tap')} B={B.get('consent_dialogs_after_double_tap')}")

    print("== medidas", flush=True)
    for n, r in records.items():
        print(f"   {n}: arranque {r.get('cold_ms')} ms · PSS asistente {r.get('pss_setup')} kB · "
              f"aceptar → Ajustes {r.get('accept_to_main_s')} s · consentimientos con dos toques "
              f"{r.get('consent_dialogs_after_double_tap')}", flush=True)

    ok = sum(r["ok"] for r in c.results)
    stamp = dt.datetime.now(dt.timezone.utc).strftime("%Y%m%dT%H%M%SZ")
    out = REPO / "tests/ui/results" / f"e2e-setup-{stamp}.json"
    out.write_text(json.dumps({"checks": c.results, "records": records, "start_mode": start_mode},
                              ensure_ascii=False, indent=1))
    print(f"== {ok}/{len(c.results)} comprobaciones · {out.relative_to(REPO)}", flush=True)
    return 0 if ok == len(c.results) else 1


def restore_mode(dev: Device, j: Screen, mode_tag: str | None) -> None:
    """Deja el túnel en el modo de partida con la app Java: tocar la opción y
    confirmar."""
    if mode_tag is None:
        return
    dev.sh(f"am force-stop {j.v.package}")
    dev.start(j.v)
    poll(j.in_main, 8)
    time.sleep(3)
    rid = f"{j.v.package}:id/{mode_tag.replace('-', '_')}"
    n = next((n for n in j.nodes() if n.get("res") == rid), None)
    if n is None or n.get("checked"):
        return
    l, t, r, b = n["bounds"]
    dev.tap((l + r) // 2, (t + b) // 2)
    if poll(lambda: any(x.get("res") == "android:id/button1" for x in j.nodes()), 5):
        dev.a11y_click("android:id/button1")
        time.sleep(2)


if __name__ == "__main__":
    sys.exit(main())
