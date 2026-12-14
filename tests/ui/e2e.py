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
        # Instantáneas que no se comparan entre variantes (p. ej. tras un
        # lanzamiento, cuya distancia depende del ritmo de los eventos).
        self.extra: dict[str, dict] = {}
        self.measures: dict[str, list[float]] = {}

    def check(self, name: str, ok: bool, detail: str = "") -> None:
        self.checks.append((name, bool(ok), detail))
        mark = "ok   " if ok else "FALLA"
        print(f"  [{self.v.name}] {mark} {name} {detail}")

    def snap(self, step: str, compare: bool = True) -> dict:
        nodes = self.dev.dump()
        s = tagged(nodes, self.density)
        (self.snapshots if compare else self.extra)[step] = s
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


TITLES = {"lang-es": "Aspecto", "lang-en": "Appearance", "lang-ar": "المظهر"}
GROUPS = {"theme-group": "theme-", "size-group": "size-", "lang-group": "lang-"}


def chosen(s: dict, prefix: str) -> list[str]:
    return sorted(t for t, n in s.items() if t.startswith(prefix) and n.get("checked") and not t.endswith("group"))


def luminance(rgb: tuple[int, int, int]) -> float:
    r, g, b = (c / 255 for c in rgb)
    return 0.2126 * r + 0.7152 * g + 0.0722 * b


