#!/usr/bin/env python3
"""Cuánto tarda un mensaje entre dos emuladores por Bluetooth LE, por versión.

Alterna las APK de la malla que se le dan (A B A B …), para que la carga del
Mac afecte a todas por igual, y en cada vuelta envía mensajes cortos y de
16.000 octetos en los dos sentidos. El tiempo va desde que el nodo acepta el
mensaje hasta que tiene el acuse cifrado del destinatario, consultado cada
0,1 s por `adb`: sirve para comparar versiones, no como cifra absoluta.

Uso: python3 tests/perf/mesh_ble.py antes=RUTA.apk ahora=RUTA.apk [--rounds 3] [--n 5]

Los dos emuladores deben tener ya un contacto cada uno
(`tests/ui/e2e_mesh_ble.py` los deja así).
"""

from __future__ import annotations

import argparse
import datetime as dt
import json
import random
import statistics
import string
import sys
import time
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(REPO / "tests/ui"))
from e2e_mesh_ble import Node  # noqa: E402


def text(n: int) -> str:
    return "".join(random.choices(string.ascii_letters + string.digits, k=n))


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("apks", nargs="+", help="NOMBRE=RUTA")
    ap.add_argument("--a", default="emulator-5570")
    ap.add_argument("--b", default="emulator-5560")
    ap.add_argument("--rounds", type=int, default=3)
    ap.add_argument("--n", type=int, default=5)
    args = ap.parse_args()
    apks = [x.split("=", 1) for x in args.apks]
    a, b = Node(args.a, "A"), Node(args.b, "B")
    cases = [("A→B corto", a, b, 20), ("B→A corto", b, a, 20), ("A→B 16.000", a, b, 16_000), ("B→A 16.000", b, a, 16_000)]
    times: dict[str, dict[str, list[float]]] = {name: {c[0]: [] for c in cases} for name, _ in apks}
    lost = {name: 0 for name, _ in apks}
    for _ in range(args.rounds):
        for name, apk in apks:
            for n in (a, b):
                n.dev.adb("install", "-r", "-g", apk)
                n.start()
                n.contact = json.loads(n.one("contacts", "--es cmd contacts"))[0]["id"]
            time.sleep(12)  # que se abran los dos enlaces
            for case, src, _dst, size in cases:
                for _ in range(args.n):
                    msg = src.send(text(size))
                    t0 = time.time()
                    if src.delivered(msg, 30):
                        times[name][case].append(round(time.time() - t0, 2))
                    else:
                        lost[name] += 1
    report = {"rounds": args.rounds, "n": args.n, "lost": lost, "times": times}
    for case, *_ in cases:
        print(case, " ".join(
            f"| {name}: mediana {statistics.median(v[case]):.2f} s, máx. {max(v[case]):.2f} (n={len(v[case])})"
            for name, v in times.items() if v[case]))
    print("sin entregar:", lost)
    out = REPO / "tests/perf/results"
    out.mkdir(parents=True, exist_ok=True)
    path = out / f"mesh-ble-{dt.datetime.now():%Y%m%d-%H%M%S}.json"
    path.write_text(json.dumps(report, ensure_ascii=False, indent=2))
    print("→", path)
    return 0


if __name__ == "__main__":
    sys.exit(main())
