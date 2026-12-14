#!/usr/bin/env python3
"""E2E de APP-6 (cambio de modo con confirmación) en el emulador.

Compara la pantalla en Rust (B) con la referencia en Compose + Material 3 (A)
y con la pantalla Java actual (A'), contra el servicio de túnel real, y
comprueba la regla de §25: el modo solo cambia tras confirmarlo, con
exactamente un `setMode` por confirmación (lo cuenta el registro de auditoría
del túnel, `UnboundControl`).

1. Pantalla: opciones de modo, clave del equipo y botón de ajustes VPN con la
   misma semántica y geometría que A, y los mismos textos que A'.
2. Diálogo: ventana propia, panel anunciado, título, texto y botones con la
   semántica y la geometría de `AlertDialog` de Material 3; textos de A'.
3. Cerrar sin cambiar nada: «Cancelar», atrás y un toque fuera del diálogo.
   Ningún `setMode`.
4. El diálogo sobrevive a la rotación y a la muerte del proceso (A y B; A'
   usa un AlertDialog sin estado guardado y no se compara aquí).
5. Confirmar sin consentimiento VPN: un `setMode` (NEEDS_CONSENT) y se abre la
   petición de consentimiento del sistema, en las tres variantes.
6. Confirmar con consentimiento: un `setMode` (OK) y la opción marcada pasa
   al modo nuevo cuando lo informa el servicio. Dos toques seguidos sobre
   «Cambiar»: sigue siendo un solo `setMode`.
7. VPN sin configuración: un `setMode` (NOT_CONFIGURED) y el aviso de la app
   Java, como `Toast` largo.
8. Clave del equipo: tocarla la copia y muestra «Clave copiada».
9. Medidas (informativas): fotogramas al abrir y cerrar el diálogo y memoria
   con el diálogo abierto, A frente a B.

Uso: python3 tests/ui/e2e_mode.py --serial emulator-5570
Requiere instalados el túnel, A (status-compose), A' (apps/settings), B
(apps/ui-settings), el driver y el lector de pruebas.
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
UNVERIFIED = "Sin verificar"
MODES = {"mode-tor": 1, "mode-vpn": 2, "mode-local": 3, "mode-block": 0}
TAG_OF = {v: k for k, v in MODES.items()}
JAVA_MODE_IDS = {"mode-tor": "mode_tor", "mode-vpn": "mode_vpn", "mode-local": "mode_local", "mode-block": "mode_block"}
CONFIRM_MSG = ("El tráfico quedará bloqueado mientras se conecta y verifica el nuevo modo. "
               "Nunca se cambia de modo sin tu confirmación.")
NOT_CONFIGURED = "Modo guardado, pero sin configuración VPN: el tráfico sigue bloqueado."
COPIED = "Clave copiada"
CONSENT = "com.android.vpndialogs"
DIALOG_TAGS = ("dialog-title", "dialog-text", "confirm", "dismiss")
SCREEN_TAGS = ("modes", "mode-tor", "mode-vpn", "mode-local", "mode-block", "import", "key-title", "device-key",
               "open-vpn")
TOAST_EVENT = 64  # TYPE_NOTIFICATION_STATE_CHANGED
WINDOW_EVENT = 32  # TYPE_WINDOW_STATE_CHANGED


class Checks:
    def __init__(self) -> None:
        self.results: list[dict] = []

    def check(self, name: str, ok: bool, detail: str = "") -> bool:
        self.results.append({"check": name, "ok": bool(ok), "detail": detail})
        print(f"   {'ok   ' if ok else 'FALLA'} {name}" + (f" — {detail}" if detail and not ok else ""))
        return ok


def poll(fn, timeout: float, step: float = 0.3):
    t0 = time.time()
    v = fn()
    while not v and time.time() - t0 < timeout:
        time.sleep(step)
        v = fn()
    return v


class Screen:
    """Una variante en pantalla: A (compose), B (rust) o A' (java)."""

    def __init__(self, dev: Device, name: str):
        self.dev, self.name = dev, name
        self.v: Variant = VARIANTS["status"][name]

    # Estado visible ---------------------------------------------------------

    def sem(self) -> dict[str, dict]:
        return tagged(self.dev.dump(), self.dev.density())

    def nodes(self) -> list[dict]:
        return self.dev.dump()

    def checked(self) -> str | None:
        """Etiqueta (mode-*) de la opción marcada."""
        if self.name == "java":
            by = {n.get("res"): n for n in self.nodes()}
            return next((t for t, rid in JAVA_MODE_IDS.items()
                         if by.get(f"{self.v.package}:id/{rid}", {}).get("checked")), None)
        s = self.sem()
        return next((t for t in MODES if s.get(t, {}).get("checked")), None)

    def verified(self) -> bool:
        if self.name == "java":
            by = {n.get("res"): n for n in self.nodes()}
            st = by.get(f"{self.v.package}:id/status_label", {}).get("text")
            return bool(st) and st != UNVERIFIED and self.checked() is not None
        s = self.sem()
        return s.get("state", {}).get("text") not in (None, UNVERIFIED) and "modes" in s

    def dialog_open(self) -> bool:
        """La ventana activa es el diálogo (es modal: la de la actividad deja
        de ser interactiva y no se lista)."""
        res = {n.get("res") for n in self.nodes()}
        return ("android:id/button1" in res) if self.name == "java" else ("confirm" in res)

    def dialog(self) -> dict[str, str | None]:
        """Título, texto y botones del diálogo, como los lee una persona."""
        nodes = self.nodes()
        if self.name == "java":
            by = {n.get("res"): n for n in nodes}
            g = lambda rid: (by.get(f"android:id/{rid}") or {}).get("text")  # noqa: E731
            return {"dialog-title": g("alertTitle"), "dialog-text": g("message"),
                    "confirm": g("button1"), "dismiss": g("button2")}
        s = tagged(nodes, self.dev.density())
        return {t: s.get(t, {}).get("text") for t in DIALOG_TAGS}

    def center(self, tag: str) -> tuple[int, int]:
        """Centro del nodo cuando deja de moverse: tras un cambio de estado la
        pantalla puede recolocarse (aparece o desaparece un aviso) y un toque
        con las coordenadas viejas caería en otra opción."""
        res = tag if self.name != "java" else f"{self.v.package}:id/{JAVA_MODE_IDS.get(tag, tag)}"

        def bounds():
            return next((n["bounds"] for n in self.nodes() if n.get("res") == res), None)

        prev = bounds()
        for _ in range(8):
            time.sleep(0.5)
            cur = bounds()
            if cur is not None and cur == prev:
                l, t, r, b = cur
                return (l + r) // 2, (t + b) // 2
            prev = cur
        raise KeyError(f"{self.name}: no está {tag} o no deja de moverse")

    def button(self, which: str) -> tuple[int, int]:
        """Centro de «Cambiar» (confirm) o «Cancelar» (dismiss)."""
        res = which if self.name != "java" else {"confirm": "android:id/button1", "dismiss": "android:id/button2"}[which]
        for n in self.nodes():
            if n.get("res") == res:
                l, t, r, b = n["bounds"]
                return (l + r) // 2, (t + b) // 2
        raise KeyError(f"{self.name}: no está {which}")

    # Acciones ---------------------------------------------------------------

    def open(self, fresh: bool = False) -> bool:
        if fresh:
            self.dev.sh(f"am force-stop {self.v.package}")
        self.dev.start(self.v)
        # Un diálogo que quedó abierto (estado guardado) se cierra antes.
        if self.dialog_open():
            self.dev.sh("input keyevent KEYCODE_BACK")
            poll(lambda: not self.dialog_open(), 5)
        return bool(poll(self.verified, 12))

    def outside(self) -> tuple[int, int]:
        """Un punto de la ventana de la app fuera de la del diálogo: debajo,
        al centro. A los lados no: con navegación por gestos, el borde de la
        pantalla es del gesto de atrás y el sistema se queda el toque."""
        l, t, r, b = self.dev.windows()[0]["bounds"]
        h = self.dev.screen_px()[1]
        y = b + (h - b) // 2 if h - b > 200 else t // 2 + int(self.dev.density() * 24)
        return (l + r) // 2, y

    def pick(self, tag: str) -> bool:
        """Toca la opción y espera el diálogo que pregunta por ese modo."""
        x, y = self.center(tag)
        self.dev.tap(x, y)
        if not poll(self.dialog_open, 5):
            return False
        return self.dialog()["dialog-title"] == f"¿Cambiar a {J_name(tag)}?"

    def press(self, which: str) -> bool:
        x, y = self.button(which)
        self.dev.tap(x, y)
        return bool(poll(lambda: not self.dialog_open(), 5))


