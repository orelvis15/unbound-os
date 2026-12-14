#!/usr/bin/env python3
"""Medidas A/B de una pantalla en el emulador (docs/RUST-NATIVO.md, §29).

Para cada variante (A = referencia oficial, B = unbound-ui en Rust):

- tamaño del APK release;
- arranque en frío (`am start -W`, TotalTime) en dos modos de compilación de
  ART: `verify` (como recién instalada desde adb) y `speed` (AOT completo);
- memoria tras 3 s en reposo (`dumpsys meminfo`: PSS total, montón Java,
  montón nativo, código, gráficos);
- fotogramas al tocar repetidamente (`dumpsys gfxinfo`: totales, con tirones,
  percentiles 50/90/95/99).

Cada medida se repite N veces y se informa la mediana. Los arranques en frío
se intercalan (A, B, A, B…) para que un cambio de carga del Mac afecte por
igual a las dos variantes. Se anota la carga del Mac al empezar y al terminar:
con más de 0,5 procesos listos por núcleo los tiempos no son comparables con
otras tandas (la memoria y el tamaño sí). Escribe un CSV y un resumen en
Markdown en tests/perf/results/.

Uso:
    python3 tests/perf/measure.py --serial emulator-5570 [--runs 10] [--variants compose,rust]
"""

from __future__ import annotations

import argparse
import csv
import datetime as dt
import os
import re
import statistics
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "ui"))
from device import REPO, VARIANTS, Device, Variant  # noqa: E402
from semantics import tagged  # noqa: E402



def apk_bytes_for_abi(apk, abi: str) -> int:
    """Lo que ocupa el APK en un teléfono de `abi`: sin las bibliotecas
    nativas de las otras arquitecturas (lo que entregan los APK divididos
    por ABI). Las `.so` van sin comprimir, así que se resta su tamaño en el
    ZIP más la cabecera local y la del directorio central de cada una."""
    import zipfile
    total = apk.stat().st_size
    with zipfile.ZipFile(apk) as z:
        for info in z.infolist():
            parts = info.filename.split("/")
            if len(parts) == 3 and parts[0] == "lib" and parts[1] != abi:
                name = len(info.filename.encode())
                total -= info.compress_size + 30 + name + len(info.extra)
                total -= 46 + name + len(info.extra) + len(info.comment)
    return total

def cold_start_once(dev: Device, v: Variant) -> int | None:
    dev.sh(f"am force-stop {v.package}")
    time.sleep(0.8)
    out = dev.sh(f"am start -W -S -n {v.activity}")
    m = re.search(r"TotalTime: (\d+)", out)
    time.sleep(1.2)
    dev.sh(f"am force-stop {v.package}")
    return int(m.group(1)) if m else None


def cold_starts(dev: Device, variants: list[Variant], runs: int) -> list[list[int]]:
    """Arranques intercalados; la primera vuelta solo calienta cachés del sistema."""
    times: list[list[int]] = [[] for _ in variants]
    for i in range(runs + 1):
        order = list(enumerate(variants))
        if i % 2:
            order.reverse()
        for k, v in order:
            t = cold_start_once(dev, v)
            if t is not None and i > 0:
                times[k].append(t)
    return times


def host_load() -> float:
    """Procesos listos por núcleo en el Mac (media de 1 minuto)."""
    return os.getloadavg()[0] / (os.cpu_count() or 1)


def wait_idle(limit: float, max_wait: int) -> None:
    deadline = time.time() + max_wait
    while host_load() > limit and time.time() < deadline:
        print(f"   esperando a que baje la carga del Mac ({host_load():.2f}/núcleo)…")
        time.sleep(30)


MEM_KEYS = {
    "pss_total_kb": r"TOTAL PSS:\s+(\d+)|TOTAL:\s+(\d+)",
    "java_heap_kb": r"Java Heap:\s+(\d+)",
    "native_heap_kb": r"Native Heap:\s+(\d+)",
    "code_kb": r"Code:\s+(\d+)",
    "graphics_kb": r"Graphics:\s+(\d+)",
}