def appearance_script(r: Run) -> None:
    """APP-2: tema, tamaño e idioma sobreviven a rotación y muerte del proceso."""
    d, v = r.dev, r.v
    d.sh(f"pm clear {v.package}")
    d.rotate(0)
    w_px, _ = d.screen_px()
    # Margen izquierdo, a media altura: fondo de la ventana (surface).
    probe = (round(6 * r.density), round(400 * r.density))

    def state(s: dict) -> tuple:
        return tuple(tuple(chosen(s, p)) for p in GROUPS.values())

    def settled(step: str, want: tuple) -> dict:
        s = wait_for(lambda: (lambda t: t if state(t) == want else None)(r.snap(step)), timeout=10)
        return s or r.snapshots[step]

    st = d.start(v)
    r.check("arranca", st.get("Status") == "ok", f"TotalTime={st.get('TotalTime')} ms")
    d.wait_idle(1.5)
    s = r.snap("inicio")
    langs = chosen(s, "lang-")
    r.check("una opción por grupo", all(len(chosen(s, p)) == 1 for p in GROUPS.values()), str(state(s)))
    r.check("valores por defecto", chosen(s, "theme-") == ["theme-system"] and chosen(s, "size-") == ["size-normal"], str(state(s)))
    r.check("idioma inicial = el del sistema", len(langs) == 1 and s.get("title", {}).get("text") == TITLES.get(langs[0]),
            f"{langs} {s.get('title', {}).get('text')!r}")
    for g in GROUPS:
        r.check(f"{g}: grupo de 3 opciones para TalkBack", (s.get(g) or {}).get("coll", "").startswith("3x1"), str((s.get(g) or {}).get("coll")))
    r.check("opción elegida anunciada en su posición", s.get("theme-system", {}).get("item") == "0,0 selected",
            str(s.get("theme-system", {}).get("item")))
    r.check("opciones como RadioButton", all(s.get(t, {}).get("role") == "radio" for t in ("theme-dark", "size-large", "lang-ar")))
    light = d.pixel(*probe)
    title_h = s["title"]["box_dp"][3]

    # Un toque físico y dos activaciones por accesibilidad (como TalkBack).
    x, y = r.center(s, "theme-dark")
    d.tap(x, y)
    time.sleep(0.6)
    r.check("ACTION_CLICK en «Muy grande»", d.a11y_click("size-larger"))
    time.sleep(0.6)
    # La escala se mide con el mismo idioma: otra escritura tiene otra fuente.
    s = settled("escala", (("theme-dark",), ("size-larger",), tuple(langs)))
    h1 = s["title"]["box_dp"][3]
    # Escala 1,3 no lineal (FontScaleConverterFactory): el título de 24 sp pasa
    # a 26,4 dp y su interlineado conserva la proporción, 32 → 35,2 dp.
    r.check("texto más grande con la escala no lineal de Android", abs(h1 - title_h * 26.4 / 24) <= 1,
            f"{title_h} → {h1} dp (esperado {title_h * 26.4 / 24:.1f})")
    r.check("la opción elegida no se ofrece para pulsar", not s.get("size-larger", {}).get("actionClick", True)
            and s.get("size-large", {}).get("actionClick", False))
    r.check("ACTION_CLICK en árabe", d.a11y_click("lang-ar"))
    want = (("theme-dark",), ("size-larger",), ("lang-ar",))
    s = settled("cambiado", want)
    r.check("las tres elecciones marcadas", state(s) == want, str(state(s)))
    r.check("textos en árabe", s.get("title", {}).get("text") == TITLES["lang-ar"], repr(s.get("title", {}).get("text")))
    x0, _, w0, h0 = s["title"]["box_dp"]
    screen_w = w_px / r.density
    r.check("de derecha a izquierda: el título termina en el margen derecho",
            abs((x0 + w0) - (screen_w - 24)) <= 2, f"x={x0} ancho={w0} pantalla={screen_w:.1f}")
    dark = d.pixel(*probe)
    r.check("tema oscuro aplicado", luminance(dark) < 0.2 < 0.8 < luminance(light), f"claro={light} oscuro={dark}")
    r.check("elección anunciada en su posición", s.get("theme-dark", {}).get("item") == "2,0 selected",
            str(s.get("theme-dark", {}).get("item")))

    d.rotate(1)
    time.sleep(2.5)
    s = r.snap("horizontal")
    # En horizontal no cabe todo: cada opción visible conserva su marca.
    wanted = {t for w in want for t in w}
    opts = {t: n.get("checked") for t, n in s.items()
            if any(t.startswith(p) for p in GROUPS.values()) and not t.endswith("group")}
    r.check("rotación: las opciones visibles conservan su marca",
            bool(opts) and all(c == (t in wanted) for t, c in opts.items()), str(sorted(opts.items())))
    d.rotate(0)
    time.sleep(2.5)
    s = settled("vertical", want)
    r.check("rotación conserva las elecciones", state(s) == want, str(state(s)))

    # Muerte en segundo plano: vuelve con el estado guardado de la ventana.
    d.sh("input keyevent KEYCODE_HOME")
    time.sleep(1.5)
    r.check("proceso muerto en segundo plano", d.kill_background(v.package))
    d.start(v)
    d.wait_idle(1.5)
    s = settled("recuperado", want)
    r.check("elecciones recuperadas tras muerte del proceso", state(s) == want, str(state(s)))

    # Cierre forzado: sin estado de ventana, todo sale del archivo.
    d.sh(f"am force-stop {v.package}")
    time.sleep(0.5)
    d.start(v)
    d.wait_idle(1.5)
    s = settled("reabierto", want)
    r.check("elecciones restauradas desde el archivo", state(s) == want, str(state(s)))
    r.check("idioma restaurado", s.get("title", {}).get("text") == TITLES["lang-ar"])
    r.check("escala restaurada", abs(s["title"]["box_dp"][3] - h0) <= 1, f"{h0} → {s['title']['box_dp'][3]} dp")
    dark2 = d.pixel(*probe)
    r.check("tema restaurado", luminance(dark2) < 0.2, str(dark2))
    r.snapshots["colores"] = {"probe": {"text": f"{light} {dark}", "desc": None, "enabled": True, "heading": False,
                                         "live": 0, "actionClick": False, "role": "group", "checkable": False,
                                         "checked": False, "coll": None, "item": None, "box_dp": [0, 0, 0, 0]}}


