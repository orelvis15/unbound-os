#!/usr/bin/env python3
"""E2E de APP-5 (lanzador opcional) en el emulador.

Compara el lanzador en Rust (B, rust/apps/launcher) con la referencia en
Compose + Material 3 (A, tests/reference/launcher-compose), que ordena y
busca con las clases de Launcher3 sin cambios, sobre la app de etiquetas
difíciles (tests/reference/launcher-corpus) y las apps del emulador.

1. Lista: exactamente las actividades de inicio del sistema
   (`cmd package query-activities … LAUNCHER`), en el mismo orden en A y B.
2. Búsqueda: los mismos resultados y en el mismo orden que A para cada
   consulta (mayúsculas internas, acentos, ß, i turca, sigma, cirílico, CJK,
   emoji…); «sin resultados» con el texto de Launcher3.
3. Teclado: Buscar abre el primer resultado (`launchHighlightedItem`).
4. «Atrás» con búsqueda la vacía; sin búsqueda, el lanzador sigue igual.
5. Inicio estando en el lanzador: vacía la búsqueda, quita el foco y vuelve
   arriba (`Launcher.onNewIntent` → `reset`).
6. Favoritas por pulsación larga (accesibilidad y toque físico), con la
   etiqueta de la acción; sobreviven a la muerte del proceso; se quitan igual.
7. Instalar y desinstalar una app cambia la lista sin reiniciar el lanzador;
   una favorita desinstalada se oculta y vuelve al reinstalar.
8. La búsqueda sobrevive a la rotación.
9. Iconos dibujados (píxel del icono distinto del fondo).
10. Alternativa si falla (Parte II §25): dos caídas seguidas del lanzador
    como Inicio y Android deja de usarlo; Inicio lleva a otro lanzador.
11. Medidas: arranque en frío (`am start -S -W`) de A, B y el lanzador del
    sistema; fotogramas al lanzar la lista y memoria.

Uso: python3 tests/ui/e2e_launcher.py --serial emulator-5570 [--no-install]
"""

from __future__ import annotations

import argparse
import datetime as dt
import json
import re
import statistics
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from device import REPO, VARIANTS, Device, Variant  # noqa: E402
from e2e import Run, wait_for  # noqa: E402
from semantics import compare  # noqa: E402

CORPUS = "com.neomambi.unbound.ref.corpus"
CORPUS_APK = REPO / "tests/reference/launcher-corpus/build/outputs/apk/release/launcher-corpus-release.apk"
DRIVER_APK = REPO / "tests/reference/uidriver/build/outputs/apk/debug/uidriver-debug.apk"
HOME_ROLE = "android.app.role.HOME"
ROW_DP = 64.0
SEARCH_HINT = "Buscar apps"
ADD, REMOVE = "Añadir a favoritas", "Quitar de favoritas"
LABELS = {"compose": "Inicio Compose", "rust": "Inicio Unbound"}
# Un EditText de una línea limita el texto a 5000 caracteres si no tiene otro
# límite (TextView.MAX_LENGTH_FOR_SINGLE_LINE_EDIT_TEXT, b/145128646); el
# buscador de Launcher3, un EditText, también. Compose no limita. B sigue a
# las vistas (regla del oráculo para el texto): diferencia esperada.
SINGLE_LINE_LIMIT = 5000

QUERIES = [
    "a", "ab", "app", "b", "music", "mobile", "t-m", "eleven", "7", "3d", "1", "2", "web", "pass",
    "whats", "tor", "chat", "red", "mesh", "x", "caf", "café", "cafe", "e", "é", "ecija", "écija",
    "n", "ñ", "ña", "arbol", "árbol", "straße", "strasse", "ss", "ß", "i", "ı", "istanbul",
    "işık", "οδυσ", "σοφ", "ελλ", "моск", "ёл", "ук", "中", "地图", "ひら", "카", "😀", "🇨🇺", "fin",
    "ﬁ", "dž", "ǆ", "½", "#", "$", "(", "¿", ".", " ", "espacio d", "tab", "radio fm", "zzzz",
]