def memory(dev: Device, v: Variant, runs: int) -> dict[str, list[int]]:
    vals: dict[str, list[int]] = {k: [] for k in MEM_KEYS}
    for _ in range(runs):
        dev.sh(f"am force-stop {v.package}")
        time.sleep(0.8)
        dev.sh(f"am start -W -n {v.activity}")
        time.sleep(3.0)
        out = dev.sh(f"dumpsys meminfo {v.package}")
        for k, pat in MEM_KEYS.items():
            m = re.search(pat, out)
            if m:
                vals[k].append(int(next(g for g in m.groups() if g)))
    dev.sh(f"am force-stop {v.package}")
    return vals


# Control que se pulsa para medir fotogramas (las pantallas de solo lectura no tienen).
# Objetivos que se pulsan por turno. En APP-2 se alterna el tema: cada toque
# vuelve a pintar toda la pantalla con otros colores y las posiciones no
# cambian (el tamaño de texto sí las movería).
TAP_TARGET = {"counter": ["add"], "appearance": ["theme-dark", "theme-light"]}


def frames(dev: Device, v: Variant, taps: int, targets: list[str]) -> dict[str, float]:
    dev.sh(f"am force-stop {v.package}")
    dev.sh(f"am start -W -n {v.activity}")
    time.sleep(2.0)
    s = tagged(dev.dump(), dev.density())
    den = dev.density()
    points = []
    for target in targets:
        x, y, w, h = s[target]["box_dp"]
        points.append((round((x + w / 2) * den), round((y + h / 2) * den)))
    dev.sh(f"dumpsys gfxinfo {v.package} reset")
    for i in range(taps):
        cx, cy = points[i % len(points)]
        dev.tap(cx, cy)
        time.sleep(0.25)
    time.sleep(1.0)
    out = dev.sh(f"dumpsys gfxinfo {v.package}")
    res: dict[str, float] = {}
    for key, pat in {
        "frames_total": r"Total frames rendered: (\d+)",
        "frames_janky": r"Janky frames: (\d+)",
        "frame_p50_ms": r"50th percentile: (\d+)ms",
        "frame_p90_ms": r"90th percentile: (\d+)ms",
        "frame_p95_ms": r"95th percentile: (\d+)ms",
        "frame_p99_ms": r"99th percentile: (\d+)ms",
    }.items():
        m = re.search(pat, out)
        res[key] = float(m.group(1)) if m else float("nan")
    dev.sh(f"am force-stop {v.package}")
    return res


# Listas que se miden lanzando: (etiqueta de la lista, lanzamientos).
FLING_TARGET = {"peers": "peers"}

# Campos que se miden escribiendo con el teclado de pruebas (APP-4).
TYPE_TARGET = {"chat": "draft"}


def typing_frames(dev: Device, v: Variant, chars: int, sends: int, target: str) -> dict[str, float]:
    """Fotogramas al escribir `chars` letras una a una y enviar `sends`
    mensajes con la tecla del teclado, y memoria después. Cada letra es un
    commitText del teclado de pruebas, como un teclado real."""
    dev.sh(f"pm clear {v.package}")
    with dev.test_ime():
        dev.sh(f"am start -W -n {v.activity}")
        time.sleep(2.0)
        s = tagged(dev.dump(), dev.density())
        den = dev.density()
        x, y, w, h = s[target]["box_dp"]
        dev.tap(round((x + w / 2) * den), round((y + h / 2) * den))
        deadline = time.time() + 6
        while not dev.ime("state").get("shown") and time.time() < deadline:
            time.sleep(0.2)
        dev.sh(f"dumpsys gfxinfo {v.package} reset")
        t0 = time.time()
        for i in range(chars):
            dev.ime("commit", "abcdefghij"[i % 10])
        typed_s = time.time() - t0
        for i in range(sends):
            dev.ime("commit", f" mensaje {i}")
            dev.ime("action")
        time.sleep(2.5)
        out = dev.sh(f"dumpsys gfxinfo {v.package}")
        res: dict[str, float] = {"typing_ms_per_char": round(typed_s * 1000 / max(chars, 1), 1)}
        for key, pat in {
            "type_frames_total": r"Total frames rendered: (\d+)",
            "type_frames_janky": r"Janky frames: (\d+)",
            "type_frame_p50_ms": r"50th percentile: (\d+)ms",
            "type_frame_p90_ms": r"90th percentile: (\d+)ms",
            "type_frame_p99_ms": r"99th percentile: (\d+)ms",
        }.items():
            m = re.search(pat, out)
            res[key] = float(m.group(1)) if m else float("nan")
        mem = dev.sh(f"dumpsys meminfo {v.package}")
        m = re.search(MEM_KEYS["pss_total_kb"], mem)
        res["pss_after_typing_kb"] = float(next(g for g in m.groups() if g)) if m else float("nan")
    dev.sh(f"am force-stop {v.package}")
    return res


