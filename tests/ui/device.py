"""Acceso al emulador por adb para las pruebas de interfaz (sin dependencias)."""

from __future__ import annotations

import base64
import contextlib
import json
import os
import re
import struct
import subprocess
import time
from dataclasses import dataclass
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
SDK = Path(os.environ.get("ANDROID_HOME", Path.home() / "Library/Android/sdk"))
ADB = str(SDK / "platform-tools" / "adb")
DRIVER = "com.neomambi.unbound.uidriver/.Driver"


@dataclass(frozen=True)
class Variant:
    """Una implementación de la misma pantalla."""

    name: str
    package: str
    activity: str
    apk: Path
    log_tag: str


VARIANTS = {
    "counter": {
        # A: referencia oficial (Jetpack Compose + Material 3).
        "compose": Variant(
            "compose",
            "com.neomambi.unbound.ref.counter",
            "com.neomambi.unbound.ref.counter/.MainActivity",
            REPO / "tests/reference/counter-compose/build/outputs/apk/release/counter-compose-release.apk",
            "UnboundRef",
        ),
        # B: unbound-ui (Rust) dibujado con vistas de Android.
        "rust": Variant(
            "rust",
            "com.neomambi.unbound.counter",
            "com.neomambi.unbound.counter/com.neomambi.unbound.ui.UnboundActivity",
            REPO / "apps/ui-counter/build/outputs/apk/release/ui-counter-release.apk",
            "UnboundUi",
        ),
    },
    "status": {
        # A: referencia oficial (Jetpack Compose + Material 3) con el mismo AIDL.
        "compose": Variant(
            "compose",
            "com.neomambi.unbound.ref.status",
            "com.neomambi.unbound.ref.status/.MainActivity",
            REPO / "tests/reference/status-compose/build/outputs/apk/release/status-compose-release.apk",
            "UnboundRef",
        ),
        # A': la pantalla de estado actual (Java, apps/settings): oráculo de
        # comportamiento de APP-1.
        "java": Variant(
            "java",
            "com.neomambi.unbound.settings",
            "com.neomambi.unbound.settings/.MainActivity",
            REPO / "apps/settings/build/outputs/apk/release/settings-release.apk",
            "UnboundSettings",
        ),
        # B: rust/apps/settings sobre unbound-ui.
        "rust": Variant(
            "rust",
            "com.neomambi.unbound.settingsui",
            "com.neomambi.unbound.settingsui/com.neomambi.unbound.settings.ui.StatusActivity",
            REPO / "apps/ui-settings/build/outputs/apk/release/ui-settings-release.apk",
            "UnboundStatus",
        ),
    },
    "appearance": {
        # A: referencia oficial (Compose + Material 3 + android.util.AtomicFile).
        "compose": Variant(
            "compose",
            "com.neomambi.unbound.ref.appearance",
            "com.neomambi.unbound.ref.appearance/.MainActivity",
            REPO / "tests/reference/appearance-compose/build/outputs/apk/release/appearance-compose-release.apk",
            "UnboundRef",
        ),
        # B: rust/apps/appearance sobre unbound-ui, sin código Java propio.
        "rust": Variant(
            "rust",
            "com.neomambi.unbound.appearanceui",
            "com.neomambi.unbound.appearanceui/com.neomambi.unbound.ui.UnboundActivity",
            REPO / "apps/ui-appearance/build/outputs/apk/release/ui-appearance-release.apk",
            "UnboundUi",
        ),
    },
    "peers": {
        # A: referencia oficial (LazyColumn de Compose + Material 3).
        "compose": Variant(
            "compose",
            "com.neomambi.unbound.ref.peers",
            "com.neomambi.unbound.ref.peers/.MainActivity",
            REPO / "tests/reference/peers-compose/build/outputs/apk/release/peers-compose-release.apk",
            "UnboundRef",
        ),
        # B: rust/apps/peers sobre unbound-ui (lista perezosa), sin Java propio.
        "rust": Variant(
            "rust",
            "com.neomambi.unbound.peersui",
            "com.neomambi.unbound.peersui/com.neomambi.unbound.ui.UnboundActivity",
            REPO / "apps/ui-peers/build/outputs/apk/release/ui-peers-release.apk",
            "UnboundUi",
        ),
    },
    "chat": {
        # A: OutlinedTextField + rememberSaveable + AtomicFile.
        "compose": Variant(
            "compose",
            "com.neomambi.unbound.ref.chat",
            "com.neomambi.unbound.ref.chat/.MainActivity",
            REPO / "tests/reference/chat-compose/build/outputs/apk/release/chat-compose-release.apk",
            "UnboundRef",
        ),
        # B: rust/apps/chat sobre unbound-ui (campo de texto controlado).
        "rust": Variant(
            "rust",
            "com.neomambi.unbound.chatui",
            "com.neomambi.unbound.chatui/com.neomambi.unbound.ui.UnboundActivity",
            REPO / "apps/ui-chat/build/outputs/apk/release/ui-chat-release.apk",
            "UnboundUi",
        ),
    },
    "launcher": {
        # A: referencia oficial (Compose + Material 3) con el orden y la
        # búsqueda de Launcher3 (sus clases sin cambios).
        "compose": Variant(
            "compose",
            "com.neomambi.unbound.ref.launcher",
            "com.neomambi.unbound.ref.launcher/.MainActivity",
            REPO / "tests/reference/launcher-compose/build/outputs/apk/release/launcher-compose-release.apk",
            "UnboundRef",
        ),
        # B: rust/apps/launcher sobre unbound-ui.
        "rust": Variant(
            "rust",
            "com.neomambi.unbound.launcherui",
            "com.neomambi.unbound.launcherui/com.neomambi.unbound.launcher.ui.LauncherActivity",
            REPO / "apps/ui-launcher/build/outputs/apk/release/ui-launcher-release.apk",
            "UnboundUi",
        ),
    },
    "mesh": {
        # A: referencia oficial (Compose + Material 3) con el mismo AIDL y ZXing.
        "compose": Variant(
            "compose",
            "com.neomambi.unbound.ref.mesh",
            "com.neomambi.unbound.ref.mesh/.MainActivity",
            REPO / "tests/reference/mesh-compose/build/outputs/apk/release/mesh-compose-release.apk",
            "UnboundRef",
        ),
        # A': las pantallas Java de apps/mesh (debug: adaptador de laboratorio).
        "java": Variant(
            "java",
            "com.neomambi.unbound.mesh",
            "com.neomambi.unbound.mesh/.MeshActivity",
            REPO / "apps/mesh/build/outputs/apk/debug/mesh-debug.apk",
            "UnboundMesh",
        ),
        # B: rust/apps/mesh en la misma app y el mismo proceso que el servicio.
        "rust": Variant(
            "rust",
            "com.neomambi.unbound.mesh",
            "com.neomambi.unbound.mesh/.ui.MeshUiActivity",
            REPO / "apps/mesh/build/outputs/apk/debug/mesh-debug.apk",
            "UnboundMeshUi",
        ),
    },
}


