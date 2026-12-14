#!/usr/bin/env python3
"""APP-6: importar un paquete de configuración firmado, con el selector de
documentos del sistema (DocumentsUI), en A (Compose), B (Rust) y A' (Java).

1. Botón «Importar configuración firmada»: en A y B, semántica igual y
   geometría a ±2 dp; en A', el mismo texto.
2. Un documento por caso (válido, firma alterada, vencido, no es un paquete,
   64 KiB justos, 64 KiB + 1):
   - el aviso de la app Java;
   - las llamadas a `importConfig` esperadas, según el registro de auditoría
     del túnel, con el uid de la variante y los bytes: una por documento
     leído y ninguna por encima de 64 KiB.
3. Cerrar el selector con atrás: ni aviso ni llamada.
4. Rotar con el selector delante: la pantalla se recrea y el documento se
   importa una vez.
5. Matar el proceso con el selector delante (`am kill`, como el sistema sin
   memoria): el resultado llega a un proceso nuevo y se importa una vez.
   Compose lo consigue con `ActivityResultRegistry`.
6. Túnel inhabilitado con el selector delante: «El servicio de túnel no está
   disponible.» y ninguna llamada.
7. Medida (informativa): de volver a la pantalla al aviso, por variante.

Uso: python3 tests/ui/e2e_import.py --serial emulator-5570

Requiere instalados:
- el túnel debug, que confía en la clave de laboratorio
  (`tests/lab/bundle/make_bundle.py keygen`);
- A (status-compose), A' (apps/settings) y B (apps/ui-settings);
- el driver de pruebas.
"""
from __future__ import annotations

import argparse
import base64
import datetime as dt
import json
import os
import re
import statistics
import subprocess
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from device import REPO, Device  # noqa: E402
from e2e_mode import TUNNEL, Checks, Screen, poll, resumed, toast_is, toasts, uid_of  # noqa: E402
from semantics import compare  # noqa: E402

PICKER = "com.google.android.documentsui"
LAB = f"{TUNNEL}/.LabControlActivity"
MAX_IMPORT = 64 * 1024
IMPORT_CONFIG = "Importar configuración firmada"
OK = "Configuración importada y verificada."
BAD_SIGNATURE = "Firma no válida: no se importó nada."
EXPIRED = "Configuración vencida o reloj incorrecto."
INVALID = "Archivo no válido."
TUNNEL_MISSING = "El servicio de túnel no está disponible."
OUT = REPO / "tests/lab/out/import"
PREFIX = "unbound-e2e-"
WINDOW_EVENT = 32


def make_documents() -> dict[str, Path]:
    """Paquetes de prueba firmados con la clave de laboratorio. El proveedor
    no existe (10.0.2.2:51999): importarlo no conecta nada."""
    OUT.mkdir(parents=True, exist_ok=True)
    tool = REPO / "tests/lab/bundle/make_bundle.py"
    rnd = lambda: base64.b64encode(os.urandom(32)).decode()  # noqa: E731
    docs = {k: OUT / f"{PREFIX}{k}.unbound" for k in ("valido", "firma", "vencido", "texto", "64k", "64k1")}
    for name, days in (("valido", 7), ("vencido", -1)):
        subprocess.run(
            [sys.executable, "-I", str(tool), "bundle", "--name", "e2e", "--endpoint", "10.0.2.2:51999",
             "--server-pub", rnd(), "--address", "10.99.0.2/32", "--dns", "10.99.0.1",
             "--lab-private-key", rnd(), "--days", str(days), "--out", str(docs[name])],
            check=True, capture_output=True,
        )
    # La misma firma sobre otro contenido.
    outer = json.loads(docs["valido"].read_text())
    payload = json.loads(base64.b64decode(outer["payload"]))
    payload["expires_at"] += 1
    outer["payload"] = base64.b64encode(json.dumps(payload, separators=(",", ":")).encode()).decode()
    docs["firma"].write_text(json.dumps(outer))
    docs["texto"].write_text("hola\n")
    docs["64k"].write_bytes(b"u" * MAX_IMPORT)
    docs["64k1"].write_bytes(b"u" * (MAX_IMPORT + 1))
    return docs