def fling_frames(dev: Device, v: Variant, flings: int, target: str) -> dict[str, float]:
    """Fotogramas y memoria al lanzar la lista repetidamente hacia abajo.

    Cada lanzamiento recorre unas 25 filas nuevas: todas se componen, se
    colocan y se descartan al salir, que es lo que mide APP-3.
    """
    dev.sh(f"am force-stop {v.package}")
    dev.sh(f"am start -W -n {v.activity}")
    time.sleep(2.0)
    s = tagged(dev.dump(), dev.density())
    den = dev.density()
    x, y, w, h = s[target]["box_dp"]
    cx = round((x + w / 2) * den)
    y0 = round((y + h) * den) - 300
    dev.sh(f"dumpsys gfxinfo {v.package} reset")
    for _ in range(flings):
        dev.swipe(cx, y0, y0 - 1000, 120)
        time.sleep(2.5)
    out = dev.sh(f"dumpsys gfxinfo {v.package}")
    res: dict[str, float] = {}
    for key, pat in {
        "scroll_frames_total": r"Total frames rendered: (\d+)",
        "scroll_frames_janky": r"Janky frames: (\d+)",
        "scroll_frame_p50_ms": r"50th percentile: (\d+)ms",
        "scroll_frame_p90_ms": r"90th percentile: (\d+)ms",
        "scroll_frame_p95_ms": r"95th percentile: (\d+)ms",
        "scroll_frame_p99_ms": r"99th percentile: (\d+)ms",
    }.items():
        m = re.search(pat, out)
        res[key] = float(m.group(1)) if m else float("nan")
    mem = dev.sh(f"dumpsys meminfo {v.package}")
    m = re.search(MEM_KEYS["pss_total_kb"], mem)
    if m:
        res["pss_after_scroll_kb"] = float(next(g for g in m.groups() if g))
    dev.sh(f"am force-stop {v.package}")
    return res


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--serial", default="emulator-5570")
    ap.add_argument("--app", default="counter")
    ap.add_argument("--variants", default="compose,rust")
    ap.add_argument("--runs", type=int, default=10)
    ap.add_argument("--taps", type=int, default=30)
    ap.add_argument("--flings", type=int, default=20)
    ap.add_argument("--chars", type=int, default=120, help="letras escritas en APP-4")
    ap.add_argument("--sends", type=int, default=10, help="mensajes enviados en APP-4")
    ap.add_argument("--no-install", action="store_true")
    ap.add_argument("--out", type=Path, default=REPO / "tests/perf/results")
    ap.add_argument("--wait-idle", type=int, default=0, metavar="S",
                    help="esperar hasta S segundos a que el Mac baje de 0,5 de carga por núcleo")
    a = ap.parse_args()

    dev = Device(a.serial)
    avd = dev.adb("emu", "avd", "name", check=False).splitlines()[0].strip() if a.serial.startswith("emulator") else a.serial
    sdk = dev.sh("getprop ro.build.version.sdk").strip()
    rows: list[dict] = []

    def add(variant: str, metric: str, values, unit: str) -> None:
        vals = values if isinstance(values, list) else [values]
        vals = [x for x in vals if x == x]  # sin NaN
        if not vals:
            return
        rows.append({
            "variant": variant, "metric": metric, "unit": unit, "n": len(vals),
            "median": statistics.median(vals), "min": min(vals), "max": max(vals),
        })

    names = a.variants.split(",")
    vs = [VARIANTS[a.app][n] for n in names]
    if a.wait_idle:
        wait_idle(0.5, a.wait_idle)
    load_start = host_load()
    abi = dev.sh("getprop ro.product.cpu.abi").strip()
    for name, v in zip(names, vs):
        if not a.no_install:
            dev.install(v.apk)
        add(name, "apk_bytes", v.apk.stat().st_size, "B")
        add(name, "apk_bytes_device_abi", apk_bytes_for_abi(v.apk, abi), "B")
    for mode in ("verify", "speed"):
        for v in vs:
            dev.sh(f"cmd package compile -m {mode} -f {v.package}")
        for name, t in zip(names, cold_starts(dev, vs, a.runs)):
            print(f"== {name}: arranque en frío ({mode}): mediana {statistics.median(t)} ms {t}")
            add(name, f"cold_start_{mode}_ms", t, "ms")
    for name, v in zip(names, vs):
        mem = memory(dev, v, max(3, a.runs // 2))
        for k, vals in mem.items():
            add(name, k, vals, "kB")
        print(f"== {name}: PSS total: mediana {statistics.median(mem['pss_total_kb'])} kB")
        if a.app in TAP_TARGET:
            fr = frames(dev, v, a.taps, TAP_TARGET[a.app])
            for k, val in fr.items():
                add(name, k, val, "ms" if k.endswith("_ms") else "")
            print(f"== {name}: fotogramas: {fr}")
        if a.app in TYPE_TARGET:
            fr = typing_frames(dev, v, a.chars, a.sends, TYPE_TARGET[a.app])
            for k, val in fr.items():
                add(name, k, val, "ms" if k.endswith("_ms") or k.endswith("_char") else ("kB" if k.endswith("_kb") else ""))
            print(f"== {name}: escritura: {fr}")
        if a.app in FLING_TARGET:
            fr = fling_frames(dev, v, a.flings, FLING_TARGET[a.app])
            for k, val in fr.items():
                add(name, k, val, "ms" if k.endswith("_ms") else ("kB" if k.endswith("_kb") else ""))
            print(f"== {name}: desplazamiento: {fr}")
    load_end = host_load()

    a.out.mkdir(parents=True, exist_ok=True)
    stamp = f"{dt.datetime.now():%Y%m%d-%H%M%S}"
    path = a.out / f"perf-{a.app}-{avd}-{stamp}.csv"
    with path.open("w", newline="") as f:
        w = csv.DictWriter(f, fieldnames=["variant", "metric", "unit", "n", "median", "min", "max"])
        w.writeheader()
        w.writerows(rows)
        w.writerow({"variant": "host", "metric": "load_per_cpu", "unit": "", "n": 2,
                    "median": round((load_start + load_end) / 2, 2),
                    "min": round(min(load_start, load_end), 2), "max": round(max(load_start, load_end), 2)})
    busy = max(load_start, load_end) > 0.5
    md = [f"# Medidas {a.app} — {avd} (API {sdk}), {dt.date.today()}", "",
          f"Carga del Mac: {load_start:.2f} → {load_end:.2f} procesos listos por núcleo."
          + (" **Tiempos no comparables con otras tandas** (Mac cargado); memoria y tamaño sí."
             if busy else ""), "",
          "| Métrica | " + " | ".join(a.variants.split(",")) + " |",
          "|---|" + "---|" * len(a.variants.split(","))]
    metrics = list(dict.fromkeys(r["metric"] for r in rows))
    for m in metrics:
        cells = []
        for vname in a.variants.split(","):
            r = next((r for r in rows if r["variant"] == vname and r["metric"] == m), None)
            cells.append("—" if r is None else f"{r['median']:g} {r['unit']}".strip())
        md.append(f"| {m} | " + " | ".join(cells) + " |")
    path.with_suffix(".md").write_text("\n".join(md) + "\n")
    print(f"== {path}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
