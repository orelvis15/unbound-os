#!/usr/bin/env python3
"""E2E de APP-7 (pantallas de la malla) en el emulador.

Compara las pantallas de la malla en Rust (B, `rust/apps/mesh` dentro de
`apps/mesh`) con la referencia en Compose + Material 3 (A) y con las
pantallas Java actuales (A'), contra el servicio de malla real y un segundo
nodo de malla en el anfitrión (`rust/mesh/examples/lab_peer.rs`), unidos por
el simulador de enlaces del laboratorio (`tests/lab/mesh_linksim.py`).

Cada variante empieza con la malla recién instalada (identidad nueva) y un
nodo vecino nuevo, y recorre lo mismo:

1. Pantalla principal: los mismos textos que A' y la misma semántica y
   geometría que A.
2. Mi tarjeta: «Copiar tarjeta» y «Pegar tarjeta» rellena el campo con la
   propia tarjeta; añadirla avisa «Es tu propia tarjeta». El QR en pantalla
   se lee (ZXing en el anfitrión) y es exactamente la tarjeta.
3. Añadir al vecino pegando su tarjeta: «Contacto añadido» y su fila.
   Otra tarjeta con el mismo nombre y otras claves pregunta si es otra
   persona.
4. Conversación: enviar llega al vecino con el mismo texto y la fila pasa a
   «Entregado»; la respuesta del vecino aparece; la caducidad ofrece las
   tres opciones; un mensaje demasiado largo se rechaza con su aviso.
5. Reenviar, visibilidad y borrar la cola: el servicio cambia y la pantalla
   lo muestra.
6. Revocar con pulsación larga y volver a añadir leyendo el QR de una imagen
   con el selector del sistema; una imagen sin QR avisa.
7. Solo A y B: el borrador y los diálogos sobreviven a la rotación (A' pierde
   los diálogos, ver docs/RUST-NATIVO.md).
8. Medidas (informativas): arranque en frío, memoria y fotogramas al abrir y
   cerrar el QR cinco veces.

Uso: python3 tests/ui/e2e_mesh.py --serial emulator-5570
Requiere instalados el driver, el lector y el teclado de pruebas, y compilados
mesh-debug.apk, mesh-compose-release.apk y el ejemplo lab_peer
(cargo build -p unbound-mesh --example lab_peer).
"""

from __future__ import annotations

import argparse
import datetime as dt
import glob
import json
import queue
import re
import shutil
import socket
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from device import ADB, REPO, VARIANTS, Device, Variant  # noqa: E402
from e2e_import import close_picker, file_center, in_picker  # noqa: E402
from e2e_mode import Checks, gfx, poll, pss_kb, toast_is, toasts  # noqa: E402
from semantics import compare, merged_text, tagged  # noqa: E402

MESH = "com.neomambi.unbound.mesh"
PERMS = ("BLUETOOTH_SCAN", "BLUETOOTH_CONNECT", "BLUETOOTH_ADVERTISE", "POST_NOTIFICATIONS")
OUT = REPO / "tests/lab/out/mesh-ui"
PEER_BIN = REPO / "rust/target/debug/examples/lab_peer"
JAVA = Path("/Applications/Android Studio.app/Contents/jbr/Contents/Home/bin/java")
QRTOOL = Path(__file__).resolve().parent / "qrtool/QrTool.java"
SIM_PORT, SIM_CONTROL = 7701, 7702
PEER_NICK = "B"
OWN_NICK = "A"
QR_FILE = "unbound-mesh-peer.png"
NO_QR_FILE = "unbound-mesh-blank.png"
# Foto de la tarjeta en otra pantalla (girada, JPEG): con el QR ya añadido,
# leerla da «Ya era un contacto» si el lector la entiende.
PHOTO_FILE = "unbound-mesh-photo.jpg"

ADDED = "Contacto añadido"
KNOWN = "Ya era un contacto"
ADD_SELF = "Es tu propia tarjeta"
NO_QR = "No se encontró un QR en la imagen"
TOO_LONG = "El mensaje es demasiado largo"
DELIVERED = "Entregado"
TTL_NAMES = ["1 hora", "6 horas", "24 horas"]
# Hora de DateFormat.getTimeFormat al principio de cada fila.
TIME_ANY = re.compile(r"\d{1,2}:\d{2}(?:\u202f?\s?[AaPp]\.?\s?[Mm]\.?)?")
TIME = re.compile(r"^\d{1,2}:\d{2}(?: ?\s?[AaPp]\.?\s?[Mm]\.?)? · ")

JAVA_IDS = {
    "status": "status", "fingerprint": "fingerprint", "show-qr": "show_qr", "copy-card": "copy_card",
    "add-image": "add_image", "add-text": "add_text", "relay": "relay", "relay-text": "relay_text",
    "discovery": "discovery", "queue": "queue", "purge": "purge", "input": "input", "send": "send",
    "ttl": "ttl", "messages": "messages",
}
HOME_TAGS = ("warning", "my-card", "fingerprint", "show-qr", "copy-card", "add-title", "add-image", "add-text",
             "contacts-title", "no-contacts")