def import_lines(dev: Device) -> list[tuple[int, int, int]]:
    """(uid, bytes, resultado) de cada `importConfig` desde el último `logcat -c`."""
    out = dev.adb("logcat", "-d", "-s", "UnboundControl:I")
    return [tuple(map(int, m.groups()))
            for m in re.finditer(r"importConfig uid=(\d+) bytes=(-?\d+) resultado=(-?\d+)", out)]


def lab(dev: Device, extra: str) -> None:
    dev.sh(f"am start -W -n {LAB} {extra}", check=False)
    time.sleep(0.5)


def import_button(s: Screen) -> tuple[int, int]:
    res = "import" if s.name != "java" else f"{s.v.package}:id/import_config"
    n = poll(lambda: next((n for n in s.nodes() if n.get("res") == res), None), 8)
    if not n:
        raise KeyError(f"{s.name}: no está el botón de importar")
    l, t, r, b = n["bounds"]
    return (l + r) // 2, (t + b) // 2


def in_picker(dev: Device) -> bool:
    return resumed(dev) == PICKER


def file_center(dev: Device, name: str) -> tuple[int, int] | None:
    """Busca el documento en el selector, en vista de lista (en cuadrícula
    los títulos quedan fuera de la pantalla y la miniatura abre la vista
    previa). Si no está a la vista, abre «Descargas» desde las raíces."""
    w, h = dev.screen_px()
    for _ in range(6):
        nodes = dev.dump()
        hit = next((n for n in nodes if n.get("text") == name and n.get("res") == "android:id/title"), None)
        if hit and hit["bounds"][1] < hit["bounds"][3] <= h:
            l, t, r, b = hit["bounds"]
            return (l + r) // 2, (t + b) // 2
        as_list = next((n for n in nodes if n.get("desc") == "List view"), None)
        roots = next((n for n in nodes if n.get("desc") == "Show roots"), None)
        downloads = next((n for n in nodes if n.get("text") == "Downloads" and n.get("res") == "android:id/title"), None)
        listing = any(n.get("text") == "Files in Downloads" for n in nodes)
        if listing and not as_list and not downloads:
            # En «Descargas» pero por debajo del borde, o sin crear aún (en
            # horizontal caben pocas filas): se desplaza sin lanzar.
            dev.swipe(w // 2, int(h * 0.8), int(h * 0.45), 600)
            time.sleep(1.0)
            continue
        target = downloads or as_list or roots
        if target is None:
            time.sleep(1.0)
            continue
        l, t, r, b = target["bounds"]
        dev.tap((l + r) // 2, (t + b) // 2)
        time.sleep(1.5)
    return None


def close_picker(dev: Device) -> None:
    for _ in range(4):
        if not in_picker(dev):
            return
        dev.sh("input keyevent KEYCODE_BACK")
        time.sleep(1.0)


def open_picker(s: Screen) -> bool:
    close_picker(s.dev)
    s.open()
    x, y = import_button(s)
    s.dev.tap(x, y)
    return bool(poll(lambda: in_picker(s.dev), 8))


def latency_ms(evs: list[dict], package: str) -> int | None:
    """De la primera ventana de la app al aviso."""
    back = next((e["t"] for e in evs if e["type"] == WINDOW_EVENT and e.get("pkg") == package), None)
    toast = next((e["t"] for e in evs if e["type"] == 64 and e.get("pkg") == package), None)
    return toast - back if back is not None and toast is not None else None


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--serial", default="emulator-5570")
    a = ap.parse_args()
    dev = Device(a.serial)
    c = Checks()
    report: dict = {"serial": a.serial, "latency_ms": {}}

    if not (REPO / "tests/lab/out/lab-signing.pem").exists():
        print("falta la clave de laboratorio: python3 -I tests/lab/bundle/make_bundle.py keygen")
        return 2
    docs = make_documents()
    dev.sh(f"pm enable {TUNNEL}", check=False)
    dev.sh(f"rm -f /sdcard/Download/{PREFIX}*", check=False)
    for p in docs.values():
        dev.adb("push", str(p), "/sdcard/Download/")
    dev.rotate(0)
    lab(dev, "--ez clear true")
    J, A, B = Screen(dev, "java"), Screen(dev, "compose"), Screen(dev, "rust")
    java_pkg = J.v.package
    dev.sh(
        f"run-as {java_pkg} sh -c 'mkdir -p shared_prefs && printf "
        "\"<?xml version=\\\"1.0\\\" encoding=\\\"utf-8\\\" standalone=\\\"yes\\\" ?>"
        "<map><boolean name=\\\"setup_done\\\" value=\\\"true\\\" /></map>\" > shared_prefs/ui.xml'",
        check=False,
    )
    uids = {s.name: uid_of(dev, s.v.package) for s in (J, A, B)}

    print("== 1. botón")
    for s in (J, A, B):
        c.check(f"{s.name}: pantalla verificada", s.open(fresh=True))
    A.open()
    a_sem = {k: v for k, v in A.sem().items() if k == "import"}
    B.open()
    b_sem = {k: v for k, v in B.sem().items() if k == "import"}
    c.check("B: botón con el texto de A'", b_sem.get("import", {}).get("text") == IMPORT_CONFIG, str(b_sem))
    behaviour, geometry = compare(a_sem, b_sem)
    c.check("botón: semántica igual a Compose", bool(a_sem) and not behaviour, "; ".join(behaviour))
    c.check("botón: geometría igual a Compose (±2 dp)", not geometry, "; ".join(geometry))
    J.open()
    jn = next((n for n in J.nodes() if n.get("res") == f"{java_pkg}:id/import_config"), {})
    c.check("A': botón con el mismo texto", (jn.get("text") or "").lower() == IMPORT_CONFIG.lower(), str(jn.get("text")))

    cases = [
        ("valido", OK, 0),
        ("firma", BAD_SIGNATURE, 3),
        ("vencido", EXPIRED, 4),
        ("texto", INVALID, 5),
        ("64k", INVALID, 5),
        ("64k1", INVALID, None),
    ]
    print("== 2. documentos")
    for s in (B, A, J):
        report["latency_ms"][s.name] = []
        for key, want, code in cases:
            name = docs[key].name
            if not open_picker(s):
                c.check(f"{s.name}/{key}: se abre el selector", False, resumed(dev))
                continue
            xy = file_center(dev, name)
            if not c.check(f"{s.name}/{key}: el documento está en el selector", xy is not None):
                close_picker(dev)
                continue
            evs = dev.events_during(lambda: dev.tap(*xy), 5000)
            got = toasts(evs, s.v.package)
            lines = import_lines(dev)
            size = docs[key].stat().st_size
            want_lines = [] if code is None else [(uids[s.name], size, code)]
            c.check(f"{s.name}/{key}: aviso «{want}»", toast_is(got, want), str(got))
            c.check(f"{s.name}/{key}: importConfig {'ninguno' if code is None else code}", lines == want_lines, str(lines))
            ms = latency_ms(evs, s.v.package)
            if ms is not None:
                report["latency_ms"][s.name].append(ms)
            if key == "valido":
                lab(dev, "--ez clear true")

    print("== 3. cerrar el selector")
    for s in (B, A, J):
        if not c.check(f"{s.name}: se abre el selector", open_picker(s)):
            continue

        def back() -> None:
            for _ in range(3):
                if not in_picker(dev):
                    break
                dev.sh("input keyevent KEYCODE_BACK")
                time.sleep(1.0)

        evs = dev.events_during(back, 4000)
        c.check(f"{s.name}: atrás vuelve a la pantalla", resumed(dev) == s.v.package, resumed(dev))
        c.check(f"{s.name}: sin aviso ni importConfig", not toasts(evs, s.v.package) and not import_lines(dev),
                f"{toasts(evs, s.v.package)} {import_lines(dev)}")

    name = docs["valido"].name
    size = docs["valido"].stat().st_size
    print("== 4. rotar con el selector delante")
    for s in (B, A, J):
        if not c.check(f"{s.name}: se abre el selector", open_picker(s)):
            continue
        dev.rotate(1)
        time.sleep(2.0)
        xy = file_center(dev, name)
        if not c.check(f"{s.name}: el documento está en el selector girado", xy is not None):
            close_picker(dev)
            dev.rotate(0)
            continue
        evs = dev.events_during(lambda: dev.tap(*xy), 6000)
        c.check(f"{s.name}: tras rotar, aviso «{OK}»", toast_is(toasts(evs, s.v.package), OK), str(toasts(evs, s.v.package)))
        c.check(f"{s.name}: tras rotar, un importConfig", import_lines(dev) == [(uids[s.name], size, 0)], str(import_lines(dev)))
        dev.rotate(0)
        time.sleep(1.5)
        lab(dev, "--ez clear true")

    print("== 5. muerte del proceso con el selector delante")
    for s in (B, A, J):
        if not c.check(f"{s.name}: se abre el selector", open_picker(s)):
            continue
        before = dev.pid(s.v.package)
        killed = dev.kill_background(s.v.package)
        c.check(f"{s.name}: proceso muerto en segundo plano", killed, str(dev.pid(s.v.package)))
        xy = file_center(dev, name)
        if not c.check(f"{s.name}: el documento está en el selector", xy is not None):
            close_picker(dev)
            continue
        evs = dev.events_during(lambda: dev.tap(*xy), 12000)
        after = dev.pid(s.v.package)
        c.check(f"{s.name}: proceso nuevo", after is not None and after != before, f"{before} → {after}")
        got = toasts(evs, s.v.package)
        c.check(f"{s.name}: tras morir, aviso «{OK}»", toast_is(got, OK), str(got))
        c.check(f"{s.name}: tras morir, un importConfig", import_lines(dev) == [(uids[s.name], size, 0)], str(import_lines(dev)))
        lab(dev, "--ez clear true")

    print("== 6. túnel inhabilitado con el selector delante")
    for s in (B, A, J):
        if not c.check(f"{s.name}: se abre el selector", open_picker(s)):
            continue
        dev.adb("logcat", "-c")
        dev.sh(f"pm disable-user --user 0 {TUNNEL}")
        try:
            xy = file_center(dev, name)
            if not c.check(f"{s.name}: el documento está en el selector", xy is not None):
                close_picker(dev)
                continue
            evs = dev.events_during(lambda: dev.tap(*xy), 15000)
            got = toasts(evs, s.v.package)
            c.check(f"{s.name}: sin túnel, aviso «{TUNNEL_MISSING}»", toast_is(got, TUNNEL_MISSING), str(got))
            c.check(f"{s.name}: sin túnel, ningún importConfig", not import_lines(dev), str(import_lines(dev)))
        finally:
            dev.sh(f"pm enable {TUNNEL}")
            time.sleep(2.0)

    lab(dev, "--ez clear true")
    dev.sh(f"rm -f /sdcard/Download/{PREFIX}*", check=False)
    for k, v in report["latency_ms"].items():
        if v:
            print(f"== latencia {k}: {v} ms (mediana {statistics.median(v)})")
    ok = sum(r["ok"] for r in c.results)
    report["checks"] = c.results
    out = REPO / "tests/ui/results" / f"e2e-import-{dt.datetime.now():%Y%m%d-%H%M%S}.json"
    out.write_text(json.dumps(report, ensure_ascii=False, indent=1))
    print(f"== {ok}/{len(c.results)} comprobaciones → {out}")
    return 0 if ok == len(c.results) else 1


if __name__ == "__main__":
    sys.exit(main())
