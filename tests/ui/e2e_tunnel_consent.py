#!/usr/bin/env python3
"""Muerte del proceso del túnel con y sin consentimiento VPN.

Android rearranca `TunnelService` por su cuenta (START_STICKY) cuando su
proceso muere. Si entre tanto el túnel perdió el consentimiento VPN (otra app
tomó la VPN, o se retiró el permiso), `startForeground` con el tipo
`systemExempted` lanzaba SecurityException en Android 14+ y la app entraba en
un bucle de cierres («keeps stopping») que arrastraba al servicio de control:
Ajustes se quedaba sin estado. Desde el 2026-12-15 el servicio se para sin
crear nada.

1. Sin consentimiento: tras `kill -9`, con Ajustes delante (enlaza el
   control, en el mismo proceso), ningún cierre, el túnel no queda en marcha
   y el vigía no lo rearranca. Android no siempre programa su propio
   rearranque; si lo hace, el servicio se para (queda en el informe).
1 bis. Ese arranque, provocado: un `startService` normal sin consentimiento
   (`LabControlActivity --ez plain_start true`, solo debug). El servicio
   registra «sin consentimiento VPN: el túnel no arranca», se para y no hay
   cierres. Con el `TunnelService` anterior: dos cierres seguidos.
2. Con consentimiento: tras `kill -9`, el vigía rearranca el túnel y no hay
   cierres.

Uso: python3 tests/ui/e2e_tunnel_consent.py [--serial emulator-5570]

Requiere el túnel debug instalado (tests/ui/install.sh).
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
from device import REPO, Device  # noqa: E402
from e2e_mode import Checks  # noqa: E402

TUNNEL = "com.neomambi.unbound.tunnel"
SETTINGS = "com.neomambi.unbound.settings"
NO_CONSENT = "sin consentimiento VPN: el túnel no arranca"


def running(dev: Device) -> bool:
    """TunnelService creado en un proceso (no el registro que Android deja,
    con `app=null`, mientras decide si lo rearranca)."""
    out = dev.sh(f"dumpsys activity services {TUNNEL}")
    m = re.search(r"\* ServiceRecord\{\w+ u0 " + re.escape(TUNNEL) + r"/\.TunnelService.*?(?=\n  \* |\Z)", out, re.S)
    return bool(m) and re.search(r"\n\s+app=ProcessRecord", m.group(0)) is not None


def wait(fn, timeout: float, step: float = 0.5):
    end = time.time() + timeout
    while time.time() < end:
        v = fn()
        if v:
            return v
        time.sleep(step)
    return None


def crashes(dev: Device) -> list[str]:
    out = dev.adb("logcat", "-d", "-b", "crash")
    return [ln for ln in out.splitlines() if "Process: " + TUNNEL in ln]


def kill(dev: Device) -> str:
    pid = dev.sh(f"pidof {TUNNEL}", check=False).strip()
    dev.adb("logcat", "-c")
    dev.adb("logcat", "-b", "crash", "-c")
    if pid:
        dev.sh(f"run-as {TUNNEL} kill -9 {pid}", check=False)
    return pid


def start_tunnel(dev: Device, c: Checks, name: str) -> None:
    """Túnel parado del todo y arrancado de nuevo, con consentimiento, en solo malla."""
    dev.sh(f"am force-stop {TUNNEL}")
    dev.sh(f"appops set {TUNNEL} ACTIVATE_VPN allow")
    dev.sh(f"am start -n {TUNNEL}/.LabControlActivity --ei mode 3")
    c.check(f"{name}: el túnel arranca (solo malla)", bool(wait(lambda: running(dev), 15)))


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--serial", default="emulator-5570")
    a = ap.parse_args()
    dev = Device(a.serial)
    c = Checks()
    report: dict = {}
    before = (re.search(r"ACTIVATE_VPN: (\w+)", dev.sh(f"appops get {TUNNEL} ACTIVATE_VPN")) or [None, "default"])[1]
    try:
        # 1. Sin consentimiento, con el túnel recién arrancado desde una
        #    actividad (como lo deja Ajustes al elegir un modo).
        start_tunnel(dev, c, "sin consentimiento")
        dev.sh(f"appops set {TUNNEL} ACTIVATE_VPN default")
        report["pid_1"] = kill(dev)
        # Android rearranca el servicio en cuanto vuelve a crear el proceso;
        # lo hace para el control, que Ajustes enlaza al abrirse. Así se veía
        # en el teléfono: al abrir Ajustes, bucle de cierres.
        dev.set_setup_done(SETTINGS, True)
        dev.sh(f"am start -W -n {SETTINGS}/.MainActivity")
        t0 = time.time()
        wait(lambda: NO_CONSENT in dev.adb("logcat", "-d", "-s", "UnboundTunnel:V") or crashes(dev), 60, 1)
        report["restart_after_s"] = round(time.time() - t0, 1)
        time.sleep(10)
        logged = NO_CONSENT in dev.adb("logcat", "-d", "-s", "UnboundTunnel:V")
        report["crashes"] = crashes(dev)
        # Informativo: con esta versión Android no siempre programa el
        # rearranque (si lo hace, el servicio se para; con la anterior se
        # cerraba en bucle).
        report["system_restart_stopped_cleanly"] = logged
        c.check("sin consentimiento: ningún cierre", report["crashes"] == [], str(report["crashes"][:2]))
        c.check("sin consentimiento: el túnel no queda en marcha", wait(lambda: not running(dev), 10) is not None)
        guard = dev.adb("logcat", "-d", "-s", "UnboundGuard:V")
        c.check("sin consentimiento: el vigía no lo rearranca", "túnel rearrancado" not in guard,
                next((ln for ln in guard.splitlines() if "rearranque" in ln), "sin registro"))

        # 1 bis. El arranque de Android, provocado: un startService normal
        #    (debug) sin consentimiento. No depende de que Android decida
        #    rearrancar el servicio, que no siempre lo hace.
        dev.adb("logcat", "-c")
        dev.adb("logcat", "-b", "crash", "-c")
        dev.sh(f"am start -n {TUNNEL}/.LabControlActivity --ez plain_start true")
        stopped = wait(lambda: NO_CONSENT in dev.adb("logcat", "-d", "-s", "UnboundTunnel:V"), 15)
        time.sleep(5)
        report["crashes_plain"] = crashes(dev)
        c.check("arranque sin consentimiento: el servicio se para", bool(stopped))
        c.check("arranque sin consentimiento: ningún cierre", report["crashes_plain"] == [],
                str(report["crashes_plain"][:2]))
        c.check("arranque sin consentimiento: el túnel no queda en marcha", not running(dev))

        # 2. Con consentimiento: el vigía lo rearranca y nada se cierra.
        start_tunnel(dev, c, "con consentimiento")
        report["pid_2"] = kill(dev)
        back = wait(lambda: running(dev) and dev.sh(f"pidof {TUNNEL}", check=False).strip() not in ("",
                                                                                              report["pid_2"]), 20)
        c.check("con consentimiento: tras kill -9 el túnel vuelve", bool(back))
        guard = dev.adb("logcat", "-d", "-s", "UnboundGuard:V")
        c.check("con consentimiento: lo rearranca el vigía", "túnel rearrancado" in guard,
                next((ln for ln in guard.splitlines() if "UnboundGuard" in ln), "sin registro"))
        c.check("con consentimiento: ningún cierre", crashes(dev) == [], str(crashes(dev)[:2]))
    finally:
        dev.sh(f"appops set {TUNNEL} ACTIVATE_VPN {before}", check=False)

    failed = [r for r in c.results if not r["ok"]]
    out = REPO / "tests/ui/results"
    out.mkdir(parents=True, exist_ok=True)
    path = out / f"e2e-tunnel-consent-{dt.datetime.now():%Y%m%d-%H%M%S}.json"
    path.write_text(json.dumps({"checks": c.results, **report}, ensure_ascii=False, indent=2))
    print(f"== {len(c.results) - len(failed)}/{len(c.results)} comprobaciones → {path}")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