# APP-3: filas de 72 dp (PeerRow de la referencia).
ROW_DP = 72


def peer_rows(s: dict) -> list[str]:
    """Filas visibles de la lista, de arriba abajo."""
    rows = [(n["box_dp"][1], t) for t, n in s.items() if t.startswith("peer-")]
    return [t for _, t in sorted(rows)]


def list_position(r: Run, s: dict) -> tuple[str, int]:
    """Primera fila visible y cuánto de ella queda por encima de la lista (px).

    Sale del borde inferior de la primera fila, el único que ninguna variante
    recorta: las vistas recortan la caja por arriba con la lista
    (getBoundsOnScreen) y Compose no (los límites de una fila de LazyColumn no
    se recortan con el clip de la lista; solo con lo que la tapa).
    """
    rows = peer_rows(s)
    if not rows or "peers" not in s:
        return ("", -1)
    top = s["peers"]["box_dp"][1]
    _, y, _, h = s[rows[0]]["box_dp"]
    return rows[0], round((ROW_DP - (y + h - top)) * r.density)


def only_whole_rows(s: dict) -> dict:
    """Quita de la comparación las filas cortadas por los bordes de la lista.

    Compose calcula qué parte de cada nodo se ve restando lo que tienen
    encima (getAllUncoveredSemanticsNodesToIntObjectMap) con los límites sin
    recortar de las filas: una fila medio oculta bajo la cabecera publica solo
    los textos de su parte inferior y recorta las cajas de la cabecera. Las
    vistas publican la fila entera recortada por la lista. Lo que TalkBack lee
    al enfocar una fila completa es igual; las filas cortadas se miden aparte.
    """
    lst = s.get("peers")
    if not lst:
        return s
    top, bottom = lst["box_dp"][1], lst["box_dp"][1] + lst["box_dp"][3]
    for t in [t for t in s if t.startswith("peer-")]:
        _, y, _, h = s[t]["box_dp"]
        if y < top - 0.05 or y + h > bottom + 0.05 or h < ROW_DP - 0.05:
            del s[t]
    lst["text"] = None
    return s