class Device:
    def __init__(self, serial: str):
        self.serial = serial

    def adb(self, *args: str, check: bool = True, timeout: float = 120) -> str:
        r = subprocess.run(
            [ADB, "-s", self.serial, *args], capture_output=True, text=True, timeout=timeout
        )
        if check and r.returncode != 0:
            raise RuntimeError(f"adb {' '.join(args)}: {r.stderr.strip() or r.stdout.strip()}")
        return r.stdout

    def sh(self, cmd: str, check: bool = True, timeout: float = 120) -> str:
        return self.adb("shell", cmd, check=check, timeout=timeout)

    def density(self) -> float:
        out = self.sh("wm density")
        m = re.findall(r"density: (\d+)", out)
        return int(m[-1]) / 160.0

    def install(self, apk: Path) -> None:
        if not apk.exists():
            raise FileNotFoundError(apk)
        self.adb("install", "-r", "-d", str(apk), timeout=300)

    def start(self, v: Variant) -> dict:
        out = self.sh(f"am start -W -n {v.activity}")
        vals = dict(re.findall(r"^(\w+): (.*)$", out, re.M))
        return vals

    def set_setup_done(self, package: str, done: bool) -> None:
        """Marca (o borra) el asistente de primera ejecución de una variante de
        Ajustes: la preferencia `setup_done` de `ui.xml`, la misma en las tres.
        Con `su` del emulador, porque las variantes release no admiten
        `run-as`. La app se detiene antes: lee el fichero al arrancar."""
        self.sh(f"am force-stop {package}")
        d = f"/data/data/{package}/shared_prefs"
        if not done:
            self.sh(f"su 0 rm -f {d}/ui.xml")
            return
        xml = ("<?xml version='1.0' encoding='utf-8' standalone='yes' ?>\n<map>\n"
               "    <boolean name=\"setup_done\" value=\"true\" />\n</map>\n")
        b64 = base64.b64encode(xml.encode()).decode()
        uid = self.sh(f"su 0 stat -c %u /data/data/{package}").strip()
        # La etiqueta SELinux de la carpeta de la app, con sus categorías
        # (restorecon deja solo «s0» y la app no podría leer el fichero).
        label = self.sh(f"su 0 ls -dZ /data/data/{package}").split()[0]
        self.sh(
            f"su 0 sh -c 'mkdir -p {d} && echo {b64} | base64 -d > {d}/ui.xml && "
            f"chown -R {uid}:{uid} {d} && chmod 771 {d} && chmod 660 {d}/ui.xml && chcon -R {label} {d}'"
        )

    def pid(self, package: str) -> str | None:
        out = self.sh(f"pidof {package}", check=False).strip()
        return out or None

    def dump(self) -> list[dict]:
        out = self.sh(f"am instrument -w -e cmd dump {DRIVER}", timeout=60)
        m = re.search(r"INSTRUMENTATION_RESULT: nodes=(.*?)\nINSTRUMENTATION_CODE", out, re.S)
        if not m:
            raise RuntimeError(f"volcado fallido: {out[-400:]}")
        return [json.loads(line) for line in m.group(1).splitlines() if line.strip()]

    def windows(self) -> list[dict]:
        """Ventanas de aplicación en pantalla, de arriba abajo."""
        out = self.sh(f"am instrument -w -e cmd windows {DRIVER}", timeout=60)
        m = re.search(r"INSTRUMENTATION_RESULT: windows=(.*?)\nINSTRUMENTATION_CODE", out, re.S)
        if not m:
            raise RuntimeError(f"ventanas: {out[-400:]}")
        return [json.loads(line) for line in m.group(1).splitlines() if line.strip()]

    def events_during(self, action, ms: int = 8000) -> list[dict]:
        """Eventos de accesibilidad (los que recibe TalkBack) mientras se ejecuta `action`."""
        self.adb("logcat", "-c")
        p = subprocess.Popen(
            [ADB, "-s", self.serial, "shell", f"am instrument -w -e cmd events -e ms {ms} {DRIVER}"],
            stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True,
        )
        end = time.time() + 15
        while time.time() < end and "listening" not in self.adb("logcat", "-d", "-s", "UnboundDriver:I"):
            time.sleep(0.2)
        action()
        out, _ = p.communicate(timeout=ms / 1000 + 60)
        m = re.search(r"INSTRUMENTATION_RESULT: events=(.*?)\nINSTRUMENTATION_CODE", out, re.S)
        if not m:
            raise RuntimeError(f"captura de eventos fallida: {out[-400:]}")
        return [json.loads(line) for line in m.group(1).splitlines() if line.strip()]

    READER = "com.neomambi.unbound.uireader/.ReaderService"
    EXPLORER = "com.neomambi.unbound.uireader/.ExplorerService"
    READER_APK = REPO / "tests/reference/uireader/build/outputs/apk/debug/uireader-debug.apk"

    @contextlib.contextmanager
    def screen_reader(self, explore: bool = False):
        """Un lector de pantalla activo (el servicio de pruebas del driver), como
        TalkBack encendido. Con `explore`, además con exploración táctil, que
        hace falta para el foco de accesibilidad (y convierte los toques en
        exploración: pulsar con `a11y_click`). Restaura la configuración
        anterior al salir."""
        if "com.neomambi.unbound.uireader" not in self.sh("pm list packages com.neomambi.unbound.uireader", check=False):
            self.install(self.READER_APK)
        prev = self.sh("settings get secure enabled_accessibility_services", check=False).strip()
        prev_on = self.sh("settings get secure accessibility_enabled", check=False).strip()
        self.sh(f"settings put secure enabled_accessibility_services {self.EXPLORER if explore else self.READER}")
        self.sh("settings put secure accessibility_enabled 1")
        time.sleep(2.0)
        try:
            yield
        finally:
            if prev and prev != "null":
                self.sh(f"settings put secure enabled_accessibility_services {prev}", check=False)
            else:
                self.sh("settings delete secure enabled_accessibility_services", check=False)
            self.sh(f"settings put secure accessibility_enabled {prev_on if prev_on in ('0', '1') else 0}", check=False)
            time.sleep(1.0)

    def a11y_action(self, res: str, action: str, text: str | None = None) -> bool:
        """Acción de accesibilidad (click, focus, clearFocus, scrollForward,
        scrollBackward, setText con `text`, imeEnter)."""
        # Un texto vacío no se pasa: `-e b64` sin valor se comería el
        # argumento siguiente, y el driver toma "" por omisión.
        extra = f" -e b64 {base64.b64encode(text.encode()).decode()}" if text else ""
        out = self.sh(f"am instrument -w -e cmd action -e res {res} -e action {action}{extra} {DRIVER}", timeout=60)
        return "done=true" in out

    IME = "com.neomambi.unbound.uiime/.TestIme"
    IME_APK = REPO / "tests/reference/uiime/build/outputs/apk/debug/uiime-debug.apk"

    @contextlib.contextmanager
    def test_ime(self):
        """El teclado de pruebas como teclado activo; restaura el anterior."""
        self.install(self.IME_APK)
        prev = self.sh("settings get secure default_input_method", check=False).strip()
        self.sh(f"ime enable {self.IME}")
        self.sh(f"ime set {self.IME}")
        time.sleep(1.0)
        try:
            yield
        finally:
            if prev and prev != "null":
                self.sh(f"ime set {prev}", check=False)
            self.sh(f"ime disable {self.IME}", check=False)

    def ime(self, op: str, text: str | None = None, **ints: int) -> dict:
        """Una orden al teclado de pruebas; devuelve el estado del editor."""
        cmd = f"am broadcast -a com.neomambi.unbound.uiime.CMD -p com.neomambi.unbound.uiime --es op {op}"
        if text is not None:
            cmd += f" --es b64 {base64.b64encode(text.encode()).decode()}"
        for k, v in ints.items():
            cmd += f" --ei {k} {v}"
        out = self.sh(cmd, timeout=30)
        m = re.search(r'data="([^"]*)"', out)
        if not m:
            raise RuntimeError(f"el teclado de pruebas no respondió a {op}: {out.strip()[-200:]}")
        return json.loads(base64.b64decode(m.group(1)).decode())

    def a11y_click(self, res: str) -> bool:
        out = self.sh(f"am instrument -w -e cmd click -e res {res} {DRIVER}", timeout=60)
        return "clicked=true" in out

    def kill_background(self, package: str, timeout: float = 8.0) -> bool:
        """Mata el proceso en segundo plano como lo haría el sistema por falta de
        memoria: `am kill` (solo actúa en segundo plano) y, si el proceso sigue
        siendo perceptible, SIGKILL con su (imágenes google_apis de laboratorio)."""
        end = time.time() + timeout
        while time.time() < end:
            self.sh(f"am kill {package}", check=False)
            time.sleep(0.5)
            if self.pid(package) is None:
                return True
        pid = self.pid(package)
        if pid:
            self.sh(f"su 0 kill -9 {pid}", check=False)
            time.sleep(0.5)
        return self.pid(package) is None

    def pixel(self, x: int, y: int) -> tuple[int, int, int]:
        """Color de un píxel de la pantalla (captura en bruto de screencap)."""
        raw = subprocess.run([ADB, "-s", self.serial, "exec-out", "screencap"], capture_output=True, check=True).stdout
        w, h, fmt = struct.unpack_from("<III", raw, 0)
        header = 16 if len(raw) >= 16 + w * h * 4 else 12
        off = header + (y * w + x) * 4
        return raw[off], raw[off + 1], raw[off + 2]

    def screen_px(self) -> tuple[int, int]:
        raw = subprocess.run([ADB, "-s", self.serial, "exec-out", "screencap"], capture_output=True, check=True).stdout
        w, h, _ = struct.unpack_from("<III", raw, 0)
        return w, h

    def tap(self, x: int, y: int) -> None:
        self.sh(f"input tap {x} {y}")

    def drag_without_fling(self, x: int, ys: list[int]) -> None:
        """Arrastre lento con eventos sueltos (`input motionevent`): entre uno y
        otro pasan más de 40 ms, así que el medidor de velocidad de Compose
        (Lsq2VelocityTracker) se reinicia y al soltar no hay lanzamiento. Lo
        desplazado es exactamente lo arrastrado menos la pendiente táctil."""
        self.sh(f"input motionevent DOWN {x} {ys[0]}")
        for y in ys[1:]:
            time.sleep(0.15)
            self.sh(f"input motionevent MOVE {x} {y}")
        time.sleep(0.15)
        self.sh(f"input motionevent UP {x} {ys[-1]}")

    def swipe(self, x: int, y0: int, y1: int, ms: int) -> None:
        self.sh(f"input swipe {x} {y0} {x} {y1} {ms}")

    def touch_slop_px(self) -> int:
        """ViewConfiguration.getScaledTouchSlop(): 8 dp redondeado."""
        return int(8 * self.density() + 0.5)

    def rotate(self, quarter_turns: int) -> None:
        self.sh("settings put system accelerometer_rotation 0")
        self.sh(f"settings put system user_rotation {quarter_turns}")

    def wait_idle(self, seconds: float = 1.0) -> None:
        time.sleep(seconds)