def set_mode_lines(dev: Device) -> list[tuple[int, int, int]]:
    """(modo, uid, resultado) de cada `setMode` desde el último `logcat -c`."""
    out = dev.adb("logcat", "-d", "-s", "UnboundControl:I")
    return [tuple(map(int, m.groups())) for m in re.finditer(r"setMode modo=(-?\d+) uid=(\d+) resultado=(-?\d+)", out)]


def uid_of(dev: Device, package: str) -> int:
    m = re.search(rf"package:{re.escape(package)} uid:(\d+)", dev.sh(f"pm list packages -U {package}"))
    return int(m.group(1)) if m else -1


def resumed(dev: Device) -> str:
    out = dev.sh("dumpsys activity activities")
    m = re.search(r"(?:mResumedActivity|topResumedActivity)[=:].*? ([\w.]+)/", out)
    return m.group(1) if m else ""


def deny_consent(dev: Device) -> bool:
    """Rechaza las peticiones de consentimiento VPN abiertas con «Cancelar»
    (ConfirmDialog no se cierra con atrás)."""
    for _ in range(10):
        if resumed(dev) != CONSENT:
            return True
        dev.a11y_click("android:id/button2")
        time.sleep(1.0)
    return resumed(dev) != CONSENT


def toasts(evs: list[dict], package: str) -> list[str]:
    return [e["text"][1:-1] for e in evs if e["type"] == TOAST_EVENT and e.get("pkg") == package]