def peers_script(r: Run) -> None:
    """APP-3: lista perezosa de 10 000 pares (Parte II §26)."""
    d, v = r.dev, r.v
    d.sh(f"pm clear {v.package}")
    d.rotate(0)
    row_px = round(ROW_DP * r.density)
    slop = d.touch_slop_px()

    last_pos: dict[str, tuple[str, int]] = {}

    def snap(step: str) -> dict:
        raw = r.snap(step)
        last_pos[step] = list_position(r, raw)
        r.extra[f"{step}-filas"] = {"rows": {"text": " ".join(peer_rows(raw))}}
        return only_whole_rows(raw)

    st = d.start(v)
    r.check("arranca", st.get("Status") == "ok", f"TotalTime={st.get('TotalTime')} ms")
    d.wait_idle(1.5)
    s = snap("inicio")
    lst = s.get("peers", {})
    r.check("lista anunciada como colección de 10 000", (lst.get("coll") or "").startswith("10000x1"), str(lst.get("coll")))
    r.check("al principio solo se puede avanzar", lst.get("scrollForward") and not lst.get("scrollBackward"))
    r.check("empieza arriba", last_pos["inicio"] == ("peer-0", 0), str(last_pos["inicio"]))
    r.check("fila leída como un todo", s.get("peer-0", {}).get("text") == "AA Ana Acosta ¿Nos vemos mañana? 00:00 1",
            repr(s.get("peer-0", {}).get("text")))
    published = r.extra["inicio-filas"]["rows"]["text"].split()
    r.check("solo se publican las filas que se ven", 10 <= len(published) <= 12, str(len(published)))
    lx, ly, lw, lh = lst["box_dp"]
    x = round((lx + lw / 2) * r.density)
    viewport = round(lh * r.density)

    def expect(name: str, step: str, scrolled: int, order: list[int] | None = None) -> dict:
        s = snap(step)
        idx, off = divmod(scrolled, row_px)
        ids = order or list(range(10000))
        want = (f"peer-{ids[idx]}", off)
        got = last_pos[step]
        r.check(name, got == want, f"{got} esperado {want}")
        return s

    # Arrastre lento: se desplaza lo arrastrado menos la pendiente, sin lanzamiento.
    y0 = round((ly + lh) * r.density) - 300
    d.drag_without_fling(x, [y0, y0 - 300, y0 - 600, y0 - 900, y0 - 1000])
    time.sleep(1.0)
    pos = 1000 - slop
    s = expect("arrastre: lo arrastrado menos la pendiente táctil", "arrastre", pos)
    r.check("tras arrastrar se puede retroceder", s["peers"].get("scrollBackward"))

    # Accesibilidad (TalkBack): una página adelante y atrás.
    r.check("ACTION_SCROLL_FORWARD", d.a11y_action("peers", "scrollForward"))
    time.sleep(1.5)
    expect("adelante: una página (el alto visible)", "a11y-adelante", pos + viewport)
    r.check("ACTION_SCROLL_BACKWARD", d.a11y_action("peers", "scrollBackward"))
    time.sleep(1.5)
    expect("atrás: una página", "a11y-atrás", pos)
    r.check("ACTION_SCROLL_BACKWARD hasta el principio", d.a11y_action("peers", "scrollBackward"))
    time.sleep(1.5)
    s = expect("atrás se detiene en el principio", "a11y-principio", 0)
    r.check("en el principio no se ofrece retroceder", not s["peers"].get("scrollBackward"))

    # Llega un mensaje: el par sube al principio, pero la lista sigue anclada
    # a la clave de la primera fila visible (LazyListState).
    before = peer_rows(s)
    # R-01: con un lector de pantalla, el foco de accesibilidad sigue en la
    # misma fila (la misma clave) aunque se inserte otra encima.
    with d.screen_reader(explore=True):
        r.check("foco de accesibilidad en una fila", d.a11y_action("peer-2", "focus"))
        time.sleep(0.8)
        r.check("ACTION_CLICK en «Mensaje»", d.a11y_click("arrive"))
        time.sleep(1.2)
        focused = [n.get("res") for n in d.dump() if n.get("a11yFocused")]
        r.check("R-01: el foco sigue en su fila tras insertar encima", focused == ["peer-2"], str(focused))
        d.a11y_action("peer-2", "clearFocus")
    s = snap("mensaje")
    r.check("insertar arriba no mueve lo que se ve", peer_rows(s) == before, str(peer_rows(s)[:3]))
    r.check("la fila nueva queda encima, fuera de la vista", "peer-5003" not in s and s["peers"].get("scrollBackward"))

    d.tap(*r.center(s, "peer-5"))
    time.sleep(1.0)
    s = snap("leído")
    r.check("tocar una fila marca el par como leído", s.get("peer-5", {}).get("text") == "FA Fidel Acosta Ya llegué 03:05",
            repr(s.get("peer-5", {}).get("text")))

    r.check("ACTION_SCROLL_BACKWARD descubre la fila nueva", d.a11y_action("peers", "scrollBackward"))
    time.sleep(1.5)
    order = [5003] + [i for i in range(10000) if i != 5003]
    s = expect("la fila nueva está arriba", "nueva-arriba", 0, order)

    d.tap(*r.center(s, "add"))
    time.sleep(1.0)
    s = snap("nuevo")
    r.check("un par nuevo arriba tampoco mueve la vista", last_pos["nuevo"] == ("peer-5003", 0) and "peer-10000" not in s,
            str(last_pos["nuevo"]))
    order = [10000] + order

    d.drag_without_fling(x, [y0, y0 - 300, y0 - 600, y0 - 900, y0 - 1000])
    time.sleep(1.0)
    pos = row_px + 1000 - slop
    expect("segundo arrastre", "arrastre-2", pos, order)

    # Rotación y muerte del proceso: la lista vuelve a la misma fila.
    d.rotate(1)
    time.sleep(2.5)
    expect("horizontal: misma primera fila", "horizontal", pos, order)
    d.rotate(0)
    time.sleep(2.5)
    expect("vertical: misma primera fila", "vertical", pos, order)
    d.sh("input keyevent KEYCODE_HOME")
    time.sleep(1.5)
    r.check("proceso muerto en segundo plano", d.kill_background(v.package))
    d.start(v)
    d.wait_idle(1.5)
    s = expect("tras la muerte del proceso: misma primera fila", "recuperado", pos, order)
    r.check("el par leído sigue leído", s.get("peer-5", {}).get("text") == "FA Fidel Acosta Ya llegué 03:05",
            repr(s.get("peer-5", {}).get("text")))
    for _ in range(3):
        d.a11y_action("peers", "scrollBackward")
        time.sleep(1.2)
    s = snap("recuperado-arriba")
    r.check("las inserciones sobreviven", last_pos["recuperado-arriba"] == ("peer-10000", 0), str(last_pos["recuperado-arriba"]))
    # name(id) de la referencia: los pares nuevos se numeran desde 1.
    r.check("el par nuevo se llama «Par nuevo 1»", s.get("peer-10000", {}).get("text") == "PN Par nuevo 1 ¿Qué tal todo? 22:40",
            repr(s.get("peer-10000", {}).get("text")))

    # Lanzamientos: la distancia se mide y se compara entre variantes.
    flings = []
    for _ in range(3):
        a0 = r.snap("antes-lanzamiento", compare=False)
        p0 = list_position(r, a0)
        d.swipe(x, y0, y0 - 1000, 120)
        time.sleep(4.0)
        a1 = r.snap("tras-lanzamiento", compare=False)
        p1 = list_position(r, a1)
        i0, i1 = order.index(int(p0[0][5:])), order.index(int(p1[0][5:]))
        flings.append((i1 * row_px + p1[1]) - (i0 * row_px + p0[1]))
    r.measures["fling_px"] = flings
    r.check("lanzamiento: sigue tras soltar el dedo", all(f > 1000 for f in flings), str(flings))

    # Cierre forzado: ninguna de las dos guarda la lista en disco.
    d.sh(f"am force-stop {v.package}")
    time.sleep(0.5)
    d.start(v)
    d.wait_idle(1.5)
    s = snap("reabierto")
    r.check("reabierta desde cero", last_pos["reabierto"] == ("peer-0", 0) and not s["peers"].get("scrollBackward"),
            str(last_pos["reabierto"]))


SCRIPTS = {"counter": counter_script, "appearance": appearance_script, "peers": peers_script}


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
        "extra": {n: r.extra for n, r in runs.items()},
        "measures": {n: r.measures for n, r in runs.items()},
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
        fa, fb = runs["compose"].measures.get("fling_px"), runs["rust"].measures.get("fling_px")
        if fa and fb:
            ma, mb = sorted(fa)[len(fa) // 2], sorted(fb)[len(fb) // 2]
            rel = abs(mb - ma) / ma
            print(f"== lanzamiento: A {fa} px, B {fb} px; medianas {ma} / {mb} ({rel:.1%})")
            report["fling"] = {"compose": fa, "rust": fb, "relative": rel}
            if rel > 0.15:
                failures.append(("A/B", (f"lanzamiento: B recorre {rel:.1%} distinto de A", False, "")))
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
    geometry = sum(len(dd["geometry"]) for dd in report.get("ab", {}).values())
    print(f"== {total - len([f for f in failures if f[0] != 'A/B'])}/{total} comprobaciones; "
          f"{len([f for f in failures if f[0] == 'A/B'])} diferencias A/B de comportamiento; "
          f"{geometry} de geometría (> 2 dp) → {path}")
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