def roles(dev: Device) -> list[str]:
    out = dev.sh(f"cmd role get-role-holders --user 0 {HOME_ROLE}", check=False)
    return [x.strip() for x in out.split(";") if x.strip()]


def set_home(dev: Device, package: str) -> bool:
    dev.sh(f"cmd role add-role-holder --user 0 {HOME_ROLE} {package} 0", check=False)
    return wait_for(lambda: roles(dev) == [package], timeout=8) is True or roles(dev) == [package]


def resumed(dev: Device) -> str:
    out = dev.sh("dumpsys activity activities")
    m = re.search(r"(?:mResumedActivity|topResumedActivity)[=:].*? ([\w.]+/[\w.$]+)", out)
    return m.group(1) if m else ""


def resumed_package(dev: Device) -> str:
    return resumed(dev).split("/")[0]


def ime_shown(dev: Device) -> bool:
    return "mInputShown=true" in dev.sh("dumpsys input_method", check=False)


def launcher_components(dev: Device) -> list[str]:
    out = dev.sh("cmd package query-activities --brief --user 0 -a android.intent.action.MAIN "
                 "-c android.intent.category.LAUNCHER")
    comps = []
    for line in out.splitlines():
        line = line.strip()
        if "/" in line and " " not in line:
            pkg, cls = line.split("/", 1)
            comps.append(f"{pkg}/{pkg + cls if cls.startswith('.') else cls}")
    return comps


def app_rows(s: dict, prefix: str = "app-") -> list[str]:
    rows = [(n["box_dp"][1], t) for t, n in s.items() if t.startswith(prefix)]
    return [t for _, t in sorted(rows)]


def comp_of(tag: str) -> str:
    """`app-pkg/cls#serie` → `pkg/cls`."""
    return tag.split("-", 1)[1].rsplit("#", 1)[0]


def whole_rows(s: dict) -> dict:
    """Sin filas cortadas por los bordes de la lista ni el texto de la lista
    (ver e2e.only_whole_rows: Compose y las vistas publican distinto lo que
    queda medio oculto; TalkBack lee igual una fila entera)."""
    lst = s.get("apps")
    if not lst:
        return s
    top, bottom = lst["box_dp"][1], lst["box_dp"][1] + lst["box_dp"][3]
    for t in list(s):
        if t == "apps" or t == "search":
            continue
        _, y, _, h = s[t]["box_dp"]
        cut_row = t.startswith(("app-", "fav-")) and h < ROW_DP - 0.05
        if y < top - 0.05 or y + h > bottom + 0.05 or cut_row:
            del s[t]
    lst["text"] = None
    return s


def gfx(dev: Device, package: str) -> dict:
    out = dev.sh(f"dumpsys gfxinfo {package}")
    g = lambda pat: (re.search(pat, out) or [None, None])[1]  # noqa: E731
    return {"frames": g(r"Total frames rendered: (\d+)"), "janky": g(r"Janky frames: (\d+)"),
            "p50_ms": g(r"50th percentile: (\d+)ms"), "p90_ms": g(r"90th percentile: (\d+)ms"),
            "p99_ms": g(r"99th percentile: (\d+)ms")}


def pss_kb(dev: Device, package: str) -> int | None:
    out = dev.sh(f"dumpsys meminfo {package}")
    m = re.search(r"TOTAL PSS:\s+(\d+)", out) or re.search(r"^\s+TOTAL\s+(\d+)", out, re.M)
    return int(m.group(1)) if m else None


def mem_summary(dev: Device, package: str) -> dict:
    """«App Summary» de `dumpsys meminfo`: en qué se va la memoria."""
    out = dev.sh(f"dumpsys meminfo {package}")
    keys = ("Java Heap", "Native Heap", "Code", "Stack", "Graphics", "Private Other", "System")
    return {k: int(m.group(1)) for k in keys if (m := re.search(rf"^\s+{k}:\s+(\d+)", out, re.M))}