def toast_is(got: list[str], want: str) -> bool:
    """Un aviso con ese texto. Desde Android 12 el sistema dibuja el aviso y,
    si la app tiene icono propio (A'), añade su nombre al evento: «texto, App»."""
    return len(got) == 1 and (got[0] == want or got[0].startswith(want + ", "))


def to_end(dev: Device) -> None:
    """Desplaza la pantalla hasta el final: con el botón de importar y el
    aviso de VPN, la clave del equipo queda por debajo del borde."""
    w, h = dev.screen_px()
    for _ in range(2):
        dev.swipe(w // 2, int(h * 0.75), int(h * 0.3), 300)
        time.sleep(0.8)
    time.sleep(1.0)


def pane_titles(nodes: list[dict]) -> list[str]:
    return [n["paneTitle"] for n in nodes if n.get("paneTitle")]


def other(tag: str, *avoid: str) -> str:
    return next(t for t in ("mode-block", "mode-tor", "mode-local") if t != tag and t not in avoid)


def gfx(dev: Device, package: str) -> dict:
    out = dev.sh(f"dumpsys gfxinfo {package}")
    g = lambda pat: (re.search(pat, out) or [None, None])[1]  # noqa: E731
    return {"frames": g(r"Total frames rendered: (\d+)"), "janky": g(r"Janky frames: (\d+)"),
            "p50_ms": g(r"50th percentile: (\d+)ms"), "p90_ms": g(r"90th percentile: (\d+)ms"),
            "p99_ms": g(r"99th percentile: (\d+)ms")}


def pss_kb(dev: Device, package: str) -> int | None:
    m = re.search(r"TOTAL PSS:\s+(\d+)", dev.sh(f"dumpsys meminfo {package}"))
    if not m:
        m = re.search(r"^\s+TOTAL\s+(\d+)", dev.sh(f"dumpsys meminfo {package}"), re.M)
    return int(m.group(1)) if m else None


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--serial", default="emulator-5570")
    a = ap.parse_args()
    dev = Device(a.serial)
    c = Checks()
    report: dict = {"serial": a.serial}

    for v in VARIANTS["status"].values():
        if dev.sh(f"pm path {v.package}", check=False).strip() == "":
            print(f"falta {v.package}")
            return 2
    dev.sh(f"pm enable {TUNNEL}", check=False)
    java_pkg = VARIANTS["status"]["java"].package
    dev.sh(
        f"run-as {java_pkg} sh -c 'mkdir -p shared_prefs && printf "
        "\"<?xml version=\\\"1.0\\\" encoding=\\\"utf-8\\\" standalone=\\\"yes\\\" ?>"
        "<map><boolean name=\\\"setup_done\\\" value=\\\"true\\\" /></map>\" > shared_prefs/ui.xml'",
        check=False,
    )
    consent_before = dev.sh(f"appops get {TUNNEL} ACTIVATE_VPN", check=False).split(":")[-1].split(";")[0].strip()
    dev.sh(f"appops set {TUNNEL} ACTIVATE_VPN ignore")
    dev.rotate(0)
    # Una petición de consentimiento que quedó abierta se rechaza.
    if not deny_consent(dev):
        print("no se pudo cerrar la petición de consentimiento VPN")
        return 2
    A, B, J = Screen(dev, "compose"), Screen(dev, "rust"), Screen(dev, "java")
    uids = {s.name: uid_of(dev, s.v.package) for s in (A, B, J)}

    print("== 1. pantalla")
    for s in (J, A, B):
        c.check(f"{s.name}: estado verificado y opciones de modo", s.open(fresh=True))
    J.open()
    start_tag = J.checked()
    B.open()
    b_tag = B.checked()
    c.check("B marca el modo que marca A'", b_tag == start_tag, f"A'={start_tag} B={b_tag}")
    A.open()
    a_sem = {k: v for k, v in A.sem().items() if k in SCREEN_TAGS}
    B.open()
    b_sem = {k: v for k, v in B.sem().items() if k in SCREEN_TAGS}
    behaviour, geometry = compare(a_sem, b_sem)
    c.check("pantalla: semántica igual a Compose", not behaviour, "; ".join(behaviour))
    c.check("pantalla: geometría igual a Compose (±2 dp)", not geometry, "; ".join(geometry))
    # El final de la pantalla (importar y clave del equipo) puede quedar por
    # debajo del borde: se compara también desplazada hasta el final.
    END_TAGS = ("import", "key-title", "device-key")
    A.open()
    to_end(dev)
    a_end = {k: v for k, v in A.sem().items() if k in END_TAGS}
    B.open()
    to_end(dev)
    b_end = {k: v for k, v in B.sem().items() if k in END_TAGS}
    behaviour, geometry = compare(a_end, b_end)
    c.check("final de la pantalla: semántica igual a Compose", "device-key" in a_end and not behaviour,
            "; ".join(behaviour) or str(sorted(a_end)))
    c.check("final de la pantalla: geometría igual a Compose (±2 dp)", not geometry, "; ".join(geometry))
    J.open()
    to_end(dev)
    j_key = next((n.get("text") for n in J.nodes() if n.get("res") == f"{java_pkg}:id/device_key"), None)
    jby = {n.get("res"): n for n in J.nodes()} if J.open(fresh=True) else {}
    c.check("clave del equipo igual a A'", b_end.get("device-key", {}).get("text") == j_key,
            f"A'={j_key!r} B={b_end.get('device-key', {}).get('text')!r}")
    j_texts = {t: (jby.get(f"{java_pkg}:id/{rid}") or {}).get("text") for t, rid in JAVA_MODE_IDS.items()}
    c.check("textos de las opciones iguales a A'", all(b_sem.get(t, {}).get("text") == j_texts[t] for t in MODES),
            f"A'={j_texts}")
    j_vpn = f"{java_pkg}:id/open_vpn_settings" in jby and jby[f"{java_pkg}:id/open_vpn_settings"].get("visible")
    c.check("botón «Abrir ajustes de VPN» con la misma visibilidad que A'", bool(j_vpn) == ("open-vpn" in b_sem),
            f"A'={bool(j_vpn)} B={'open-vpn' in b_sem}")
    report["screen"] = {"compose": a_sem, "rust": b_sem}

    print("== 2. diálogo")
    target = other(start_tag or "mode-block")
    dialogs, panes, windows, announced = {}, {}, {}, {}
    for s in (A, B, J):
        s.open()
        # Durante la captura solo se toca: otra orden del driver la cortaría.
        x, y = s.center(target)
        with dev.screen_reader():
            evs = dev.events_during(lambda: dev.tap(x, y), 4000)
        c.check(f"{s.name}: el diálogo se abre", bool(poll(s.dialog_open, 5)))
        nodes = s.nodes()
        dialogs[s.name] = s.dialog()
        panes[s.name] = pane_titles(nodes)
        w = dev.windows()
        windows[s.name] = w
        sw, sh = dev.screen_px()
        c.check(f"{s.name}: en su propia ventana, más pequeña que la pantalla",
                len(w) == 1 and w[0]["focused"] and w[0]["bounds"] != [0, 0, sw, sh], str(w))
        announced[s.name] = [e["text"] for e in evs if e["type"] == WINDOW_EVENT and e.get("pkg") == s.v.package]
        if s is not J:
            report.setdefault("dialog_sem", {})[s.name] = {k: v for k, v in tagged(nodes, dev.density()).items()
                                                           if k in DIALOG_TAGS}
        s.press("dismiss")
    want = {"dialog-title": f"¿Cambiar a {J_name(target)}?", "dialog-text": CONFIRM_MSG,
            "confirm": "Cambiar", "dismiss": "Cancelar"}
    c.check("B: textos del diálogo", dialogs["rust"] == want, json.dumps(dialogs["rust"], ensure_ascii=False))
    c.check("B: mismos textos que A'", {k: (v or "").lower() for k, v in dialogs["rust"].items()}
            == {k: (v or "").lower() for k, v in dialogs["java"].items()}, json.dumps(dialogs["java"], ensure_ascii=False))
    behaviour, geometry = compare(report["dialog_sem"]["compose"], report["dialog_sem"]["rust"])
    c.check("diálogo: semántica igual a Compose", not behaviour, "; ".join(behaviour))
    c.check("diálogo: geometría igual a Compose (±2 dp)", not geometry, "; ".join(geometry))
    c.check("diálogo: título del panel igual a Compose", panes["rust"] == panes["compose"] and bool(panes["rust"]),
            f"A={panes['compose']} B={panes['rust']}")
    dens = dev.density()
    wa = [round(x / dens, 1) for x in windows["compose"][0]["bounds"]]
    wb = [round(x / dens, 1) for x in windows["rust"][0]["bounds"]]
    c.check("ventana del diálogo con los límites de Compose (±2 dp)",
            max(abs(x - y) for x, y in zip(wa, wb)) <= 2.0, f"A={wa} B={wb}")
    # Mismos anuncios; el orden del aviso de panel frente a los de la ventana
    # cambia de una ejecución a otra en las dos variantes y se registra aparte.
    c.check("diálogo: anuncios del lector iguales a Compose", sorted(announced["rust"]) == sorted(announced["compose"]),
            f"A={announced['compose']} B={announced['rust']}")
    if announced["rust"] != announced["compose"]:
        print(f"   orden de anuncios (informativo): A={announced['compose']} B={announced['rust']}")
    report["dialog"] = {"texts": dialogs, "panes": panes, "windows": windows, "announced": announced}

    print("== 3. cerrar sin cambiar nada")
    for s in (A, B, J):
        s.open()
        dev.adb("logcat", "-c")
        before = s.checked()
        s.pick(target)
        c.check(f"{s.name}: «Cancelar» cierra", s.press("dismiss"))
        s.pick(target)
        dev.sh("input keyevent KEYCODE_BACK")
        c.check(f"{s.name}: atrás cierra", bool(poll(lambda: not s.dialog_open(), 5)))
        s.pick(target)
        # Dentro de la ventana de la app y fuera de la del diálogo (la barra
        # de estado es de otra ventana, y el margen transparente de la
        # ventana de un AlertDialog de la plataforma cuenta como dentro).
        dev.tap(*s.outside())
        c.check(f"{s.name}: un toque fuera cierra", bool(poll(lambda: not s.dialog_open(), 5)))
        c.check(f"{s.name}: sigue en la actividad", resumed(dev) == s.v.package, resumed(dev))
        c.check(f"{s.name}: ningún setMode", set_mode_lines(dev) == [], str(set_mode_lines(dev)))
        c.check(f"{s.name}: la opción marcada no cambia", s.checked() == before, f"{before} → {s.checked()}")

    print("== 4. el diálogo sobrevive a rotar y a la muerte del proceso")
    for s in (A, B):
        s.open()
        s.pick(target)
        title = s.dialog()["dialog-title"]
        dev.rotate(1)
        time.sleep(2.0)
        c.check(f"{s.name}: abierto tras rotar", bool(poll(s.dialog_open, 6)) and s.dialog()["dialog-title"] == title)
        dev.rotate(0)
        time.sleep(2.0)
        dev.sh("input keyevent KEYCODE_HOME")
        time.sleep(1.0)
        c.check(f"{s.name}: proceso eliminado en segundo plano", dev.kill_background(s.v.package))
        dev.start(s.v)
        ok = bool(poll(s.dialog_open, 8))
        c.check(f"{s.name}: abierto tras recrear el proceso", ok and s.dialog()["dialog-title"] == title,
                repr(s.dialog()["dialog-title"]) if ok else "sin diálogo")
        if ok:
            s.press("dismiss")

    print("== 5. confirmar sin consentimiento VPN")
    for s in (A, B, J):
        s.open()
        dev.adb("logcat", "-c")
        s.pick(target)
        s.press("confirm")
        consent = poll(lambda: resumed(dev) == CONSENT, 8)
        lines = poll(lambda: set_mode_lines(dev), 5) or []
        c.check(f"{s.name}: un setMode NEEDS_CONSENT", lines == [(MODES[target], uids[s.name], 1)], str(lines))
        c.check(f"{s.name}: abre la petición de consentimiento", bool(consent), resumed(dev))
        c.check(f"{s.name}: la petición se rechaza con «Cancelar»", deny_consent(dev))

    print("== 6. confirmar con consentimiento")
    dev.sh(f"appops set {TUNNEL} ACTIVATE_VPN allow")
    current = start_tag or "mode-block"
    for s in (B, A, J):
        s.open()
        nxt = other(current, "mode-local")
        dev.adb("logcat", "-c")
        s.pick(nxt)
        s.press("confirm")
        lines = poll(lambda: set_mode_lines(dev), 5) or []
        c.check(f"{s.name}: un setMode OK hacia {nxt}", lines == [(MODES[nxt], uids[s.name], 0)], str(lines))
        moved = poll(lambda: s.checked() == nxt, 15)
        c.check(f"{s.name}: la opción marcada pasa a {nxt}", bool(moved), str(s.checked()))
        current = nxt
        # Dos toques seguidos sobre «Cambiar»: un solo cambio.
        current = s.checked() or current
        back = other(current, "mode-local")
        dev.adb("logcat", "-c")
        if not c.check(f"{s.name}: el diálogo se abre para volver a {back}", s.pick(back)):
            continue
        x, y = s.button("confirm")
        dev.sh(f"input tap {x} {y}; input tap {x} {y}")
        poll(lambda: s.checked() == back, 15)
        time.sleep(1.0)
        lines = set_mode_lines(dev)
        c.check(f"{s.name}: dos toques sobre «Cambiar», un setMode", len(lines) == 1, str(lines))
        current = s.checked() or back

    print("== 7. VPN sin configuración")
    for s in (B, A, J):
        s.open()
        dev.adb("logcat", "-c")
        s.pick("mode-vpn")
        mark = time.time()
        x, y = s.button("confirm")
        evs = dev.events_during(lambda: dev.tap(x, y), 4000)
        lines = set_mode_lines(dev)
        t = toasts(evs, s.v.package)
        c.check(f"{s.name}: aviso de VPN sin configurar", toast_is(t, NOT_CONFIGURED), f"{t} ({time.time() - mark:.1f} s)")
        # events_during borra el registro: el setMode se cuenta en la captura.
        c.check(f"{s.name}: un setMode NOT_CONFIGURED", lines in ([], [(2, uids[s.name], 2)]), str(lines))
        poll(lambda: s.checked() == "mode-vpn", 10)
        dev.adb("logcat", "-c")
        s.pick(current)
        s.press("confirm")
        c.check(f"{s.name}: vuelve a {current}", bool(poll(lambda: s.checked() == current, 15)), str(s.checked()))

    print("== 8. clave del equipo")
    for s in (B, A, J):
        s.open()
        key_tag = "device-key" if s is not J else f"{java_pkg}:id/device_key"

        def key_node() -> dict | None:
            n = next((n for n in s.nodes() if n.get("res") == key_tag), None)
            return n if n and len(n.get("text") or "") > 2 else None

        to_end(dev)
        # La clave llega en su propia lectura del servicio: sin ella («—»)
        # tocar no copia nada, en ninguna variante.
        n = poll(key_node, 8)
        if not c.check(f"{s.name}: la clave del equipo se muestra", bool(n)):
            continue
        l, t, r, b_ = n["bounds"]
        x, y = (l + r) // 2, (t + b_) // 2
        evs = dev.events_during(lambda: dev.tap(x, y), 3000)
        got = toasts(evs, s.v.package)
        c.check(f"{s.name}: tocar la clave muestra «{COPIED}»", toast_is(got, COPIED),
                f"{got}; eventos: {[(e['type'], e.get('pkg')) for e in evs][:12]}")
        # Android 13+ muestra unos segundos la barra del portapapeles abajo;
        # el toque de la variante siguiente caería en ella.
        time.sleep(8.0)

    print("== 9. medidas (informativas)")
    perf = {}
    for s in (A, B):
        s.open(fresh=True)
        time.sleep(2.0)
        dev.sh(f"dumpsys gfxinfo {s.v.package} reset")
        for _ in range(5):
            s.pick(target)
            s.press("dismiss")
        frames = gfx(dev, s.v.package)
        s.pick(target)
        time.sleep(2.0)
        perf[s.name] = {"gfx_5_cycles": frames, "pss_kb_dialog_open": pss_kb(dev, s.v.package)}
        s.press("dismiss")
        print(f"   {s.name}: {perf[s.name]}")
    report["perf"] = perf

    # Deja el túnel como estaba.
    J.open()
    if start_tag and J.checked() != start_tag:
        J.pick(start_tag)
        J.press("confirm")
        poll(lambda: J.checked() == start_tag, 15)
    dev.sh(f"appops set {TUNNEL} ACTIVATE_VPN {consent_before or 'default'}", check=False)

    failed = [r for r in c.results if not r["ok"]]
    out = REPO / "tests/ui/results"
    out.mkdir(parents=True, exist_ok=True)
    path = out / f"e2e-mode-{dt.datetime.now():%Y%m%d-%H%M%S}.json"
    path.write_text(json.dumps({"checks": c.results, **report}, ensure_ascii=False, indent=2))
    print(f"== {len(c.results) - len(failed)}/{len(c.results)} comprobaciones → {path}")
    return 1 if failed else 0


def J_name(tag: str) -> str:  # noqa: N802
    return {"mode-tor": "Tor (recomendado)", "mode-vpn": "VPN rápida (WireGuard)", "mode-local": "Solo malla",
            "mode-block": "Bloquear todo"}[tag]


if __name__ == "__main__":
    sys.exit(main())
