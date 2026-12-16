#!/usr/bin/env python3
"""Actualización desde las apps Java de Ajustes y de la malla a las de Rust.

Hasta el commit 85fadd25, UnboundSettings y las pantallas de UnboundMesh eran
Java. Un teléfono que actualiza (mismo paquete, misma firma) conserva sus
datos, y la prueba comprueba que nada se pierde por el cambio de pantallas:

1. Los componentes del lanzador no cambian (los iconos de la pantalla de
   inicio y los intents explícitos apuntan a ellos): `.MainActivity` y
   `.MeshActivity` siguen siendo las entradas, ahora alias de las pantallas en
   Rust.
2. Ajustes, con el asistente ya hecho en la app Java, abre la pantalla
   principal en Rust sin asistente (mismo `ui.xml`, `setup_done`).
3. La acción OPEN_SETTINGS (notificación del túnel) abre la app en Rust, y
   repetirla con la app delante no apila otra pantalla (singleTop, como la
   app Java).
4. La malla conserva la identidad y los contactos: la pantalla en Rust
   muestra la huella y el contacto de antes, y el servicio usa el protocolo
   en Rust.
5. El historial que escribió la app Java (MessageLog) lo lee el historial en
   Rust (NativeMessageLog, desde el 2026-12-15): el mensaje enviado antes de
   actualizar sigue en el servicio y en la conversación, y su estado se
   sigue actualizando.

Uso:
    git worktree add OLD 85fadd25
    cp -R apps/mesh/src/main/jniLibs OLD/apps/mesh/src/main/
    (cd OLD/apps && ./gradlew :settings:assembleDebug :mesh:assembleDebug)
    python3 tests/ui/e2e_upgrade.py --serial emulator-5570 \\
        --old-settings OLD/apps/settings/build/outputs/apk/debug/settings-debug.apk \\
        --old-mesh OLD/apps/mesh/build/outputs/apk/debug/mesh-debug.apk

Requiere el túnel instalado (tests/lab/install-apps.sh), las APK nuevas de
`device.py` compiladas y lab_peer (cargo build -p unbound-mesh --example lab_peer).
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
from device import REPO, VARIANTS, Device  # noqa: E402
from e2e_mesh import PEER_BIN, PERMS, Peer  # noqa: E402
from e2e_mode import Checks, poll  # noqa: E402
from semantics import tagged  # noqa: E402

SETTINGS = "com.neomambi.unbound.settings"
MESH = "com.neomambi.unbound.mesh"
OPEN_SETTINGS = "com.neomambi.unbound.action.OPEN_SETTINGS"
SETUP_TITLE = "Bienvenido a Unbound OS"
CONTACT_NICK = "V"
# Sin espacios: va como argumento de `am start` por adb.
OLD_MESSAGE = "historial-de-la-app-java"


def launcher_entries(dev: Device) -> list[str]:
    """Actividades de Unbound que lista el lanzador, como las guarda Launcher3."""
    out = dev.sh("cmd package query-activities --brief --components "
                 "-a android.intent.action.MAIN -c android.intent.category.LAUNCHER")
    return sorted(line.strip() for line in out.splitlines()
                  if line.strip().startswith((SETTINGS + "/", MESH + "/")))


def lab(dev: Device, *args: str) -> list[str]:
    """Una orden del adaptador de laboratorio de la malla (solo debug) y su
    registro."""
    dev.adb("logcat", "-c")
    dev.sh(f"am start -n {MESH}/.LabMeshActivity " + " ".join(args))
    lines: list[str] = []
    for _ in range(20):
        time.sleep(1)
        out = dev.adb("logcat", "-d", "-s", "UnboundMeshLab:I")
        lines = [m.group(1) for m in re.finditer(r"UnboundMeshLab: (.*)", out)]
        if lines:
            break
    return lines


def identity(dev: Device) -> tuple[str | None, str | None]:
    lines = lab(dev, "--es cmd identity")
    url = next((x[len("identity "):] for x in lines if x.startswith("identity ")), None)
    fp = next((x[len("fingerprint "):] for x in lines if x.startswith("fingerprint ")), None)
    return url, fp


def contact_id(dev: Device, nickname: str) -> str | None:
    """Identificador del contacto con ese apodo (orden «contacts» del laboratorio)."""
    line = next((x for x in lab(dev, "--es cmd contacts") if x.startswith("contacts ")), "contacts []")
    try:
        contacts = json.loads(line[len("contacts "):])
    except ValueError:
        return None
    return next((c.get("id") for c in contacts if c.get("nickname") == nickname), None)


def inbox(dev: Device, contact: str | None) -> list[list[str]]:
    """Historial del servicio para un contacto: [sentido, id, estado, texto] por mensaje."""
    lines = lab(dev, f"--es cmd inbox --es contact {contact}")
    return [x.split(" ", 4)[1:] for x in lines if x.startswith("msg ")]


def records_of(dev: Device, package: str) -> set[str]:
    """Pantallas de `package` en la pila. El volcado nombra también actividades
    ya destruidas (historial de orientación): esas no cuentan."""
    out = dev.sh("dumpsys activity activities")
    return set(re.findall(rf"Hist +#\d+: ActivityRecord\{{(\w+) u0 {re.escape(package)}/", out))


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--serial", default="emulator-5570")
    ap.add_argument("--old-settings", required=True, type=Path)
    ap.add_argument("--old-mesh", required=True, type=Path)
    a = ap.parse_args()
    dev = Device(a.serial)
    c = Checks()
    report: dict = {"serial": a.serial}
    if not PEER_BIN.exists():
        print("falta lab_peer: cd rust && cargo build -p unbound-mesh --example lab_peer")
        return 2
    new_settings, new_mesh = VARIANTS["status"]["rust"].apk, VARIANTS["mesh"]["rust"].apk

    print("== versión Java")
    for pkg in (SETTINGS, MESH):
        dev.sh(f"pm uninstall {pkg}", check=False)
    dev.install(a.old_settings)
    dev.install(a.old_mesh)
    for p in PERMS:
        dev.sh(f"pm grant {MESH} android.permission.{p}", check=False)
    before = launcher_entries(dev)
    report["launcher_before"] = before
    c.check("Java: entradas del lanzador", before == [f"{MESH}/.MeshActivity", f"{SETTINGS}/.MainActivity"], str(before))
    # El asistente hecho, con el mismo fichero que escribe la app Java.
    dev.set_setup_done(SETTINGS, True)
    dev.sh(f"am start -W -n {SETTINGS}/.MainActivity")
    c.check("Java: Ajustes abre la pantalla principal",
            bool(poll(lambda: any(n.get("res") == f"{SETTINGS}:id/status_label" for n in dev.dump()), 8)))
    dev.sh(f"am start -W -n {MESH}/.MeshActivity")
    time.sleep(2)
    url, fp = identity(dev)
    c.check("Java: identidad de la malla", bool(url and fp), f"{url} {fp}")
    peer = Peer(CONTACT_NICK, 9)
    card = peer.cmd("url")["url"]
    peer.close()
    added = lab(dev, f"--es cmd add --es url '{card}'")
    c.check("Java: contacto añadido", any(x == "add 0" for x in added), str(added))
    contact = contact_id(dev, CONTACT_NICK)
    sent = lab(dev, f"--es cmd send --es contact {contact} --es text {OLD_MESSAGE}")
    msg_id = next((x[len("sent "):] for x in sent if x.startswith("sent ")), None)
    before_inbox = inbox(dev, contact)
    c.check("Java: mensaje enviado en el historial",
            any(m[1] == msg_id and m[3] == OLD_MESSAGE for m in before_inbox), str(before_inbox))
    report["identity_before"] = {"fingerprint": fp}

    print("== actualización a Rust")
    dev.sh(f"am force-stop {SETTINGS}")
    dev.sh(f"am force-stop {MESH}")
    dev.install(new_settings)
    dev.install(new_mesh)
    # Desde aquí: Ajustes enlaza el servicio de malla y lo arranca.
    dev.adb("logcat", "-c")
    after = launcher_entries(dev)
    report["launcher_after"] = after
    c.check("las entradas del lanzador no cambian", after == before, f"{before} → {after}")

    dev.sh(f"am start -W -n {SETTINGS}/.MainActivity")
    main_ok = poll(lambda: "state" in tagged(dev.dump(), dev.density()), 10)
    nodes = dev.dump()
    c.check("Ajustes abre la pantalla en Rust", bool(main_ok))
    c.check("sin asistente (el de la app Java ya estaba hecho)",
            not any(n.get("text") == SETUP_TITLE for n in nodes))
    dev.sh(f"am start -W -a {OPEN_SETTINGS} -p {SETTINGS}")
    dev.sh(f"am start -W -a {OPEN_SETTINGS} -p {SETTINGS}")
    time.sleep(1.0)
    recs = records_of(dev, SETTINGS)
    c.check("OPEN_SETTINGS con Ajustes delante: una sola pantalla", len(recs) == 1, str(recs))
    dev.sh("input keyevent KEYCODE_HOME")
    time.sleep(0.8)
    dev.sh(f"am start -W -a {OPEN_SETTINGS} -p {SETTINGS}")
    c.check("OPEN_SETTINGS desde Inicio abre Ajustes",
            bool(poll(lambda: "state" in tagged(dev.dump(), dev.density()), 8)))

    dev.sh(f"am start -W -n {MESH}/.MeshActivity")
    shown = poll(lambda: next((n.get("text") for n in dev.dump()
                               if (n.get("text") or "").startswith("Huella: ")), None), 15)
    shown_fp = "".join((shown or "")[len("Huella: "):].split()).lower()
    c.check("la malla muestra la misma huella", bool(fp) and shown_fp == "".join((fp or "").split()).lower(),
            f"{fp!r} ≠ {shown!r}")
    row = poll(lambda: next((n.get("text") for n in dev.dump()
                             if (n.get("text") or "").startswith(f"{CONTACT_NICK} · ")), None), 10)
    c.check("el contacto sigue en la lista", row is not None, str(row))
    proto = dev.adb("logcat", "-d", "-s", "UnboundMesh:I")
    c.check("el servicio usa el protocolo en Rust", "protocolo de malla rust" in proto,
            next((ln for ln in proto.splitlines() if "protocolo de malla" in ln), "sin registro"))
    url2, fp2 = identity(dev)
    c.check("la identidad del servicio no cambia", (url2, fp2) == (url, fp), f"{fp} → {fp2}")

    # Historial: el de la app Java, leído ahora por el de Rust.
    c.check("el servicio usa el historial en Rust", "historial rust" in proto,
            next((ln for ln in proto.splitlines() if "historial" in ln), "sin registro"))
    after_inbox = inbox(dev, contact)
    # Sentido, id y texto (el estado de entrega puede avanzar entre tanto).
    def same(m: list[str]) -> tuple[str, ...]:
        return (m[0], m[1], m[3]) if len(m) == 4 else tuple(m)
    c.check("el historial de la app Java sigue (leído en Rust)",
            [same(m) for m in after_inbox if m[1] == msg_id] == [same(m) for m in before_inbox if m[1] == msg_id]
            and bool(msg_id), f"{before_inbox} → {after_inbox}")
    dev.sh(f"am start -W -n {MESH}/.MeshActivity")
    row = poll(lambda: next((n for n in dev.dump()
                             if (n.get("text") or "").startswith(f"{CONTACT_NICK} · ")), None), 10)
    if row is not None:
        x1, y1, x2, y2 = row["bounds"]
        dev.tap((x1 + x2) // 2, (y1 + y2) // 2)
    # Las filas llevan la hora delante y el estado detrás: «hh:mm Tú: texto · …».
    shown_msg = poll(lambda: next((n.get("text") for n in dev.dump()
                                   if OLD_MESSAGE in (n.get("text") or "")), None), 10)
    c.check("la conversación en Rust muestra el mensaje de la app Java", shown_msg is not None,
            str(shown_msg))

    failed = [r for r in c.results if not r["ok"]]
    out = REPO / "tests/ui/results"
    out.mkdir(parents=True, exist_ok=True)
    path = out / f"e2e-upgrade-{dt.datetime.now():%Y%m%d-%H%M%S}.json"
    path.write_text(json.dumps({"checks": c.results, **report}, ensure_ascii=False, indent=2))
    print(f"== {len(c.results) - len(failed)}/{len(c.results)} comprobaciones → {path}")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