def cold_starts(dev: Device, component: str, n: int = 5) -> list[dict]:
    """`am start -S -W` con otra app delante (el lanzador no está a la vista,
    así que el sistema no lo vuelve a abrir solo al detenerlo)."""
    out = []
    for _ in range(n):
        dev.sh(f"am start -W -n {CORPUS}/.A000", check=False)
        time.sleep(0.8)
        res = dev.sh(f"am start -S -W -n {component}", timeout=60)
        vals = dict(re.findall(r"^(\w+): (.*)$", res, re.M))
        out.append({"state": vals.get("LaunchState"), "total_ms": int(vals.get("TotalTime", -1))})
        time.sleep(1.0)
    return out


class Launcher:
    """Guion de una variante como lanzador del sistema."""

    def __init__(self, r: Run):
        self.r, self.d, self.v = r, r.dev, r.v

    def snap(self, step: str, keep: bool = True) -> dict:
        raw = self.r.snap(step, compare=keep)
        s = whole_rows(json.loads(json.dumps(raw)))
        if keep:
            self.r.snapshots[step] = s
        return raw

    def home(self) -> None:
        self.d.sh("input keyevent KEYCODE_HOME")
        wait_for(lambda: resumed_package(self.d) == self.v.package, timeout=10)
        self.d.wait_idle(1.0)

    def type(self, text: str, step: str | None = None) -> dict:
        """Escribe con la acción de accesibilidad (como un lector de pantalla
        o un teclado que sustituye el texto) y espera los resultados."""
        self.d.a11y_action("search", "setText", text)

        def done():
            s = self.r.snap(step or "~", compare=False)
            got = s.get("search", {}).get("text")
            return s if got == (text or SEARCH_HINT) else None
        s = wait_for(done, timeout=8) or {}
        self.d.wait_idle(0.4)
        s = self.snap(step, keep=True) if step else self.r.snap("~", compare=False)
        return s

    def results(self, s: dict) -> list[str]:
        if "no-results" in s:
            return ["(ninguno)"]
        return app_rows(s)

    def all_apps(self) -> list[str]:
        """La lista entera, desplazando con la acción de accesibilidad."""
        seen: list[str] = []
        for _ in range(200):
            s = self.r.snap("~lista", compare=False)
            for t in app_rows(s):
                if t not in seen:
                    seen.append(t)
            if not s.get("apps", {}).get("scrollForward"):
                break
            self.d.a11y_action("apps", "scrollForward")
            self.d.wait_idle(0.3)
        return seen

    def first_row(self) -> str:
        s = self.r.snap("~", compare=False)
        rows = [(n["box_dp"][1], t) for t, n in s.items() if t not in ("search", "apps")]
        return min(rows)[1] if rows else ""


