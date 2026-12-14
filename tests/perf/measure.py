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

Cada medida se repite N veces y se informa la mediana. Escribe un CSV y un
resumen en Markdown en tests/perf/results/.

Uso:
    python3 tests/perf/measure.py --serial emulator-5570 [--runs 10] [--variants compose,rust]
"""

from __future__ import annotations

import argparse
import csv
import datetime as dt
import re
import statistics
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "ui"))
from device import REPO, VARIANTS, Device, Variant  # noqa: E402
from semantics import tagged  # noqa: E402


def cold_start(dev: Device, v: Variant, runs: int) -> list[int]:
    times = []
    for i in range(runs + 1):
        dev.sh(f"am force-stop {v.package}")
        time.sleep(0.8)
        out = dev.sh(f"am start -W -S -n {v.activity}")
        m = re.search(r"TotalTime: (\d+)", out)
        if m and i > 0:  # la primera calienta cachés del sistema
            times.append(int(m.group(1)))
        time.sleep(1.2)
    dev.sh(f"am force-stop {v.package}")
    return times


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


def frames(dev: Device, v: Variant, taps: int) -> dict[str, float]:
    dev.sh(f"am force-stop {v.package}")
    dev.sh(f"am start -W -n {v.activity}")
    time.sleep(2.0)
    s = tagged(dev.dump(), dev.density())
    x, y, w, h = s["add"]["box_dp"]
    den = dev.density()
    cx, cy = round((x + w / 2) * den), round((y + h / 2) * den)
    dev.sh(f"dumpsys gfxinfo {v.package} reset")
    for _ in range(taps):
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


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--serial", default="emulator-5570")
    ap.add_argument("--app", default="counter")
    ap.add_argument("--variants", default="compose,rust")
    ap.add_argument("--runs", type=int, default=10)
    ap.add_argument("--taps", type=int, default=30)
    ap.add_argument("--no-install", action="store_true")
    ap.add_argument("--out", type=Path, default=REPO / "tests/perf/results")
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

    for name in a.variants.split(","):
        v = VARIANTS[a.app][name]
        print(f"== {name}")
        if not a.no_install:
            dev.install(v.apk)
        add(name, "apk_bytes", v.apk.stat().st_size, "B")
        for mode in ("verify", "speed"):
            dev.sh(f"cmd package compile -m {mode} -f {v.package}")
            t = cold_start(dev, v, a.runs)
            print(f"   arranque en frío ({mode}): mediana {statistics.median(t)} ms {t}")
            add(name, f"cold_start_{mode}_ms", t, "ms")
        mem = memory(dev, v, max(3, a.runs // 2))
        for k, vals in mem.items():
            add(name, k, vals, "kB")
        print(f"   PSS total: mediana {statistics.median(mem['pss_total_kb'])} kB")
        fr = frames(dev, v, a.taps)
        for k, val in fr.items():
            add(name, k, val, "ms" if k.endswith("_ms") else "")
        print(f"   fotogramas: {fr}")

    a.out.mkdir(parents=True, exist_ok=True)
    stamp = f"{dt.datetime.now():%Y%m%d-%H%M%S}"
    path = a.out / f"perf-{a.app}-{avd}-{stamp}.csv"
    with path.open("w", newline="") as f:
        w = csv.DictWriter(f, fieldnames=["variant", "metric", "unit", "n", "median", "min", "max"])
        w.writeheader()
        w.writerows(rows)
    md = [f"# Medidas {a.app} — {avd} (API {sdk}), {dt.date.today()}", "",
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
