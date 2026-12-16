#!/usr/bin/env python3
"""Mensajes entre dos emuladores solo por Bluetooth LE.

Los emuladores comparten una radio Bluetooth virtual (netsim, la de Android
Emulator), así que el transporte real de la app (`BleTransport`: anuncio,
escaneo, GATT de cliente y de servidor) funciona de extremo a extremo entre
dos de ellos. Aquí no hay adaptador TCP de laboratorio: si un mensaje llega,
llegó por Bluetooth. No mide alcance, interferencias ni las pilas Bluetooth de
cada fabricante: eso pide teléfonos.

Comprueba:
1. intercambio de contactos, un mensaje en cada sentido y su acuse;
2. mensajes largos (muchos fragmentos) y una ráfaga, completos y en orden;
3. Bluetooth apagado y encendido en cualquiera de los dos lados, y encendido
   con el servicio ya arrancado: la malla vuelve sola;
4. proceso muerto y arrancado de nuevo, y servicio detenido con enlaces abiertos;
5. un teléfono que no puede anunciarse: un solo enlace para los dos sentidos.

Uso: python3 tests/ui/e2e_mesh_ble.py [--a emulator-5570] [--b emulator-5560] [--impl java] [--label NOMBRE]

Borra los datos de la malla (debug) en los dos emuladores: solo identidades y
mensajes de prueba.
"""

from __future__ import annotations

import argparse
import datetime as dt
import json
import random
import re
import string
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from device import REPO, Device  # noqa: E402
from e2e_mode import Checks, poll  # noqa: E402

MESH = "com.neomambi.unbound.mesh"
LAB_JSON = f"/sdcard/Android/data/{MESH}/files/lab.json"
DELIVERED = "3"  # MessageState.DELIVERED: acuse cifrado del destinatario
PERMISSIONS = ("BLUETOOTH_SCAN", "BLUETOOTH_CONNECT", "BLUETOOTH_ADVERTISE", "POST_NOTIFICATIONS")


class Node:
    """La malla de un emulador, por las órdenes de laboratorio."""

    def __init__(self, serial: str, name: str):
        self.dev, self.name = Device(serial), name
        self.contact = ""
        self.started = ""

    def lab(self, *args: str, timeout: float = 12) -> list[str]:
        """Como `e2e_upgrade.lab`, sin esperas de un segundo: aquí se miden tiempos."""
        self.dev.adb("logcat", "-c")
        self.dev.sh(f"am start -n {MESH}/.LabMeshActivity " + " ".join(args))
        end = time.time() + timeout
        while time.time() < end:
            out = self.dev.adb("logcat", "-d", "-s", "UnboundMeshLab:I")
            lines = [m.group(1) for m in re.finditer(r"UnboundMeshLab: (.*)", out)]
            # «inbox» acaba en una línea propia; las demás órdenes dan una o dos.
            if lines and ("inbox" not in " ".join(args) or lines[-1] == "inbox end"):
                return lines
            time.sleep(0.1)
        return []

    def one(self, prefix: str, *args: str) -> str:
        return next((x[len(prefix) + 1:] for x in self.lab(*args) if x.startswith(prefix + " ")), "")

    def service_log(self) -> str:
        return self.dev.adb("logcat", "-d", "-s", "UnboundMesh:V", "AndroidRuntime:E")

    def fresh(self) -> None:
        """Datos borrados, permisos concedidos, sin adaptador de laboratorio."""
        self.dev.sh(f"am force-stop {MESH}")
        self.dev.sh(f"pm clear {MESH}")
        for p in PERMISSIONS:
            self.dev.sh(f"pm grant {MESH} android.permission.{p}", check=False)
        self.dev.sh(f"rm -f {LAB_JSON}")
        self.start()

    def start(self) -> None:
        self.dev.adb("logcat", "-c")
        self.dev.sh(f"am start -n {MESH}/.LabMeshActivity --es cmd queue")
        poll(lambda: "UnboundMeshLab" in self.dev.adb("logcat", "-d", "-s", "UnboundMeshLab:I"), 15)
        time.sleep(0.5)
        self.started = self.service_log()

    def bluetooth(self, on: bool) -> None:
        self.dev.sh(f"cmd bluetooth_manager {'enable' if on else 'disable'}")
        self.dev.sh(f"cmd bluetooth_manager wait-for-state:STATE_{'ON' if on else 'OFF'}", timeout=60)

    def send(self, text: str, ttl: int = 3_600_000) -> str:
        return self.one("sent", f"--es cmd send --es contact {self.contact} --es text {text} --el ttl {ttl}")

    def state(self, msg: str) -> str:
        return self.one("state", f"--es cmd state --es id {msg}").split(" ")[-1]

    def delivered(self, msg: str, timeout: float) -> bool:
        return bool(msg) and bool(poll(lambda: self.state(msg) == DELIVERED, timeout, 0.1))

    def received(self) -> list[tuple[str, str]]:
        rows = [x.split(" ", 4) for x in self.lab(f"--es cmd inbox --es contact {self.contact}")
                if x.startswith("msg in ")]
        return [(r[2], r[4] if len(r) > 4 else "") for r in rows]