def script(r: Run, ab: dict) -> None:
    L = Launcher(r)
    d, v = r.dev, r.v
    d.sh(f"pm clear {v.package}")
    d.rotate(0)
    r.check("lanzador del sistema", set_home(d, v.package), str(roles(d)))
    L.home()
    r.check("Inicio lo abre", resumed_package(d) == v.package, resumed(d))

    # 1. Lista completa.
    s = L.snap("inicio")
    r.check("búsqueda con la pista de Launcher3", s.get("search", {}).get("text") == SEARCH_HINT,
            repr(s.get("search", {}).get("text")))
    r.check("cabecera «Todas las apps»", s.get("all-header", {}).get("text") == "Todas las apps"
            and s["all-header"]["heading"])
    rows = L.all_apps()
    ab["lista"] = rows
    expected = launcher_components(d)
    got = [comp_of(t) for t in rows]
    r.check("la lista es la de actividades de inicio", sorted(got) == sorted(expected),
            f"{len(got)} filas, {len(expected)} actividades; faltan {sorted(set(expected) - set(got))[:3]}, "
            f"sobran {sorted(set(got) - set(expected))[:3]}")
    r.check("sin repetidas", len(got) == len(set(got)))
    end = d.dump()
    r.check("al final, «Elegir otro lanzador»", any(n.get("res") == "choose-launcher" for n in end))
    s = r.snap("~fin", compare=False)
    coll = (s.get("apps", {}).get("coll") or "").split("x")[0]
    r.check("colección anunciada con todas las filas", coll == str(len(rows) + 2), f"{coll} ≠ {len(rows) + 2}")

    # 5. Inicio desde abajo: vuelve arriba.
    L.home()
    r.check("Inicio vuelve arriba", L.first_row() == "all-header", L.first_row())

    # 9. Iconos.
    s = r.snap("~", compare=False)
    first = app_rows(s)[0]
    x, y, w, h = s[first]["box_dp"]
    icon = d.pixel(round((x + 16 + 24) * r.density), round((y + h / 2) * r.density))
    bg = d.pixel(round((x + w - 4) * r.density), round((y + h / 2) * r.density))
    r.check("icono dibujado", icon != bg, f"icono {icon} fondo {bg}")

    # 2. Búsqueda.
    found = {}
    for q in QUERIES:
        s = L.type(q, step=f"q:{q}" if q in ("a", "whats", "zzzz", "café") else None)
        found[q] = [comp_of(t) if t.startswith("app-") else t for t in L.results(s)]
    ab["búsqueda"] = found
    r.check("máximo cinco resultados", all(len(x) <= 5 for x in found.values()))
    s = L.type("zzzz")
    r.check("sin resultados con el texto de Launcher3",
            s.get("no-results", {}).get("text") == 'No hay apps que coincidan con "zzzz"',
            repr(s.get("no-results", {}).get("text")))

    # 8. Rotación.
    L.type("whats")
    d.rotate(1)
    d.wait_idle(2.0)
    s = wait_for(lambda: (lambda t: t if t.get("search", {}).get("text") == "whats" else None)(
        r.snap("~", compare=False)), timeout=8) or {}
    r.check("la búsqueda sobrevive a la rotación", s.get("search", {}).get("text") == "whats",
            repr(s.get("search", {}).get("text")))
    d.rotate(0)
    d.wait_idle(2.0)

    # 4. Atrás.
    L.type("cal")
    if ime_shown(d):
        d.sh("input keyevent KEYCODE_BACK")
        d.wait_idle(0.8)
    d.sh("input keyevent KEYCODE_BACK")
    s = wait_for(lambda: (lambda t: t if t.get("search", {}).get("text") == SEARCH_HINT else None)(
        r.snap("~", compare=False)), timeout=6) or {}
    r.check("atrás vacía la búsqueda", s.get("search", {}).get("text") == SEARCH_HINT and "all-header" in s,
            repr(s.get("search", {}).get("text")))
    pid = d.pid(v.package)
    d.sh("input keyevent KEYCODE_BACK")
    d.wait_idle(1.0)
    r.check("atrás sin búsqueda no cierra el lanzador",
            resumed_package(d) == v.package and d.pid(v.package) == pid, resumed(d))

    # 5. Inicio con búsqueda y foco.
    d.a11y_click("search")
    d.wait_idle(0.8)
    L.type("ma")
    L.home()
    s = r.snap("~", compare=False)
    r.check("Inicio vacía la búsqueda", s.get("search", {}).get("text") == SEARCH_HINT,
            repr(s.get("search", {}).get("text")))
    r.check("Inicio quita el foco y el teclado", not s.get("search", {}).get("focused") and not ime_shown(d),
            f"foco={s.get('search', {}).get('focused')} teclado={ime_shown(d)}")

    # 3. Buscar abre el primer resultado. Las entradas de la app de prueba son
    # alias de una sola actividad, que muestra con qué alias se abrió.
    s = L.type("calculadora")
    want = L.results(s)[0] if L.results(s) else ""
    d.a11y_action("search", "imeEnter")
    wait_for(lambda: resumed_package(d) == CORPUS, timeout=8)
    d.wait_idle(0.8)
    shown = [n.get("text") for n in d.dump() if n.get("text")]
    r.check("Buscar abre el primer resultado", want.startswith("app-") and comp_of(want).split("/")[1] in shown,
            f"{want} → {resumed(d)} {shown[:2]}")
    L.home()
    r.check("al volver, sin búsqueda", r.snap("~", compare=False).get("search", {}).get("text") == SEARCH_HINT)

    # 6. Favoritas.
    s = L.type("calculadora")
    calc = app_rows(s)[0]
    key = calc.split("-", 1)[1]
    r.check("acción de pulsación larga con su etiqueta", s[calc]["actionLongClick"] and s[calc]["longClickLabel"] == ADD,
            repr(s[calc].get("longClickLabel")))
    d.a11y_action(calc, "longClick")
    d.wait_idle(0.8)
    s = L.type("calculadora", step="favorita-buscada")
    r.check("la etiqueta pasa a «Quitar de favoritas»", s.get(calc, {}).get("longClickLabel") == REMOVE,
            repr(s.get(calc, {}).get("longClickLabel")))
    s = L.type("")
    s = L.snap("favoritas")
    r.check("sección de favoritas arriba", app_rows(s, "fav-") == [f"fav-{key}"] and "favorites-header" in s,
            str(app_rows(s, "fav-")))
    # Toque largo físico sobre otra fila.
    other = app_rows(s)[0]
    ox, oy, ow, oh = s[other]["box_dp"]
    cx, cy = round((ox + ow / 2) * r.density), round((oy + oh / 2) * r.density)
    d.sh(f"input swipe {cx} {cy} {cx} {cy} 1000")
    d.wait_idle(1.0)
    resumed_after = resumed_package(d)
    s = r.snap("~", compare=False)
    favs = app_rows(s, "fav-")
    r.check("pulsación larga física la añade sin abrirla", resumed_after == v.package and
            favs == [f"fav-{key}", "fav-" + other.split("-", 1)[1]], f"{resumed_after} {favs}")
    # Muerte del proceso.
    d.sh(f"am force-stop {v.package}")
    d.wait_idle(1.0)
    L.home()
    s = wait_for(lambda: (lambda t: t if app_rows(t, "fav-") else None)(r.snap("~", compare=False)), timeout=10) or {}
    r.check("las favoritas sobreviven a la muerte del proceso", app_rows(s, "fav-") == favs, str(app_rows(s, "fav-")))

    # 7. Desinstalar e instalar.
    total = len(rows)
    corpus_n = sum(1 for c in got if c.startswith(CORPUS + "/"))
    d.adb("uninstall", CORPUS)
    s = wait_for(lambda: (lambda t: t if (t.get("apps", {}).get("coll") or "").startswith(
        f"{total - corpus_n + 2}x") else None)(r.snap("~", compare=False)), timeout=15) or {}
    r.check("desinstalar quita sus apps sin reiniciar", (s.get("apps", {}).get("coll") or "").startswith(
        f"{total - corpus_n + 2}x") and d.pid(v.package) is not None, str(s.get("apps", {}).get("coll")))
    kept = [f for f in favs if not f.startswith(f"fav-{CORPUS}/")]
    r.check("la favorita desinstalada se oculta", app_rows(s, "fav-") == kept, str(app_rows(s, "fav-")))
    d.install(CORPUS_APK)
    want = f"{total + 3 + len(favs)}x"
    s = wait_for(lambda: (lambda t: t if (t.get("apps", {}).get("coll") or "").startswith(want) else None)(
        r.snap("~", compare=False)), timeout=15) or {}
    coll = s.get("apps", {}).get("coll")
    # La lista sigue anclada a la fila que tenía arriba («Todas las apps»,
    # como LazyColumn con claves): las favoritas vuelven por encima de lo
    # visible. Inicio lleva arriba.
    L.home()
    s = r.snap("~", compare=False)
    r.check("al reinstalar vuelven las apps y la favorita", app_rows(s, "fav-") == favs and
            (coll or "").startswith(want), f"{coll} {app_rows(s, 'fav-')}")
    for f in favs:
        d.a11y_action(f, "longClick")
        d.wait_idle(0.8)
    s = r.snap("~", compare=False)
    r.check("quitar las favoritas", not app_rows(s, "fav-") and "favorites-header" not in s, str(app_rows(s, "fav-")))

    # 11. Fotogramas al lanzar la lista y memoria.
    s = r.snap("~", compare=False)
    lx, ly, lw, lh = s["apps"]["box_dp"]
    x = round((lx + lw / 2) * r.density)
    y0, y1 = round((ly + lh * 0.8) * r.density), round((ly + lh * 0.2) * r.density)
    d.sh(f"dumpsys gfxinfo {v.package} reset")
    for _ in range(5):
        d.swipe(x, y0, y1, 80)
        d.wait_idle(1.2)
    r.measures["gfx"] = gfx(d, v.package)
    r.measures["pss_kb"] = pss_kb(d, v.package)
    r.measures["memoria_kb"] = mem_summary(d, v.package)


