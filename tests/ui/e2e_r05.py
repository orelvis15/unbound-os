#!/usr/bin/env python3
"""R-05 (Parte II): una app ajena intenta administrar Unbound.

La app intrusa (tests/reference/intruder) se firma aquí con una clave nueva,
como cualquier app que instale el usuario, y prueba cada entrada de Unbound
con la lógica de control del túnel en Rust (la predeterminada):

1. No se le concede el permiso de firma CONTROL aunque lo pida.
2. Enlazar el control del túnel y el de la malla: SecurityException.
3. Abrir la actividad de consentimiento de la VPN: SecurityException.
4. Difusiones al receptor de arranque del túnel: las del sistema
   (BOOT_COMPLETED) no las puede enviar; un intent explícito con otra acción
   o sin acción no arranca nada (el receptor lo ignora).
5. Binder filtrado: otra app que sí puede (el driver de pruebas, firmado como
   Unbound) le pasa el binder del control del túnel. `getApiVersion` (sin
   datos) responde; `setMode` y las órdenes de los puentes de Tor lanzan
   SecurityException y no llegan a la lógica de control (ninguna línea con su
   uid).
   Lo mismo con el servicio de la malla, cuyas reglas decide Rust: con su
   binder la intrusa obtiene la versión, pero `getFingerprint` y `sendLocal`
   lanzan SecurityException. El driver, con la misma firma desde otro
   paquete, sí obtiene la huella, y `sendLocal` con el cuerpo vacío o con una
   vida de más de 24 h lanza IllegalArgumentException.
6. Ocupar el nombre del permiso: una app que declara CONTROL como permiso
   normal no se puede instalar mientras Unbound lo define.

Uso: python3 tests/ui/e2e_r05.py [--serial emulator-5570]
"""

from __future__ import annotations

import argparse
import datetime as dt
import json
import re
import subprocess
import sys
import threading
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from device import ADB, DRIVER, REPO, SDK, Device  # noqa: E402
from e2e_mesh import JAVA  # noqa: E402

INTRUDER = "com.neomambi.unbound.ref.intruder"
MESH = "com.neomambi.unbound.mesh"
SQUAT = INTRUDER + ".squat"
TUNNEL = "com.neomambi.unbound.tunnel"
APKS = REPO / "tests/reference/intruder/build/outputs/apk"
TUNNEL_APK = REPO / "apps/tunnel/build/outputs/apk/debug/tunnel-debug.apk"
OUT = REPO / "tests/lab/out/r05"
KS_PASS = "r05-intrusa"


def apksigner() -> Path:
    tools = sorted((SDK / "build-tools").iterdir())
    return tools[-1] / "apksigner"


def keystore() -> Path:
    """Clave nueva de la intrusa (fuera del repositorio)."""
    ks = OUT / "intruder.jks"
    if not ks.exists():
        OUT.mkdir(parents=True, exist_ok=True)
        subprocess.run([str(JAVA.parent / "keytool"), "-genkeypair", "-keystore", str(ks), "-alias", "intruder",
                        "-keyalg", "RSA", "-keysize", "2048", "-validity", "365", "-storepass", KS_PASS,
                        "-keypass", KS_PASS, "-dname", "CN=Intrusa R-05"], check=True, capture_output=True)
    return ks


def signed(flavor: str) -> Path:
    src = APKS / flavor / "release" / f"intruder-{flavor}-release-unsigned.apk"
    out = OUT / f"intruder-{flavor}.apk"
    subprocess.run([str(apksigner()), "sign", "--ks", str(keystore()), "--ks-pass", f"pass:{KS_PASS}",
                    "--out", str(out), str(src)], check=True, capture_output=True)
    return out


def cert(apk: Path) -> str:
    out = subprocess.run([str(apksigner()), "verify", "--print-certs", str(apk)], capture_output=True, text=True).stdout
    m = re.search(r"certificate SHA-256 digest: ([0-9a-f]+)", out)
    return m.group(1) if m else ""


def intrude(dev: Device, cmd: str, **extra: str) -> str:
    args = " ".join(f"-e {k} {v}" for k, v in extra.items())
    out = dev.sh(f"am instrument -w -e cmd {cmd} {args} {INTRUDER}/.Intruder", timeout=90)
    m = re.search(r"result=(.*)", out)
    return m.group(1).strip() if m else out.strip()[-200:]


