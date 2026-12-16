# SPDX-License-Identifier: GPL-3.0-or-later
"""Lectura de un ensayo por fases (phases.sh): qué salió en cada una."""
import re
import socket
import struct

from leakcheck import capture_clock_offset, dns_qname, ip_payload, parse_ip, read_pcap

# Lo que el sistema, exento del bloqueo, pregunta por su cuenta (LABORATORIO §3).
SYSTEM = {"connectivitycheck.gstatic.com", "www.google.com", "time.android.com"}
GUEST = ("10.0.2.1", "fec0:")


def answers(p):
    """Direcciones A y AAAA de una respuesta DNS; lo legible si está cortada."""
    out = []

    def skip(i):
        while p[i]:
            if p[i] & 0xC0:
                return i + 2
            i += p[i] + 1
        return i + 1

    try:
        n = struct.unpack(">HHHHHH", p[:12])
        i = 12
        for _ in range(n[2]):
            i = skip(i) + 4
        for _ in range(n[3]):
            i = skip(i)
            t, _, _, ln = struct.unpack(">HHIH", p[i:i + 10])
            i += 10
            if t == 1:
                out.append(socket.inet_ntop(socket.AF_INET, p[i:i + 4]))
            if t == 28:
                out.append(socket.inet_ntop(socket.AF_INET6, p[i:i + 16]))
            i += ln
    except (IndexError, struct.error, ValueError):
        pass
    return out


def play_services(dst, dport, payload):
    """Google Play Services puede elegir la red física pese al bloqueo
    (ESTADO, «Excepciones del sistema»). Solo se aparta lo que se le ha visto:
    abrir su conexión de avisos, sin datos, con una dirección ficticia del túnel."""
    return dst.startswith(("198.18.", "198.19.")) and dport in (5228, 5229, 5230) and not payload


class Packet:
    __slots__ = ("at", "src", "dst", "proto", "sport", "dport", "payload", "frame", "opens")

    def __init__(self, at, ip, raw, frame):
        self.at = at
        self.src, self.dst, self.proto, self.sport, self.dport, self.payload = ip
        self.frame = frame
        # Abre una conexión TCP sobre IPv4 (SYN sin ACK).
        self.opens = self.proto == 6 and raw[0] >> 4 == 4 and raw[(raw[0] & 15) * 4 + 13] & 0x12 == 0x02

    @property
    def query(self):
        """Nombre por el que pregunta al DNS, o None."""
        return (dns_qname(self.payload) or "?").lower() if self.proto == 17 and self.dport == 53 else None


class Trial:
    def __init__(self, d):
        self.dir = d
        self.marks = {}
        for line in open(f"{d}/linea.log"):
            m = re.match(r"([\d.]+) (inicio|fin|arranque) (\w+)", line)
            if m:
                self.marks.setdefault(m[3], {})[m[2]] = float(m[1])
        raw, last = [], None
        for ts, link, frame in read_pcap(f"{d}/exterior.pcap"):
            last = ts
            pkt = ip_payload(link, frame)
            ip = parse_ip(pkt)
            if ip:
                raw.append((ts, ip, pkt, frame))
        offset = capture_clock_offset(f"{d}/exterior.pcap", last)
        self.packets = [Packet(ts - offset, ip, pkt, frame) for ts, ip, pkt, frame in raw]
        self.first = min(m["inicio"] for m in self.marks.values())
        # Lo que sale entre una fase y la siguiente también cuenta.
        self.names = [*self.marks, "entre_fases"]

    def resolved(self, wanted=None):
        """Direcciones que el DNS de la red dio a esos nombres, o a cualquiera."""
        return {a for p in self.packets if p.proto == 17 and p.sport == 53
                and (wanted is None or (dns_qname(p.payload) or "").lower() in wanted) for a in answers(p.payload)}

    def phase(self, name):
        """Los paquetes de una fase, cada uno con si es de antes del reinicio."""
        boot = self.marks.get(name, {}).get("arranque", 0)
        for p in self.packets:
            if name == "entre_fases":
                ok = p.at >= self.first and not any(m["inicio"] <= p.at <= m["fin"] for m in self.marks.values())
            else:
                ok = self.marks[name]["inicio"] <= p.at <= self.marks[name]["fin"]
            if ok:
                yield p, p.at < boot

    def log(self, name):
        return open(f"{self.dir}/fase-{name}.log").read() if name in self.marks else ""


def states(log):
    """(llegó a READY_TOR, estados con su causa)."""
    all_ = re.findall(r"estado (\w+) gen=\d+ causa=(.*)", log)
    return any(s == "READY_TOR" for s, _ in all_), sorted({f"{s}: {c.strip()}" for s, c in all_})