def crash_fallback(dev: Device, v: Variant, label: str) -> tuple[bool, str]:
    """Dos caídas seguidas del lanzador como Inicio: Android deja de abrirlo
    con Inicio (AppErrors.handleAppCrashLocked →
    clearPackagePreferredForHomeActivities) y muestra la elección de
    lanzador con los demás. El rol de Inicio no cambia: solo se borra la
    actividad preferida, y la resolución de Inicio vuelve al selector."""
    set_home(dev, v.package)
    dev.sh("input keyevent KEYCODE_HOME")
    wait_for(lambda: resumed_package(dev) == v.package, timeout=10)
    for _ in range(2):
        wait_for(lambda: dev.pid(v.package) is not None, timeout=10)
        dev.sh(f"am crash {v.package}", check=False)
        time.sleep(2.5)
    # El diálogo «se detiene continuamente» (si lo hay) se cierra con atrás.
    for _ in range(3):
        if "Application Error" not in dev.sh("dumpsys window windows", check=False):
            break
        dev.sh("input keyevent KEYCODE_BACK")
        time.sleep(1.0)
    dev.sh("input keyevent KEYCODE_HOME")
    time.sleep(3.0)
    now = resumed(dev)
    options = [n.get("text") for n in dev.dump() if n.get("res") == "android:id/text1"]
    others = [o for o in options if o and o != label]
    ok = not now.startswith(v.package + "/") and bool(others)
    # Cierra el selector sin elegir.
    dev.sh("input keyevent KEYCODE_BACK")
    time.sleep(1.0)
    return ok, f"delante={now} opciones={options} rol={roles(dev)}"


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--serial", default="emulator-5570")
    ap.add_argument("--variants", default="compose,rust")
    ap.add_argument("--no-install", action="store_true")
    ap.add_argument("--out", type=Path, default=REPO / "tests/ui/results")
    a = ap.parse_args()
    dev = Device(a.serial)
    density = dev.density()
    system_home = dev.sh("cmd package resolve-activity --brief -a android.intent.action.MAIN "
                         "-c android.intent.category.HOME").strip().splitlines()[-1]
    system_pkg = system_home.split("/")[0]
    if not a.no_install:
        dev.install(DRIVER_APK)
        dev.install(CORPUS_APK)
    names = a.variants.split(",")
    runs: dict[str, Run] = {}
    ab: dict[str, dict] = {}
    report: dict = {"app": "launcher", "serial": a.serial, "density": density,
                    "when": dt.datetime.now().isoformat(timespec="seconds"), "system_home": system_home}
    try:
        for name in names:
            v = VARIANTS["launcher"][name]
            if not a.no_install:
                dev.install(v.apk)
        # Arranque en frío: el lanzador medido no es el de Inicio (el sistema
        # vuelve a abrir el de Inicio en cuanto se detiene, y no sería frío).
        set_home(dev, VARIANTS["launcher"][names[-1]].package)
        starts = {"sistema": cold_starts(dev, system_home)}
        set_home(dev, system_pkg)
        for name in names:
            starts[name] = cold_starts(dev, VARIANTS["launcher"][name].activity)
        report["cold_start"] = starts
        for k, xs in starts.items():
            ms = [x["total_ms"] for x in xs]
            print(f"== arranque en frío {k}: {ms} ms (mediana {statistics.median(ms)}), "
                  f"{sorted({x['state'] for x in xs})}")
        for name in names:
            v = VARIANTS["launcher"][name]
            print(f"== launcher / {name} ({v.package})")
            r = Run(dev, v, density)
            ab[name] = {}
            try:
                script(r, ab[name])
            except Exception as e:  # noqa: BLE001 - se informa como fallo de la variante
                r.check("guion completo", False, repr(e))
            runs[name] = r
        for name in names:
            ok, detail = crash_fallback(dev, VARIANTS["launcher"][name], LABELS[name])
            runs[name].check("dos caídas: Android vuelve a otro lanzador", ok, detail)
            set_home(dev, system_pkg)
    finally:
        set_home(dev, system_pkg)
        dev.rotate(0)
        dev.sh("input keyevent KEYCODE_HOME", check=False)

    failures = [(n, c) for n, r in runs.items() for c in r.checks if not c[1]]
    report.update({
        "checks": {n: [{"name": c[0], "ok": c[1], "detail": c[2]} for c in r.checks] for n, r in runs.items()},
        "snapshots": {n: r.snapshots for n, r in runs.items()},
        "measures": {n: r.measures for n, r in runs.items()},
        "lists": ab,
    })
    if "compose" in runs and "rust" in runs:
        A, B = ab["compose"], ab["rust"]
        same_order = A.get("lista") == B.get("lista")
        print(f"== orden de la lista: {'igual' if same_order else 'DISTINTO'} ({len(A.get('lista', []))} filas)")
        if not same_order:
            la, lb = A.get("lista", []), B.get("lista", [])
            i = next((i for i, (x, y) in enumerate(zip(la, lb)) if x != y), min(len(la), len(lb)))
            failures.append(("A/B", (f"orden: primera diferencia en {i}: A={la[i:i + 3]} B={lb[i:i + 3]}", False, "")))
        bad = {q: (A["búsqueda"].get(q), B["búsqueda"].get(q)) for q in QUERIES
               if A.get("búsqueda", {}).get(q) != B.get("búsqueda", {}).get(q)}
        print(f"== búsqueda: {len(QUERIES) - len(bad)}/{len(QUERIES)} consultas iguales")
        for q, (x, y) in bad.items():
            print(f"  DISTINTA {q!r}: A={x} B={y}")
            failures.append(("A/B", (f"búsqueda {q!r}", False, "")))
        diffs = {}
        expected = []
        for step in runs["compose"].snapshots:
            if step in runs["rust"].snapshots:
                sa, sb = runs["compose"].snapshots[step], runs["rust"].snapshots[step]
                if sa.get("search", {}).get("maxTextLength") == -1 and \
                        sb.get("search", {}).get("maxTextLength") == SINGLE_LINE_LIMIT:
                    sb["search"]["maxTextLength"] = -1
                    expected.append(step)
                beh, geo = compare(sa, sb)
                diffs[step] = {"behaviour": beh, "geometry": geo}
                failures.extend(("A/B", (f"{step}: {b}", False, "")) for b in beh)
        report["ab"] = diffs
        report["expected_differences"] = {"search.maxTextLength 5000 (EditText de una línea)": expected}
        print("== A/B")
        for step, dd in diffs.items():
            for b in dd["behaviour"]:
                print(f"  COMPORTAMIENTO {step}: {b}")
            for g in dd["geometry"]:
                print(f"  geometría {step}: {g}")
        for n in ("compose", "rust"):
            print(f"== medidas {n}: {runs[n].measures}")
    a.out.mkdir(parents=True, exist_ok=True)
    path = a.out / f"e2e-launcher-{dt.datetime.now():%Y%m%d-%H%M%S}.json"
    path.write_text(json.dumps(report, ensure_ascii=False, indent=1))
    total = sum(len(r.checks) for r in runs.values())
    own = len([f for f in failures if f[0] != "A/B"])
    geometry = sum(len(dd["geometry"]) for dd in report.get("ab", {}).values())
    print(f"== {total - own}/{total} comprobaciones; {len(failures) - own} diferencias A/B de comportamiento; "
          f"{geometry} de geometría (> 2 dp) → {path}")
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
