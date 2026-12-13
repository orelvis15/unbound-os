#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Simulador de enlaces de la malla para el laboratorio (§11).

La red virtual del emulador no impone saltos, así que el adaptador de
laboratorio de UnboundMesh (solo debug) se conecta aquí por "adb reverse"
y este proceso decide qué nodos se ven. Nunca permite A–C: la entrega A → C
solo puede ocurrir guardando y reenviando en B.

    python3 -I tests/lab/mesh_linksim.py --evidence out/mesh-linksim.json &
    for s in 5560 5562 5564; do adb -s emulator-$s reverse tcp:7701 tcp:7701; done
    printf 'phase ab\\n' | nc 127.0.0.1 7702     # A–B
    printf 'phase none\\n' | nc 127.0.0.1 7702   # A se va
    printf 'phase bc\\n' | nc 127.0.0.1 7702     # B–C
    printf 'status\\n' | nc 127.0.0.1 7702       # contadores por enlace (JSON)
    printf 'quit\\n' | nc 127.0.0.1 7702         # escribe la evidencia y sale

Puertos solo en 127.0.0.1: 7701 nodos, 7702 control. Tramas de 4 bytes de
longitud (big-endian) + contenido; ver LabTcpTransport.java.
Opciones --loss y --dup (con --seed) para pruebas de robustez.
"""
import argparse
import json
import random
import socket
import struct
import sys
import threading
import time

FORBIDDEN = {frozenset("AC")}
PHASES = {
    "none": set(),
    "ab": {frozenset("AB")},
    "bc": {frozenset("BC")},
    "ab,bc": {frozenset("AB"), frozenset("BC")},
}
MAX_FRAME = 64 * 1024


def read_frame(sock):
    head = recv_exact(sock, 4)
    if head is None:
        return None
    (n,) = struct.unpack(">I", head)
    if n > MAX_FRAME:
        raise ValueError("trama demasiado grande")
    return recv_exact(sock, n)


def recv_exact(sock, n):
    buf = b""
    while len(buf) < n:
        chunk = sock.recv(n - len(buf))
        if not chunk:
            return None
        buf += chunk
    return buf


class Sim:
    def __init__(self, loss, dup, seed):
        self.lock = threading.Lock()
        self.nodes = {}          # nombre -> socket
        self.edges = set()       # aristas permitidas en la fase actual
        self.phase = "none"
        self.loss = loss
        self.dup = dup
        self.rng = random.Random(seed)
        self.stats = {}          # "A>B" -> {"frames": n, "bytes": n, "dropped": n}
        self.blocked = 0         # tramas a vecinos no permitidos
        self.history = []        # (utc, fase)
        self.started = time.time()

    def _send(self, name, payload):
        s = self.nodes.get(name)
        if s is None:
            return False
        try:
            s.sendall(struct.pack(">I", len(payload)) + payload)
            return True
        except OSError:
            return False

    def _linked(self, a, b):
        return frozenset((a, b)) in self.edges and a in self.nodes and b in self.nodes

    def set_phase(self, phase):
        if phase not in PHASES:
            raise ValueError("fase desconocida")
        new = PHASES[phase]
        assert not (new & FORBIDDEN), "A–C nunca se permite"
        with self.lock:
            old = {e for e in self.edges if all(n in self.nodes for n in e)}
            self.edges = set(new)
            self.phase = phase
            self.history.append((time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()), phase))
            now = {e for e in self.edges if all(n in self.nodes for n in e)}
            for e in old - now:
                a, b = sorted(e)
                self._send(a, b"D" + b.encode())
                self._send(b, b"D" + a.encode())
            for e in now - old:
                a, b = sorted(e)
                self._send(a, b"U" + b.encode())
                self._send(b, b"U" + a.encode())
        print(f"fase {phase}", flush=True)

    def join(self, name, sock):
        with self.lock:
            prev = self.nodes.get(name)
            if prev is not None:
                try:
                    prev.close()
                except OSError:
                    pass
            self.nodes[name] = sock
            for e in self.edges:
                if name in e:
                    other = next(iter(e - {name}))
                    if other in self.nodes:
                        self._send(name, b"U" + other.encode())
                        self._send(other, b"U" + name.encode())
        print(f"nodo {name} conectado", flush=True)

    def leave(self, name, sock):
        with self.lock:
            if self.nodes.get(name) is not sock:
                return
            del self.nodes[name]
            for e in self.edges:
                if name in e:
                    other = next(iter(e - {name}))
                    self._send(other, b"D" + name.encode())
        print(f"nodo {name} desconectado", flush=True)

    def forward(self, src, frame):
        if len(frame) < 2:
            return
        n = frame[1]
        dst = frame[2:2 + n].decode("utf-8", "replace")
        data = frame[2 + n:]
        with self.lock:
            key = f"{src}>{dst}"
            st = self.stats.setdefault(key, {"frames": 0, "bytes": 0, "dropped": 0})
            if not self._linked(src, dst):
                self.blocked += 1
                st["dropped"] += 1
                return
            if self.loss and self.rng.random() < self.loss:
                st["dropped"] += 1
                return
            out = b"F" + bytes([len(src.encode())]) + src.encode() + data
            copies = 2 if self.dup and self.rng.random() < self.dup else 1
            for _ in range(copies):
                self._send(dst, out)
            st["frames"] += 1
            st["bytes"] += len(data)

    def status(self):
        with self.lock:
            return {
                "phase": self.phase,
                "nodes": sorted(self.nodes),
                "edges": sorted("".join(sorted(e)) for e in self.edges),
                "links": self.stats,
                "blocked_frames": self.blocked,
                "a_c_frames": sum(v["frames"] for k, v in self.stats.items()
                                  if k in ("A>C", "C>A")),
                "history": self.history,
            }


def serve_node(sim, sock):
    name = None
    try:
        hello = read_frame(sock)
        if not hello or hello[:1] != b"H":
            return
        name = hello[1:].decode("utf-8", "replace")[:16]
        sim.join(name, sock)
        while True:
            f = read_frame(sock)
            if f is None:
                break
            if f[:1] == b"F":
                sim.forward(name, f)
    except (OSError, ValueError):
        pass
    finally:
        if name:
            sim.leave(name, sock)
        try:
            sock.close()
        except OSError:
            pass


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--port", type=int, default=7701)
    ap.add_argument("--control", type=int, default=7702)
    ap.add_argument("--loss", type=float, default=0.0)
    ap.add_argument("--dup", type=float, default=0.0)
    ap.add_argument("--seed", type=int, default=1)
    ap.add_argument("--evidence", help="JSON con contadores por enlace al salir")
    args = ap.parse_args(argv)

    sim = Sim(args.loss, args.dup, args.seed)
    nodes = socket.create_server(("127.0.0.1", args.port), reuse_port=False)
    ctl = socket.create_server(("127.0.0.1", args.control))
    stop = threading.Event()

    def accept_nodes():
        while not stop.is_set():
            try:
                s, _ = nodes.accept()
            except OSError:
                return
            s.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
            threading.Thread(target=serve_node, args=(sim, s), daemon=True).start()

    threading.Thread(target=accept_nodes, daemon=True).start()
    print(f"simulador en 127.0.0.1:{args.port}, control en 127.0.0.1:{args.control}", flush=True)

    while not stop.is_set():
        c, _ = ctl.accept()
        with c:
            line = c.makefile("r").readline().strip()
            try:
                if line.startswith("phase "):
                    sim.set_phase(line.split(None, 1)[1])
                    reply = {"ok": True, "phase": sim.phase}
                elif line == "status":
                    reply = sim.status()
                elif line == "quit":
                    reply = sim.status()
                    stop.set()
                else:
                    reply = {"ok": False, "error": "orden desconocida"}
            except (ValueError, AssertionError) as e:
                reply = {"ok": False, "error": str(e)}
            c.sendall((json.dumps(reply) + "\n").encode())
    if args.evidence:
        with open(args.evidence, "w") as f:
            json.dump(sim.status(), f, indent=2)
    nodes.close()
    ctl.close()
    return 0


if __name__ == "__main__":
    sys.exit(main())