def logs(dev: Device, *tags: str) -> str:
    return dev.adb("logcat", "-d", "-v", "brief", "-s", *[f"{t}:V" for t in tags])


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--serial", default="emulator-5570")
    a = ap.parse_args()
    dev = Device(a.serial)
    checks: list[tuple[str, bool, str]] = []

    def check(name: str, ok: bool, detail: str = "") -> None:
        checks.append((name, bool(ok), detail))
        print(f"  {'ok   ' if ok else 'FALLA'} {name} {detail}", flush=True)

    # Con el consentimiento de la VPN dado (otras pruebas lo dejan denegado);
    # se restaura al final.
    prev_vpn = (re.search(r"ACTIVATE_VPN: (\w+)", dev.sh(f"appops get {TUNNEL} ACTIVATE_VPN")) or [None, "default"])[1]
    dev.sh(f"appops set {TUNNEL} ACTIVATE_VPN allow")
    try:
        return run(dev, a.serial, checks, check)
    finally:
        dev.sh(f"appops set {TUNNEL} ACTIVATE_VPN {prev_vpn}", check=False)


def run(dev: Device, serial: str, checks: list, check) -> int:
    dev.adb("logcat", "-c")
    dev.install(TUNNEL_APK)
    # El sistema reinicia el servicio al reemplazar el paquete
    # (MY_PACKAGE_REPLACED → BootReceiver → TunnelService).
    core = ""
    for _ in range(30):
        m = re.search(r"lógica de control (\w+)", logs(dev, "UnboundTunnel"))
        if m:
            core = m.group(1)
            break
        time.sleep(1)
    check("túnel arrancado con la lógica de control en Rust", core == "rust", core or "sin registro")
    check("arranque por la difusión del sistema", "arranque: android.intent.action.MY_PACKAGE_REPLACED"
          in logs(dev, "UnboundBoot"))

    for pkg in (INTRUDER, SQUAT):
        dev.adb("uninstall", pkg, check=False)
    plain = signed("plain")
    tunnel_cert = cert(TUNNEL_APK)
    check("la intrusa va firmada con otra clave", cert(plain) not in ("", tunnel_cert),
          f"{cert(plain)[:12]}… ≠ {tunnel_cert[:12]}…")
    dev.install(plain)
    uid = re.search(r"(?:userId|appId)=(\d+)", dev.sh(f"dumpsys package {INTRUDER}")).group(1)

    # 1-3. Permiso, servicios y consentimiento.
    rec: dict = {"uid": uid}
    rec["perm"] = intrude(dev, "perm")
    check("CONTROL no concedido", rec["perm"] == "denied", rec["perm"])
    for target in ("tunnel", "mesh"):
        rec[f"bind_{target}"] = intrude(dev, "bind", target=target)
        check(f"enlazar el control de {target}: SecurityException", rec[f"bind_{target}"] == "SecurityException",
              rec[f"bind_{target}"])
    rec["consent"] = intrude(dev, "consent")
    check("abrir el consentimiento de la VPN: SecurityException", rec["consent"] == "SecurityException", rec["consent"])

    # 4. Difusiones al receptor de arranque.
    dev.adb("logcat", "-c")
    rec["boot_system"] = intrude(dev, "broadcast", action="android.intent.action.BOOT_COMPLETED")
    check("enviar BOOT_COMPLETED: SecurityException", rec["boot_system"] == "SecurityException", rec["boot_system"])
    rec["boot_custom"] = intrude(dev, "broadcast", action="com.example.START")
    rec["boot_none"] = intrude(dev, "broadcast")
    time.sleep(3)
    boot = logs(dev, "UnboundBoot")
    rec["boot_log"] = [line for line in boot.splitlines() if "UnboundBoot" in line]
    check("un intent explícito con otra acción o sin acción no arranca nada",
          rec["boot_custom"] == "sent" and rec["boot_none"] == "sent" and "arranque:" not in boot,
          f"{rec['boot_custom']}, {rec['boot_none']}; registro: {rec['boot_log']}")

    # 5. Binder filtrado.
    dev.adb("logcat", "-c")
    result: dict = {}

    def wait_leak() -> None:
        result["leak"] = intrude(dev, "leak")

    t = threading.Thread(target=wait_leak)
    t.start()
    for _ in range(20):
        if "esperando binder" in logs(dev, "UnboundIntruder"):
            break
        time.sleep(0.5)
    rec["driver_leak"] = (re.search(r"leak=(\S+)", dev.sh(f"am instrument -w -e cmd leak -e to {INTRUDER} {DRIVER}",
                                                            timeout=90)) or [None, "?"])[1]
    t.join(timeout=60)
    rec["leak"] = result.get("leak", "")
    calls = dict(re.findall(r"call(\d+)=(\w+)", rec["leak"]))
    check("el driver (firmado como Unbound) enlaza y pasa el binder", rec["driver_leak"] == "sent", rec["driver_leak"])
    check("con el binder filtrado, getApiVersion responde", calls.get("1") == "ok", rec["leak"])
    check("con el binder filtrado, setMode: SecurityException", calls.get("2") == "SecurityException", rec["leak"])
    for code, name in (("10", "setTorBridges"), ("11", "clearTorBridges"), ("12", "getTorBridges"),
                       ("13", "getTorBridgeState")):
        check(f"con el binder filtrado, {name}: SecurityException", calls.get(code) == "SecurityException", rec["leak"])
    control = logs(dev, "UnboundControl")
    rec["control_log"] = [line for line in control.splitlines() if "setMode" in line or "TorBridges" in line]
    check("ninguna orden de la intrusa (modo o puentes) llega a la lógica de control",
          not any(f"uid={uid}" in line for line in rec["control_log"]), str(rec["control_log"]))

    # 5 bis. Binder filtrado de la malla (reglas del servicio en Rust). El
    # servicio se para antes, para que el enlace lo arranque y registre qué
    # reglas usa.
    dev.sh(f"am force-stop {MESH}")
    dev.adb("logcat", "-c")
    result = {}

    def wait_mesh_leak() -> None:
        result["leak"] = intrude(dev, "leak", target="mesh")

    t = threading.Thread(target=wait_mesh_leak)
    t.start()
    for _ in range(20):
        if "esperando binder" in logs(dev, "UnboundIntruder"):
            break
        time.sleep(0.5)
    rec["driver_mesh_leak"] = (re.search(r"leak=(\S+)", dev.sh(
        f"am instrument -w -e cmd leak -e target mesh -e to {INTRUDER} {DRIVER}", timeout=90)) or [None, "?"])[1]
    t.join(timeout=60)
    rec["mesh_leak"] = result.get("leak", "")
    rules = re.search(r"reglas del servicio (\w+)", logs(dev, "UnboundMesh"))
    check("la malla usa las reglas del servicio en Rust", bool(rules) and rules.group(1) == "rust",
          rules.group(0) if rules else "sin registro")
    own = dict(re.findall(r"(\w+)=(\w+)", rec["driver_mesh_leak"].partition("own:")[2]))
    check("el driver enlaza la malla y pasa el binder", rec["driver_mesh_leak"].startswith("sent"),
          rec["driver_mesh_leak"])
    check("misma firma desde otro paquete: getFingerprint responde", own.get("fp") == "ok", str(own))
    check("sendLocal con el cuerpo vacío: IllegalArgumentException", own.get("empty") == "IllegalArgumentException",
          str(own))
    check("sendLocal con más de 24 h de vida: IllegalArgumentException",
          own.get("ttl") == "IllegalArgumentException", str(own))
    calls = dict(re.findall(r"call(\d+)=(\w+)", rec["mesh_leak"]))
    check("malla con el binder filtrado: getApiVersion responde", calls.get("1") == "ok", rec["mesh_leak"])
    check("malla con el binder filtrado: getFingerprint, SecurityException",
          calls.get("8") == "SecurityException", rec["mesh_leak"])
    check("malla con el binder filtrado: sendLocal, SecurityException",
          calls.get("2") == "SecurityException", rec["mesh_leak"])

    # 6. Ocupar el nombre del permiso.
    squat = signed("squat")
    out = subprocess.run([ADB, "-s", serial, "install", "-r", str(squat)], capture_output=True, text=True)
    # Solo el motivo de Android, sin rutas de este equipo.
    rec["squat"] = sorted(set(re.findall(r"Failure \[[^\]]*\]", out.stdout + out.stderr)))
    check("declarar CONTROL en otra app: instalación rechazada",
          "INSTALL_FAILED_DUPLICATE_PERMISSION" in out.stdout + out.stderr, str(rec["squat"]))
    check("la app que ocupa el nombre no queda instalada", SQUAT not in dev.sh(f"pm list packages {SQUAT}"))

    # El túnel sigue en marcha.
    services = dev.sh(f"dumpsys activity services {TUNNEL}")
    check("el túnel sigue en marcha", "TunnelService" in services)

    dev.adb("uninstall", INTRUDER, check=False)
    failures = [c for c in checks if not c[1]]
    stamp = dt.datetime.now(dt.timezone.utc).strftime("%Y%m%dT%H%M%SZ")
    path = REPO / "tests/ui/results" / f"e2e-r05-{stamp}.json"
    path.write_text(json.dumps({"serial": serial, "core": core, "records": rec,
                                "checks": [{"name": c[0], "ok": c[1], "detail": c[2]} for c in checks]},
                               ensure_ascii=False, indent=1))
    print(f"== {len(checks) - len(failures)}/{len(checks)} comprobaciones · {path.relative_to(REPO)}", flush=True)
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