def zxing_jar() -> str:
    jars = glob.glob(str(Path.home() / ".gradle/caches/modules-2/files-2.1/com.google.zxing/core/3.5.4/*/core-3.5.4.jar"))
    if not jars:
        raise FileNotFoundError("ZXing 3.5.4 no está en la caché de Gradle")
    return jars[0]


def qr_tool(*args: str) -> subprocess.CompletedProcess:
    return subprocess.run([str(JAVA), "-cp", zxing_jar(), str(QRTOOL), *args], capture_output=True, timeout=120)


# ---------------------------------------------------------------- laboratorio


class Peer:
    """El nodo vecino (lab_peer): órdenes por stdin, respuestas y eventos JSON."""

    def __init__(self, name: str, port: int):
        self.dir = tempfile.mkdtemp(prefix="unbound-peer-")
        self.p = subprocess.Popen([str(PEER_BIN), "--name", name, "--dir", self.dir, "--port", str(port)],
                                  stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
        self.replies: queue.Queue = queue.Queue()
        self.events: list[dict] = []
        threading.Thread(target=self._read, daemon=True).start()

    def _read(self) -> None:
        for line in self.p.stdout:
            o = json.loads(line)
            if "event" in o:
                self.events.append(o)
            else:
                self.replies.put(o)

    def cmd(self, c: str) -> dict:
        self.p.stdin.write(c + "\n")
        self.p.stdin.flush()
        return self.replies.get(timeout=15)

    def wait(self, pred, timeout: float) -> dict | None:
        return poll(lambda: next((e for e in self.events if pred(e)), None), timeout)

    def close(self) -> None:
        try:
            self.p.stdin.write("quit\n")
            self.p.stdin.flush()
            self.p.wait(timeout=10)
        except Exception:  # noqa: BLE001
            self.p.kill()
        shutil.rmtree(self.dir, ignore_errors=True)


class Sim:
    def __init__(self, evidence: Path):
        self.p = subprocess.Popen([sys.executable, "-I", str(REPO / "tests/lab/mesh_linksim.py"),
                                   "--port", str(SIM_PORT), "--control", str(SIM_CONTROL),
                                   "--evidence", str(evidence)],
                                  stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
        poll(lambda: self._up(), 10)

    def _up(self) -> bool:
        try:
            self.ctl("status")
            return True
        except OSError:
            return False

    def ctl(self, cmd: str) -> str:
        with socket.create_connection(("127.0.0.1", SIM_CONTROL), timeout=5) as s:
            s.sendall((cmd + "\n").encode())
            s.shutdown(socket.SHUT_WR)
            return s.recv(1 << 16).decode()

    def close(self) -> str:
        try:
            out = self.ctl("quit")
        except OSError:
            out = ""
        self.p.wait(timeout=10)
        return out


# ---------------------------------------------------------------- pantalla


class Screen:
    """Una variante en pantalla: A (compose), A' (java) o B (rust)."""

    def __init__(self, dev: Device, name: str):
        self.dev, self.name = dev, name
        self.v: Variant = VARIANTS["mesh"][name]
        self.ui_pkg = self.v.package

    def res(self, tag: str) -> str:
        return f"{MESH}:id/{JAVA_IDS[tag]}" if self.name == "java" else tag

    def nodes(self) -> list[dict]:
        return self.dev.dump()

    def node(self, tag: str, nodes: list[dict] | None = None) -> dict | None:
        res = self.res(tag)
        return next((n for n in (nodes or self.nodes()) if n.get("res") == res and n.get("visible", True)), None)

    def text(self, tag: str, nodes: list[dict] | None = None) -> str | None:
        """Lo que lee una persona: en Compose el texto de un botón está en un
        nodo hijo fusionado, así que se toma el texto combinado."""
        nodes = nodes or self.nodes()
        res = self.res(tag)
        i = next((i for i, n in enumerate(nodes) if n.get("res") == res and n.get("visible", True)), None)
        if i is None:
            return None
        return (nodes[i].get("text") if self.name == "java" else merged_text(nodes, i)) or ""

    def field_text(self) -> str | None:
        """Texto escrito en el campo visible ("" si solo se ve la pista)."""
        f = self.field()
        if f is None:
            return None
        return "" if f.get("showingHint") else (f.get("text") or "")

    def tap_node(self, n: dict) -> None:
        l, t, r, b = n["bounds"]
        self.dev.tap((l + r) // 2, (t + b) // 2)

    def stable(self, find, timeout: float = 8.0) -> dict | None:
        """El nodo cuando deja de moverse (aparecen avisos o filas)."""
        prev = None
        end = time.time() + timeout
        while time.time() < end:
            cur = find(self.nodes())
            if cur is not None and prev is not None and cur["bounds"] == prev["bounds"]:
                return cur
            prev = cur
            time.sleep(0.4)
        return None

    def tap(self, tag: str) -> bool:
        n = self.stable(lambda ns: self.node(tag, ns))
        if n is None:
            n = self.scroll_to(lambda ns: self.node(tag, ns))
        if n is None:
            return False
        self.tap_node(n)
        return True

    def scroll_to(self, find) -> dict | None:
        w, h = self.dev.screen_px()
        for _ in range(4):
            n = find(self.nodes())
            if n is not None and n["bounds"][3] < h - 150:
                return self.stable(find)
            self.dev.swipe(w // 2, int(h * 0.7), int(h * 0.35), 400)
            time.sleep(0.8)
        return None

    def to_top(self) -> None:
        w, h = self.dev.screen_px()
        for _ in range(3):
            self.dev.swipe(w // 2, int(h * 0.3), int(h * 0.8), 300)
        time.sleep(0.8)

    def contact(self, nodes: list[dict] | None = None, nick: str = PEER_NICK) -> dict | None:
        return next((n for n in (nodes or self.nodes())
                     if n.get("visible", True) and (n.get("text") or "").startswith(f"{nick} · ")), None)

    # Diálogos -----------------------------------------------------------------

    def dialog_open(self) -> bool:
        res = {n.get("res") for n in self.nodes()}
        return ("android:id/button1" in res or "android:id/button2" in res) if self.name == "java" \
            else ("confirm" in res or "dismiss" in res)

    def dialog(self) -> dict[str, str | None]:
        nodes = self.nodes()
        if self.name == "java":
            by = {n.get("res"): n for n in nodes}
            g = lambda rid: (by.get(f"android:id/{rid}") or {}).get("text")  # noqa: E731
            return {"title": g("alertTitle"), "text": g("message"), "confirm": g("button1"), "dismiss": g("button2")}
        g = lambda t: self.text(t, nodes)  # noqa: E731
        return {"title": g("dialog-title"), "text": g("dialog-text"), "confirm": g("confirm"), "dismiss": g("dismiss")}

    def where(self, which: str) -> tuple[int, int] | None:
        """Centro de un botón del diálogo (confirm, dismiss) o de un nodo etiquetado."""
        if which in ("confirm", "dismiss"):
            res = {"confirm": "android:id/button1", "dismiss": "android:id/button2"}[which] \
                if self.name == "java" else which
            n = next((n for n in self.nodes() if n.get("res") == res), None)
        else:
            n = self.stable(lambda ns: self.node(which, ns))
        if n is None:
            return None
        l, t, r, b = n["bounds"]
        return (l + r) // 2, (t + b) // 2

    def press(self, which: str) -> bool:
        res = {"confirm": "android:id/button1", "dismiss": "android:id/button2"}[which] if self.name == "java" else which
        n = next((n for n in self.nodes() if n.get("res") == res), None)
        if n is None:
            return False
        self.tap_node(n)
        return bool(poll(lambda: not self.dialog_open(), 5))

    def field(self, nodes: list[dict] | None = None) -> dict | None:
        """El campo de texto visible (pegar tarjeta o mensaje)."""
        return next((n for n in (nodes or self.nodes()) if n.get("editable") and n.get("visible", True)), None)

    # Acciones -------------------------------------------------------------------

    def open(self) -> bool:
        self.dev.start(self.v)
        return bool(poll(lambda: (self.text("fingerprint") or "").startswith("Huella: "), 15))

    def type_into(self, n: dict, text: str) -> bool:
        """Sustituye el texto del campo con el teclado de pruebas."""
        self.tap_node(n)
        if not poll(lambda: self.dev.ime("state").get("started"), 5):
            return False
        st = self.dev.ime("state")
        cur = st.get("text") or ""
        units = len(cur.encode("utf-16-le")) // 2  # posiciones del editor
        if text:
            if cur:
                self.dev.ime("select", start=0, end=units)
            self.dev.ime("commit", text)
        elif cur:
            self.dev.ime("select", start=units, end=units)
            self.dev.ime("delete", before=units)
        return bool(poll(lambda: (self.dev.ime("state").get("text") or "") == text, 5))

    def back(self) -> None:
        self.dev.sh("input keyevent KEYCODE_BACK")
        time.sleep(0.8)

    def hide_keyboard(self) -> None:
        try:
            self.dev.ime("hide")
        except RuntimeError:
            pass
        time.sleep(0.5)


def home_texts(s: Screen) -> list[str]:
    """Textos de la pantalla principal de arriba abajo, desplazándola entera."""
    s.to_top()
    seen: list[str] = []
    w, h = s.dev.screen_px()
    for _ in range(3):
        for n in s.nodes():
            t = n.get("text")
            if t and n.get("visible", True) and t not in seen and not n.get("editable"):
                seen.append(t)
        s.dev.swipe(w // 2, int(h * 0.7), int(h * 0.35), 400)
        time.sleep(0.8)
    s.to_top()
    return seen


def rows(s: Screen) -> list[str]:
    """Filas de la conversación sin la hora (DateFormat del sistema en las tres)."""
    return [TIME.sub("", n["text"]) for n in s.nodes()
            if n.get("visible", True) and n.get("text") and TIME.match(n["text"])]


APP_LABEL = "Mensajes locales"


def plain(got: list[str]) -> list[str]:
    """Desde Android 12 el sistema añade al aviso el nombre de una app con
    icono propio («texto, App»): A no tiene icono y A' y B sí."""
    return [t[: -len(", " + APP_LABEL)] if t.endswith(", " + APP_LABEL) else t for t in got]


def toasts_of(s: Screen, xy: tuple[int, int] | None, ms: int = 6000) -> list[str]:
    """Avisos tras tocar en `xy`. Durante la captura no se puede volcar la
    pantalla: cada orden del driver reinicia su proceso y corta la captura."""
    if xy is None:
        return []
    evs = s.dev.events_during(lambda: s.dev.tap(*xy), ms=ms)
    return plain(toasts(evs, s.ui_pkg))


def decode_screen(dev: Device, path: Path, box: list[int] | None = None) -> str | None:
    """Lee el QR de una captura de pantalla, recortada a `box` (l, t, r, b):
    lo que encuadra una cámara. En la pantalla entera, el texto alrededor
    puede despistar al detector (ZXing y su port fallan igual)."""
    raw = subprocess.run([ADB, "-s", dev.serial, "exec-out", "screencap", "-p"], capture_output=True, check=True).stdout
    path.write_bytes(raw)
    crop = [] if not box else [str(box[0]), str(box[1]), str(box[2] - box[0]), str(box[3] - box[1])]
    r = qr_tool("decode", str(path), *crop)
    return r.stdout.decode() if r.returncode == 0 else None


def qr_box(s: "Screen") -> list[int] | None:
    """Recuadro del QR en el diálogo: «qr» en A y B; en A' la única imagen."""
    nodes = s.nodes()
    n = s.node("qr", nodes) if s.name != "java" else next(
        (m for m in nodes if m.get("class") == "android.widget.ImageView"), None)
    return n.get("bounds") if n else None


def reset(dev: Device) -> None:
    """Malla recién instalada: identidad nueva, permisos y adaptador de laboratorio."""
    for pkg in (MESH, VARIANTS["mesh"]["compose"].package):
        dev.sh(f"am force-stop {pkg}", check=False)
    dev.sh(f"pm clear {MESH}", check=False)
    for p in PERMS:
        dev.sh(f"pm grant {MESH} android.permission.{p}", check=False)
    lab = OUT / "lab-A.json"
    lab.write_text(json.dumps({"node": OWN_NICK, "port": SIM_PORT}))
    dev.sh(f"mkdir -p /sdcard/Android/data/{MESH}/files", check=False)
    dev.adb("push", str(lab), f"/sdcard/Android/data/{MESH}/files/lab.json")
    dev.adb("reverse", f"tcp:{SIM_PORT}", f"tcp:{SIM_PORT}")


def pick_file(s: Screen, name: str) -> tuple[int, int] | None:
    """Abre el selector desde «Leer QR de una imagen» y devuelve dónde está
    el archivo; el toque se hace dentro de la captura de avisos."""
    close_picker(s.dev)
    if not s.tap("add-image") or not poll(lambda: in_picker(s.dev), 8):
        return None
    c = file_center(s.dev, name)
    if c is None:
        close_picker(s.dev)
    return c


# ---------------------------------------------------------------- recorrido


def run_variant(dev: Device, sim: Sim, s: Screen, c: Checks, other_card: str) -> dict:
    """Recorre una variante y devuelve lo observado para compararlo."""
    rec: dict = {}
    name = s.name
    reset(dev)
    peer = Peer(PEER_NICK, SIM_PORT)
    try:
        sim.ctl("phase ab")
        peer_url = peer.cmd("url")["url"]
        qr_png = OUT / QR_FILE
        if qr_tool("encode", peer_url, str(qr_png), "720").returncode != 0:
            raise RuntimeError("no se pudo generar el QR del vecino")
        dev.adb("push", str(qr_png), f"/sdcard/Download/{QR_FILE}")
        photo = OUT / PHOTO_FILE
        if qr_tool("photo", peer_url, str(photo)).returncode != 0:
            raise RuntimeError("no se pudo generar la foto del QR del vecino")
        decoded_photo = qr_tool("decode", str(photo))
        if decoded_photo.returncode != 0 or decoded_photo.stdout.decode() != peer_url:
            raise RuntimeError("ZXing no lee la foto del QR en el Mac")
        dev.adb("push", str(photo), f"/sdcard/Download/{PHOTO_FILE}")

        # 1. Pantalla principal --------------------------------------------------
        start = time.time()
        c.check(f"{name}: abre con la huella", s.open())
        rec["first_fingerprint_s"] = round(time.time() - start, 2)
        rec["home_texts"] = home_texts(s)
        rec["sem_home"] = tagged(s.nodes(), dev.density()) if name != "java" else {}
        rec["fingerprint"] = s.text("fingerprint")

        # 2. Mi tarjeta ------------------------------------------------------------
        c.check(f"{name}: copiar tarjeta", s.tap("copy-card"))
        time.sleep(0.8)
        s.tap("add-text")
        poll(s.dialog_open, 5)
        f = poll(lambda: s.field(), 5)
        rec["paste_title"] = s.dialog()["title"]
        rec["card"] = (f or {}).get("text")
        c.check(f"{name}: «Pegar tarjeta» trae la propia tarjeta",
                (rec["card"] or "").startswith("neomambi://contact?"), str(rec["card"])[:60])
        rec["self_toast"] = toasts_of(s, s.where("confirm"))
        c.check(f"{name}: añadir la propia tarjeta avisa", toast_is(rec["self_toast"], ADD_SELF), str(rec["self_toast"]))
        own_card = rec["card"] or ""

        s.tap("show-qr")
        poll(s.dialog_open, 5)
        time.sleep(1.0)
        d = s.dialog()
        rec["qr_dialog"] = {"title": d["title"], "text": d["text"], "confirm": d["confirm"]}
        decoded = decode_screen(dev, OUT / f"qr-{name}.png", qr_box(s))
        c.check(f"{name}: el QR en pantalla es la tarjeta", decoded == own_card and own_card != "",
                f"{decoded!r} ≠ {own_card[:40]!r}")
        s.press("confirm")

        # El vecino añade esta tarjeta para poder responder.
        add = peer.cmd("add " + own_card)
        c.check(f"{name}: el vecino añade la tarjeta", add.get("add") == 0, str(add))

        # 3. Añadir al vecino pegando su tarjeta ----------------------------------------
        s.tap("add-text")
        poll(s.dialog_open, 5)
        f = poll(lambda: s.field(), 5)
        ok = f is not None and s.type_into(f, peer_url)
        s.hide_keyboard()
        rec["add_toast"] = toasts_of(s, s.where("confirm")) if ok else []
        c.check(f"{name}: «{ADDED}»", toast_is(rec["add_toast"], ADDED), str(rec["add_toast"]))
        row = poll(lambda: s.contact(), 10)
        rec["contact_row"] = (row or {}).get("text")
        c.check(f"{name}: fila del vecino", row is not None)
        if row is not None and name != "java":
            rec["contact_sem"] = {k: tagged(s.nodes(), dev.density()).get(f"contact-{PEER_NICK}", {}).get(k)
                                  for k in ("actionClick", "actionLongClick", "longClickLabel", "role")}


        # 4. Conversación -----------------------------------------------------------
        row = s.stable(lambda ns: s.contact(ns))
        if row is not None:
            s.tap_node(row)
        chat_mark = "input" if name == "java" else "nick"
        opened = poll(lambda: s.node(chat_mark) is not None and s.field() is not None, 8)
        c.check(f"{name}: abre la conversación", opened is not None)
        nodes = s.nodes()
        rec["chat_title"] = any(n.get("text") == PEER_NICK and n.get("visible", True) for n in nodes)
        if name == "java":
            rec["ttl_default"] = next((n.get("text") for n in nodes if n.get("text") in TTL_NAMES), None)
        else:
            rec["ttl_default"] = s.text("ttl")
        # Opciones de caducidad: desplegable en A', diálogo de opción única en A y B.
        s.tap("ttl")
        time.sleep(1.0)
        opts = [n.get("text") for n in s.nodes() if n.get("text") in TTL_NAMES and n.get("visible", True)]
        rec["ttl_options"] = opts
        hit = next((n for n in s.nodes() if n.get("text") == "1 hora" and n.get("visible", True)), None)
        if hit is not None:
            s.tap_node(hit)
        time.sleep(0.8)
        rec["ttl_chosen"] = s.text("ttl") if name != "java" else next(
            (n.get("text") for n in s.nodes() if n.get("text") in TTL_NAMES), None)

        msg = f"hola desde {name} ñandú"
        f = s.field()
        typed = f is not None and s.type_into(f, msg)
        s.tap("send")
        got = peer.wait(lambda e: e.get("event") == "message" and e.get("text") == msg, 30)
        c.check(f"{name}: el vecino recibe el mensaje", typed and got is not None)
        delivered = poll(lambda: next((r for r in rows(s) if r.startswith(f"Tú: {msg}") and r.endswith(DELIVERED)), None), 25)
        rec["sent_row"] = delivered
        if not c.check(f"{name}: la fila pasa a «{DELIVERED}»", delivered is not None, str(rows(s))):
            (OUT / f"dump-{name}-chat.json").write_text(json.dumps(s.nodes(), ensure_ascii=False, indent=1))
        rec["draft_after_send"] = s.field_text()

        contacts = peer.cmd("contacts").get("contacts") or []
        me = next((x for x in contacts if x.get("nickname") == OWN_NICK), None)
        reply = f"respuesta para {name}"
        if me is not None:
            peer.cmd(f"send {me['id']} 3600000 {reply}")
        got_reply = poll(lambda: next((r for r in rows(s) if r == f"{PEER_NICK}: {reply}"), None), 30)
        rec["reply_row"] = got_reply
        c.check(f"{name}: llega la respuesta del vecino", got_reply is not None, str(rows(s)))

        f = s.field()
        if f is not None and s.type_into(f, "ñ" * 8200):
            s.hide_keyboard()
            rec["too_long"] = toasts_of(s, s.where("send"))
            f = s.field()
            if f is not None:
                s.type_into(f, "")
        c.check(f"{name}: demasiado largo avisa", toast_is(rec.get("too_long") or [], TOO_LONG), str(rec.get("too_long")))

        # 7. Rotación (A y B) ---------------------------------------------------------
        if name != "java":
            f = s.field()
            if f is not None and s.type_into(f, "borrador"):
                s.hide_keyboard()
                dev.rotate(1)
                time.sleep(2.5)
                rec["draft_rotated"] = s.field_text()
                dev.rotate(0)
                time.sleep(2.5)
                f = s.field()
                if f is not None:
                    s.type_into(f, "")
            c.check(f"{name}: el borrador sobrevive a la rotación", rec.get("draft_rotated") == "borrador",
                    str(rec.get("draft_rotated")))

        s.hide_keyboard()
        s.back()
        if s.field() is not None:
            s.back()
        c.check(f"{name}: atrás vuelve a la pantalla principal",
                bool(poll(lambda: (s.text("fingerprint") or "").startswith("Huella: "), 8)))

        # 3b. Otra tarjeta con el mismo nombre y otras claves: el servicio deja
        # al contacto en IDENTIDAD CAMBIADA y tocarlo pide aceptar las claves.
        s.to_top()
        s.tap("add-text")
        poll(s.dialog_open, 5)
        f = poll(lambda: s.field(), 5)
        if f is not None and s.type_into(f, other_card):
            s.hide_keyboard()
            s.press("confirm")
            poll(lambda: s.dialog_open() and "otras claves" in (s.dialog()["text"] or ""), 8)
            rec["key_changed"] = s.dialog()
            s.press("dismiss")
        c.check(f"{name}: otra persona con el mismo nombre pregunta",
                "¿Es otra persona?" in ((rec.get("key_changed") or {}).get("text") or ""), str(rec.get("key_changed")))
        row = poll(lambda: (lambda r: r if r and "IDENTIDAD CAMBIADA" in r.get("text", "") else None)(s.contact()), 8)
        rec["changed_row"] = (row or {}).get("text")
        c.check(f"{name}: el contacto queda con la identidad cambiada", row is not None, str(rec["changed_row"]))
        row = s.stable(lambda ns: s.contact(ns))
        if row is not None:
            s.tap_node(row)
            poll(s.dialog_open, 5)
            rec["identity_dialog"] = s.dialog()
            s.press("dismiss")
        c.check(f"{name}: tocarlo pide aceptar las claves nuevas",
                ((rec.get("identity_dialog") or {}).get("text") or "").startswith(f"{PEER_NICK} presenta claves nuevas."),
                str(rec.get("identity_dialog")))

        # 5. Reenviar, visibilidad y cola -----------------------------------------------------
        relay = s.scroll_to(lambda ns: s.node("relay", ns))
        if relay is not None:
            s.tap_node(relay)
            rec["relay_on"] = bool(poll(lambda: (s.node("relay") or {}).get("checked"), 8))
            s.tap("relay")
            rec["relay_off"] = bool(poll(lambda: not (s.node("relay") or {}).get("checked", True), 8))
        c.check(f"{name}: el interruptor de reenvío sigue al servicio",
                rec.get("relay_on") and rec.get("relay_off"))
        s.tap("discovery")
        vis = poll(lambda: (s.text("discovery") or "").startswith("Visible hasta "), 8)
        rec["discovery"] = bool(vis)
        c.check(f"{name}: «Visible hasta …»", bool(vis), str(s.text("discovery")))
        rec["queue_before"] = s.text("queue")
        s.tap("purge")
        poll(s.dialog_open, 5)
        rec["purge_dialog"] = s.dialog()
        s.press("confirm")
        rec["queue_after"] = poll(lambda: (s.text("queue") or "") if (s.text("queue") or "").startswith("Cola: 0 propios, 0 de otros") else None, 10)
        c.check(f"{name}: la cola queda vacía", rec["queue_after"] is not None, str(s.text("queue")))

        # 6. Revocar y volver a añadir por imagen ---------------------------------------------
        s.to_top()
        row = s.scroll_to(lambda ns: s.contact(ns))
        if row is not None:
            l, t, r, b = row["bounds"]
            dev.sh(f"input swipe {(l + r) // 2} {(t + b) // 2} {(l + r) // 2} {(t + b) // 2} 1200")
            poll(s.dialog_open, 5)
            rec["revoke_dialog"] = s.dialog()
            s.press("confirm")
            rec["revoked"] = bool(poll(lambda: s.contact() is None, 10))
        c.check(f"{name}: revocar quita la fila", rec.get("revoked"), str(rec.get("revoke_dialog")))
        s.to_top()
        rec["image_toast"] = toasts_of(s, pick_file(s, QR_FILE), ms=10000)
        c.check(f"{name}: añadir desde la imagen del QR", toast_is(rec.get("image_toast") or [], ADDED),
                str(rec.get("image_toast")))
        rec["no_qr_toast"] = toasts_of(s, pick_file(s, NO_QR_FILE), ms=10000)
        c.check(f"{name}: imagen sin QR avisa", toast_is(rec.get("no_qr_toast") or [], NO_QR),
                str(rec.get("no_qr_toast")))
        rec["photo_toast"] = toasts_of(s, pick_file(s, PHOTO_FILE), ms=10000)
        c.check(f"{name}: la foto girada en JPEG se lee (ya era contacto)",
                toast_is(rec.get("photo_toast") or [], KNOWN), str(rec.get("photo_toast")))

        # 7b. Diálogo tras la rotación (A y B) -------------------------------------------------
        if name != "java":
            s.to_top()
            s.tap("add-text")
            poll(s.dialog_open, 5)
            f = poll(lambda: s.field(), 5)
            if f is not None and s.type_into(f, "neomambi://contact?p=1"):
                s.hide_keyboard()
                dev.rotate(1)
                time.sleep(2.5)
                rec["paste_rotated"] = s.field_text() if s.dialog_open() else None
                dev.rotate(0)
                time.sleep(2.5)
                s.press("dismiss")
            c.check(f"{name}: el diálogo de pegar sobrevive a la rotación",
                    rec.get("paste_rotated") == "neomambi://contact?p=1", str(rec.get("paste_rotated")))

        # 8. Medidas ----------------------------------------------------------------------------
        for pkg in {s.ui_pkg, MESH}:
            dev.sh(f"am force-stop {pkg}", check=False)
        time.sleep(1.0)
        rec["cold_start_ms"] = int(dev.start(s.v).get("TotalTime", -1))
        poll(lambda: (s.text("fingerprint") or "").startswith("Huella: "), 15)
        time.sleep(2.0)
        rec["pss_kb"] = {pkg: pss_kb(dev, pkg) for pkg in sorted({s.ui_pkg, MESH})}
        dev.sh(f"dumpsys gfxinfo {s.ui_pkg} reset", check=False)
        for _ in range(5):
            s.tap("show-qr")
            poll(s.dialog_open, 5)
            time.sleep(0.6)
            s.press("confirm")
            time.sleep(0.6)
        rec["gfx_qr"] = gfx(dev, s.ui_pkg)
    finally:
        peer.close()
        sim.ctl("phase none")
    return rec


def strip_time(t: str | None) -> str | None:
    """Sin horas ni huellas: cada variante empieza con una identidad nueva."""
    if t is None:
        return None
    t = TIME_ANY.sub("HH:MM", t)
    return re.sub(r"\b[0-9a-f]{4}\b", "xxxx", t)


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--serial", default="emulator-5570")
    ap.add_argument("--variants", default="compose,java,rust")
    a = ap.parse_args()
    dev = Device(a.serial)
    c = Checks()
    OUT.mkdir(parents=True, exist_ok=True)
    if not PEER_BIN.exists():
        print("falta lab_peer: cd rust && cargo build -p unbound-mesh --example lab_peer")
        return 2
    for v in ("compose", "java"):
        dev.install(VARIANTS["mesh"][v].apk)
    blank = OUT / NO_QR_FILE
    subprocess.run([sys.executable, "-c", (
        "import struct,zlib,sys;w=h=64;raw=b''.join(b'\\x00'+b'\\xff'*w*3 for _ in range(h));"
        "c=lambda t,d:struct.pack('>I',len(d))+t+d+struct.pack('>I',zlib.crc32(t+d));"
        "open(sys.argv[1],'wb').write(b'\\x89PNG\\r\\n\\x1a\\n'+c(b'IHDR',struct.pack('>IIBBBBB',w,h,8,2,0,0,0))"
        "+c(b'IDAT',zlib.compress(raw))+c(b'IEND',b''))"), str(blank)], check=True)
    dev.sh(f"rm -f /sdcard/Download/{QR_FILE} /sdcard/Download/{NO_QR_FILE} /sdcard/Download/{PHOTO_FILE}", check=False)
    dev.adb("push", str(blank), f"/sdcard/Download/{NO_QR_FILE}")
    dev.rotate(0)

    sim = Sim(OUT / "linksim.json")
    # Una tarjeta con el mismo apodo y otras claves: un nodo sin simulador.
    other = Peer(PEER_NICK, 9)
    other_card = other.cmd("url")["url"]
    other.close()
    records: dict[str, dict] = {}
    try:
        with dev.test_ime():
            for name in a.variants.split(","):
                print(f"== {name}")
                records[name] = run_variant(dev, sim, Screen(dev, name), c, other_card)
    finally:
        sim_status = sim.close()
        dev.adb("reverse", "--remove", f"tcp:{SIM_PORT}", check=False)
        dev.sh(f"rm -f /sdcard/Download/{QR_FILE} /sdcard/Download/{NO_QR_FILE} /sdcard/Download/{PHOTO_FILE}", check=False)

    print("== comparación")
    same_everywhere = ("self_toast", "add_toast", "too_long", "image_toast", "no_qr_toast", "photo_toast", "chat_title",
                       "ttl_default", "draft_after_send", "discovery", "relay_on", "relay_off", "changed_row",
                       "queue_after")
    names = list(records)
    if "rust" in records:
        B = records["rust"]
        for other_name in (n for n in names if n != "rust"):
            O = records[other_name]
            texts_b = [strip_time(t) for t in B.get("home_texts", [])]
            # A' lleva el nombre de la app en su barra de acción; A y B, sin barra.
            texts_o = [strip_time(t) for t in O.get("home_texts", []) if t != APP_LABEL]
            c.check(f"rust = {other_name}: textos de la pantalla principal", texts_b == texts_o,
                    f"solo rust {[t for t in texts_b if t not in texts_o]} · solo {other_name} {[t for t in texts_o if t not in texts_b]}")
            for k in same_everywhere:
                c.check(f"rust = {other_name}: {k}", B.get(k) == O.get(k), f"{B.get(k)!r} ≠ {O.get(k)!r}")
            for k in ("sent_row", "reply_row"):
                rb, ro = (B.get(k) or "").replace("rust", "X"), (O.get(k) or "").replace(other_name, "X")
                c.check(f"rust = {other_name}: {k}", rb == ro and rb != "", f"{B.get(k)!r} ≠ {O.get(k)!r}")
            c.check(f"rust = {other_name}: fila del contacto", (B.get("contact_row") or "").split(" · ")[0] ==
                    (O.get("contact_row") or "").split(" · ")[0], f"{B.get('contact_row')!r} ≠ {O.get('contact_row')!r}")
            for k in ("key_changed", "purge_dialog", "identity_dialog"):
                for part in ("text", "confirm", "dismiss"):
                    c.check(f"rust = {other_name}: {k}.{part}", (B.get(k) or {}).get(part) == (O.get(k) or {}).get(part),
                            f"{(B.get(k) or {}).get(part)!r} ≠ {(O.get(k) or {}).get(part)!r}")
            for part in ("text", "confirm", "dismiss"):
                rb = (B.get("revoke_dialog") or {}).get(part)
                ro = (O.get("revoke_dialog") or {}).get(part)
                c.check(f"rust = {other_name}: revoke_dialog.{part}", rb == ro, f"{rb!r} ≠ {ro!r}")
            qb, qo = B.get("qr_dialog") or {}, O.get("qr_dialog") or {}
            c.check(f"rust = {other_name}: diálogo del QR (título y botón)",
                    (qb.get("title"), qb.get("confirm")) == (qo.get("title"), qo.get("confirm")), f"{qb} ≠ {qo}")
            c.check(f"rust = {other_name}: título de pegar tarjeta", B.get("paste_title") == O.get("paste_title"),
                    f"{B.get('paste_title')!r} ≠ {O.get('paste_title')!r}")
            c.check(f"rust = {other_name}: opciones de caducidad", B.get("ttl_options") == O.get("ttl_options"),
                    f"{B.get('ttl_options')} ≠ {O.get('ttl_options')}")
        if "compose" in records:
            A = records["compose"]
            def norm(sem: dict) -> dict:
                return {k: {**v, "text": strip_time(v.get("text"))} for k, v in sem.items() if k in HOME_TAGS}

            fails, geometry = compare(norm(A.get("sem_home", {})), norm(B.get("sem_home", {})))
            c.check("rust = compose: semántica de la pantalla principal", not fails, "; ".join(fails))
            records["geometry_vs_compose"] = geometry
            c.check("rust = compose: semántica de la fila de contacto", A.get("contact_sem") == B.get("contact_sem"),
                    f"{A.get('contact_sem')} ≠ {B.get('contact_sem')}")
            c.check("rust = compose: diálogo del QR (huella)", strip_time((A.get("qr_dialog") or {}).get("text")) ==
                    strip_time((B.get("qr_dialog") or {}).get("text")))
            for k in ("draft_rotated", "paste_rotated"):
                c.check(f"rust = compose: {k}", A.get(k) == B.get(k), f"{A.get(k)!r} ≠ {B.get(k)!r}")

    print("== medidas")
    for n, r in records.items():
        if isinstance(r, dict) and "cold_start_ms" in r:
            print(f"   {n}: arranque {r['cold_start_ms']} ms · PSS {r['pss_kb']} kB · QR ×5 {r['gfx_qr']}")
    stamp = dt.datetime.now(dt.timezone.utc).strftime("%Y%m%dT%H%M%SZ")
    out = REPO / "tests/ui/results" / f"e2e-mesh-{stamp}.json"
    out.parent.mkdir(parents=True, exist_ok=True)
    for r in records.values():
        if isinstance(r, dict):
            r.pop("sem_home", None)
            r.pop("card", None)
    out.write_text(json.dumps({"checks": c.results, "records": records, "linksim": sim_status[:2000]},
                              ensure_ascii=False, indent=1))
    bad = [r for r in c.results if not r["ok"]]
    print(f"== {len(c.results) - len(bad)}/{len(c.results)} comprobaciones · {out.relative_to(REPO)}")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