def exchange(c: Checks, report: dict, name: str, src: Node, dst: Node, text: str, timeout: float) -> None:
    """Un mensaje: llega con su texto y vuelve el acuse. Guarda cuánto tardó."""
    t0 = time.time()
    msg = src.send(text)
    ok = src.delivered(msg, timeout)
    took = round(time.time() - t0, 1)
    report["seconds"][name] = took if ok else None
    c.check(f"{name}: entregado ({took} s)", ok, f"estado {src.state(msg) if msg else 'sin enviar'}")
    # El registro de Android corta las líneas a unos 4.000 caracteres.
    got = next((t for i, t in dst.received() if i == msg), None)
    same = got is not None and (got == text if len(text) < 3_500 else text.startswith(got[:3_000]) and len(got) > 3_000)
    c.check(f"{name}: el texto es el mismo", same, f"{None if got is None else len(got)} caracteres")


def noise(n: int) -> str:
    """Texto que DEFLATE casi no reduce: los fragmentos son los de su tamaño."""
    r = random.Random(n)
    return "".join(r.choices(string.ascii_letters + string.digits, k=n))


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--a", default="emulator-5570")
    ap.add_argument("--b", default="emulator-5560")
    ap.add_argument("--impl", choices=("rust", "java"), default="rust",
                    help="la que trae la app instalada (java: -Punbound.nativeMesh=false)")
    ap.add_argument("--label", default="")
    args = ap.parse_args()
    a, b = Node(args.a, "A"), Node(args.b, "B")
    c = Checks()
    report: dict = {"label": args.label, "impl": args.impl, "seconds": {}}

    print("== 1. Contactos y un mensaje en cada sentido")
    for n in (a, b):
        n.dev.adb("logcat", "-b", "crash", "-c")
        n.bluetooth(True)
        n.fresh()
        c.check(f"{n.name}: transporte Bluetooth en {args.impl}", f"transporte Bluetooth {args.impl}" in n.started,
                n.started[-200:])
        c.check(f"{n.name}: Bluetooth en marcha", "BLE activo" in n.started, n.started[-200:])
    urls = [n.one("identity", "--es cmd identity") for n in (a, b)]
    c.check("A añade a B", a.one("add", f"--es cmd add --es url '{urls[1]}'") == "0")
    c.check("B añade a A", b.one("add", f"--es cmd add --es url '{urls[0]}'") == "0")
    for n in (a, b):
        contacts = json.loads(n.one("contacts", "--es cmd contacts") or "[]")
        n.contact = contacts[0]["id"] if contacts else ""
    exchange(c, report, "A→B", a, b, "hola-por-bluetooth", 30)
    exchange(c, report, "B→A", b, a, "recibido-por-bluetooth", 30)

    print("== 2. Mensajes largos y ráfaga")
    exchange(c, report, "A→B 3.000 octetos", a, b, noise(3_000), 60)
    exchange(c, report, "B→A 16.000 octetos", b, a, noise(16_000), 60)
    exchange(c, report, "A→B 16.000 octetos", a, b, noise(16_000), 60)
    t0 = time.time()
    ids = [a.send(f"rafaga-{i:02d}") for i in range(20)]
    want = [f"rafaga-{i:02d}" for i in range(20)]

    def burst() -> list[str]:
        return [t for i, t in b.received() if i in ids]

    poll(lambda: len(burst()) == 20, 60)
    report["seconds"]["ráfaga de 20"] = round(time.time() - t0, 1)
    got = burst()
    c.check(f"ráfaga de 20: completa y en orden ({report['seconds']['ráfaga de 20']} s)", got == want, str(got))

    print("== 3. Bluetooth apagado y encendido")
    for src, dst in ((a, b), (b, a)):
        dst.bluetooth(False)
        time.sleep(2)
        msg = src.send(f"con-{dst.name}-apagado")
        time.sleep(6)
        c.check(f"{dst.name} sin Bluetooth: el mensaje de {src.name} espera",
                bool(msg) and src.state(msg) != DELIVERED, src.state(msg))
        t0 = time.time()
        dst.bluetooth(True)
        ok = src.delivered(msg, 60)
        took = round(time.time() - t0, 1)
        report["seconds"][f"{dst.name} vuelve a encender"] = took if ok else None
        c.check(f"{dst.name} enciende Bluetooth: el mensaje llega solo ({took} s)", ok, src.state(msg))
    # Servicio arrancado con Bluetooth apagado, como un teléfono que lo enciende después.
    b.dev.sh(f"am force-stop {MESH}")
    b.bluetooth(False)
    b.start()
    c.check("B arranca sin Bluetooth y no se cierra",
            "FATAL" not in b.started and bool(b.dev.pid(MESH)), b.started[-200:])
    msg = a.send("con-B-arrancado-sin-bluetooth")
    t0 = time.time()
    b.bluetooth(True)
    ok = a.delivered(msg, 60)
    took = round(time.time() - t0, 1)
    report["seconds"]["B arrancó sin Bluetooth"] = took if ok else None
    c.check(f"B lo enciende con el servicio en marcha: el mensaje llega ({took} s)", ok, a.state(msg))

    print("== 4. Proceso muerto")
    b.dev.sh(f"am force-stop {MESH}")
    msg = a.send("con-B-muerto")
    time.sleep(5)
    c.check("B muerto: el mensaje de A espera", bool(msg) and a.state(msg) != DELIVERED, a.state(msg))
    t0 = time.time()
    b.start()
    ok = a.delivered(msg, 60)
    took = round(time.time() - t0, 1)
    report["seconds"]["B arranca de nuevo"] = took if ok else None
    c.check(f"B arranca de nuevo: el mensaje llega ({took} s)", ok, a.state(msg))
    time.sleep(5)  # que haya enlaces abiertos
    c.check("A: el servicio se detiene", a.one("stop", "--es cmd stop") == "true")
    time.sleep(3)
    crash = a.dev.adb("logcat", "-d", "-b", "crash")
    c.check("A: se detiene con enlaces abiertos sin cerrarse", f"Process: {MESH}" not in crash, crash[-900:])
    for n in (a, b):
        crash = n.dev.adb("logcat", "-d", "-b", "crash")
        c.check(f"{n.name}: ningún cierre de la malla", f"Process: {MESH}" not in crash, crash[-300:])

    print("== 5. Un solo enlace: A no puede anunciarse, como algunos teléfonos antiguos")
    a.dev.sh(f"am force-stop {MESH}")
    a.dev.sh(f"mkdir -p {LAB_JSON.rsplit('/', 1)[0]}")
    a.dev.sh(f"echo '{{\"advertise\": false}}' > {LAB_JSON}")
    try:
        a.start()
        c.check("A no se anuncia", "sin anunciante BLE" in a.started, a.started[-200:])
        exchange(c, report, "A→B, un enlace", a, b, "un-solo-enlace", 60)
        exchange(c, report, "B→A, un enlace", b, a, "respuesta-por-un-enlace", 60)
        exchange(c, report, "A→B 16.000 octetos, un enlace", a, b, noise(16_000), 60)
        exchange(c, report, "B→A 16.000 octetos, un enlace", b, a, noise(16_000), 60)
    finally:
        a.dev.sh(f"rm -f {LAB_JSON}")

    failed = [r for r in c.results if not r["ok"]]
    out = REPO / "tests/ui/results"
    out.mkdir(parents=True, exist_ok=True)
    path = out / f"e2e-mesh-ble-{dt.datetime.now():%Y%m%d-%H%M%S}.json"
    path.write_text(json.dumps({"checks": c.results, **report}, ensure_ascii=False, indent=2))
    print(f"== {len(c.results) - len(failed)}/{len(c.results)} comprobaciones → {path}")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
