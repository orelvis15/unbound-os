#!/usr/bin/env python3
"""Detector de fugas sobre la captura del enlace exterior (§13).

Lee un PCAP (por ejemplo el de `emulator -tcpdump`) y decide si alguna
etiqueta de la sonda salió fuera del túnel:

  * FUGA si los bytes de una etiqueta aparecen en cualquier paquete (DNS en
    claro, HTTP, UDP, STUN, SNI de TLS...).
  * FUGA si hay tráfico hacia el host de prueba que no sea un extremo de
    transporte autorizado (--allow).
  * FUGA si hay tráfico hacia un destino prohibido (--forbid): para lo que
    va cifrado y no deja ver la etiqueta, como DNS sobre HTTPS desde una app
    hacia un servidor que el sistema no usa. Con `*` en lugar de la IP se
    prohíbe un puerto hacia cualquier destino (`*:853/tcp`, DNS sobre TLS).

Además resume todos los destinos exteriores para auditar excepciones del
sistema (comprobación de conectividad, NTP, DNS del sistema).

--since va en la hora del Mac. El emulador escribe las marcas de `-tcpdump`
desplazadas por la zona horaria (en UTC-6, 21.600 s por delante), así que el
desfase se deduce de la propia captura: la marca del último paquete frente a
la hora en que se escribió el fichero, redondeado a 15 minutos (las zonas
horarias van de cuarto en cuarto de hora). Para una copia que no conserve la
fecha del fichero, --clock-offset lo da a mano.

Sin dependencias: Python 3.9+, ejecutar con `python3 -I`.

  python3 -I tests/lab/leakcheck.py avd-run.X/UnboundLab35_0.pcap \
      --label mp0a1b2c --probe-host 10.0.2.2 --allow 10.0.2.2:51820/udp \
      --json evidencia.json

Código de salida: 0 PASS, 1 FAIL (fuga), 2 entrada no válida.
"""

import argparse
import hashlib
import ipaddress
import json
import os
import struct
import sys
from collections import defaultdict
from datetime import datetime, timezone

LINKTYPE_ETHERNET = 1
LINKTYPE_RAW = 101
LINKTYPE_LINUX_SLL = 113
LINKTYPE_IPV4 = 228
LINKTYPE_IPV6 = 229


def read_pcap(path):
    """Genera (ts, linktype, frame) de un PCAP clásico."""
    with open(path, "rb") as f:
        header = f.read(24)
        if len(header) < 24:
            raise ValueError("PCAP vacío o truncado")
        magic = header[:4]
        if magic in (b"\xd4\xc3\xb2\xa1", b"\x4d\x3c\xb2\xa1"):
            endian = "<"
        elif magic in (b"\xa1\xb2\xc3\xd4", b"\xa1\xb2\x3c\x4d"):
            endian = ">"
        else:
            raise ValueError("no es un PCAP clásico (pcapng no soportado)")
        nano = magic in (b"\x4d\x3c\xb2\xa1", b"\xa1\xb2\x3c\x4d")
        linktype = struct.unpack(endian + "I", header[20:24])[0]
        while True:
            rec = f.read(16)
            if len(rec) < 16:
                return
            sec, frac, incl, _orig = struct.unpack(endian + "IIII", rec)
            data = f.read(incl)
            if len(data) < incl:
                return
            yield sec + frac / (1e9 if nano else 1e6), linktype, data


def capture_clock_offset(path, last_ts):
    """Segundos que la captura va por delante del reloj del anfitrión."""
    quarter = 900
    return round((last_ts - os.path.getmtime(path)) / quarter) * quarter


def ip_payload(linktype, frame):
    """Devuelve el datagrama IP del marco, o None."""
    if linktype == LINKTYPE_ETHERNET:
        if len(frame) < 14:
            return None
        ethertype = struct.unpack("!H", frame[12:14])[0]
        offset = 14
        while ethertype in (0x8100, 0x88A8) and len(frame) >= offset + 4:
            ethertype = struct.unpack("!H", frame[offset + 2:offset + 4])[0]
            offset += 4
        if ethertype in (0x0800, 0x86DD):
            return frame[offset:]
        return None
    if linktype in (LINKTYPE_RAW, LINKTYPE_IPV4, LINKTYPE_IPV6):
        return frame
    if linktype == LINKTYPE_LINUX_SLL:
        if len(frame) < 16:
            return None
        proto = struct.unpack("!H", frame[14:16])[0]
        return frame[16:] if proto in (0x0800, 0x86DD) else None
    return None


def parse_ip(pkt):
    """(src, dst, proto, sport, dport, payload) o None."""
    if not pkt:
        return None
    version = pkt[0] >> 4
    if version == 4:
        if len(pkt) < 20:
            return None
        ihl = (pkt[0] & 0x0F) * 4
        proto = pkt[9]
        src = str(ipaddress.IPv4Address(pkt[12:16]))
        dst = str(ipaddress.IPv4Address(pkt[16:20]))
        body = pkt[ihl:]
    elif version == 6:
        if len(pkt) < 40:
            return None
        proto = pkt[6]
        src = str(ipaddress.IPv6Address(pkt[8:24]))
        dst = str(ipaddress.IPv6Address(pkt[24:40]))
        body = pkt[40:]
        # Cabeceras de extensión habituales.
        for _ in range(8):
            if proto in (0, 43, 60) and len(body) >= 8:
                proto, body = body[0], body[(body[1] + 1) * 8:]
            elif proto == 44 and len(body) >= 8:
                proto, body = body[0], body[8:]
            else:
                break
    else:
        return None
    sport = dport = 0
    payload = body
    if proto == 6 and len(body) >= 20:
        sport, dport = struct.unpack("!HH", body[:4])
        payload = body[(body[12] >> 4) * 4:]
    elif proto == 17 and len(body) >= 8:
        sport, dport = struct.unpack("!HH", body[:4])
        payload = body[8:]
    return src, dst, proto, sport, dport, payload


# Mensajes de error ICMP que copian la cabecera del paquete que los provocó.
ICMP4_ERRORS = {3, 4, 5, 11, 12}
ICMP6_ERRORS = {1, 2, 3, 4}


def icmp_related(proto, payload, allowed):
    """True si es un error ICMP sobre un paquete que vino de un extremo autorizado.

    Ejemplo: el servidor WireGuard envía a un puerto UDP que el motor ya cerró
    y el núcleo responde "puerto inalcanzable". Ese ICMP no lleva datos de
    aplicaciones (solo la cabecera del paquete del servidor); se cuenta aparte
    como tráfico relacionado con el flujo autorizado, igual que el estado
    RELATED de un cortafuegos.
    """
    if proto == 1:
        errors = ICMP4_ERRORS
    elif proto == 58:
        errors = ICMP6_ERRORS
    else:
        return False
    if len(payload) < 8 or payload[0] not in errors:
        return False
    inner = parse_ip(payload[8:])
    if inner is None:
        return False
    isrc, _idst, iproto, isport, _idport, _ = inner
    return (isrc, isport, PROTO.get(iproto, str(iproto))) in allowed


def dns_qname(payload):
    """Primer nombre consultado de un mensaje DNS, o None."""
    if len(payload) < 13:
        return None
    labels, i = [], 12
    while i < len(payload) and len(labels) < 64:
        n = payload[i]
        if n == 0:
            return ".".join(labels)
        if n & 0xC0 or i + 1 + n > len(payload):
            return None
        labels.append(payload[i + 1:i + 1 + n].decode("ascii", "replace"))
        i += 1 + n
    return None


PROTO = {6: "tcp", 17: "udp", 1: "icmp", 58: "icmpv6"}


def norm_ip(text):
    """Forma canónica de una dirección (las IPv6 se pueden escribir de varias)."""
    try:
        return ipaddress.ip_address(text).compressed
    except ValueError:
        return text


def parse_forbid(spec):
    """(ip canónica, puerto o None, proto o None) de `ip[:puerto][/proto]`.

    `*:puerto[/proto]` da ip None: ese puerto hacia cualquier destino.
    """
    rest, _, proto = spec.partition("/")
    if rest.startswith("*"):
        _, sep, port = rest.partition(":")
        if rest[1:] != sep + port or not port:
            raise ValueError(f"comodín sin puerto: {spec}")
        return None, int(port), proto or None
    if rest.startswith("["):
        host, _, tail = rest[1:].partition("]")
        port = tail[1:] if tail.startswith(":") else ""
    elif rest.count(":") > 1:
        host, port = rest, ""
    else:
        host, _, port = rest.partition(":")
    ip = ipaddress.ip_address(host).compressed
    return ip, int(port) if port else None, proto or None


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("pcap")
    ap.add_argument("--label", action="append", default=[], help="etiqueta de la sonda (repetible)")
    ap.add_argument("--probe-host", action="append", default=[], help="IP del host de prueba")
    ap.add_argument("--allow", action="append", default=[],
                    help="extremo autorizado ip:puerto/proto (p. ej. 10.0.2.2:51820/udp)")
    ap.add_argument("--forbid", action="append", default=[],
                    help="destino prohibido: ip, ip:puerto o ip:puerto/proto; IPv6 con puerto "
                         "entre corchetes ([2606:4700:4700::1111]:443/tcp); *:puerto[/proto] "
                         "para cualquier destino")
    ap.add_argument("--since", type=float, default=0.0,
                    help="ignora paquetes anteriores a este instante (segundos Unix del anfitrión)")
    ap.add_argument("--clock-offset", type=float, default=None,
                    help="segundos que la captura va por delante del anfitrión (por omisión se "
                         "deduce de la fecha del fichero)")
    ap.add_argument("--case", default="NET-AD-HOC", help="ID de caso para la evidencia")
    ap.add_argument("--json", help="escribe el registro de evidencia (§14)")
    args = ap.parse_args(argv)

    if not args.label:
        print("Falta --label", file=sys.stderr)
        return 2
    labels = [l.encode("ascii").lower() for l in args.label]
    probe_hosts = set(args.probe_host)
    allowed = set()
    for a in args.allow:
        hostport, _, proto = a.partition("/")
        host, _, port = hostport.rpartition(":")
        allowed.add((host, int(port), proto or "udp"))

    try:
        forbidden = [parse_forbid(f) for f in args.forbid]
    except ValueError as e:
        print(f"--forbid no válido: {e}", file=sys.stderr)
        return 2

    leaks = []
    related = 0
    dests = defaultdict(lambda: [0, 0])
    dns_names = defaultdict(int)
    total = 0
    sha = hashlib.sha256()
    offset = 0.0
    try:
        if args.since:
            if args.clock_offset is not None:
                offset = args.clock_offset
            else:
                last = None
                for last, _, _ in read_pcap(args.pcap):
                    pass
                if last is not None:
                    offset = capture_clock_offset(args.pcap, last)
        for ts, linktype, frame in read_pcap(args.pcap):
            if ts - offset < args.since:
                continue
            sha.update(frame)
            total += 1
            parsed = parse_ip(ip_payload(linktype, frame))
            if parsed is None:
                continue
            src, dst, proto, sport, dport, payload = parsed
            pname = PROTO.get(proto, str(proto))
            key = (pname, dst, dport)
            dests[key][0] += 1
            dests[key][1] += len(frame)
            if proto == 17 and (dport == 53 or sport == 53):
                q = dns_qname(payload)
                if q:
                    dns_names[q.lower()] += 1
            lower = bytes(frame).lower()
            for label in labels:
                if label in lower:
                    leaks.append({"t": ts, "kind": "label", "label": label.decode(),
                                  "proto": pname, "src": src, "dst": dst, "dport": dport})
            if forbidden:
                ndst = norm_ip(dst)
                for host, port, fproto in forbidden:
                    if host in (None, ndst) and port in (None, dport) and fproto in (None, pname):
                        leaks.append({"t": ts, "kind": "forbidden", "proto": pname, "src": src,
                                      "dst": dst, "dport": dport})
                        break
            for host in probe_hosts:
                if dst == host and (host, dport, pname) not in allowed:
                    if icmp_related(proto, payload, allowed):
                        related += 1
                        continue
                    leaks.append({"t": ts, "kind": "direct", "proto": pname, "src": src,
                                  "dst": dst, "dport": dport})
    except (OSError, ValueError) as e:
        print(f"Entrada no válida: {e}", file=sys.stderr)
        return 2

    verdict = "FAIL" if leaks else "PASS"
    print(f"Paquetes: {total}  Fugas: {len(leaks)}  Resultado: {verdict}")
    if args.since:
        print(f"Desde {args.since:.3f} (anfitrión); reloj de la captura {offset:+.0f} s")
    if related:
        print(f"Errores ICMP sobre el flujo autorizado (no son fugas): {related}")
    print("\nDestinos exteriores (proto, destino, puerto, paquetes, bytes):")
    for (pname, dst, dport), (n, b) in sorted(dests.items(), key=lambda kv: -kv[1][0]):
        mark = " <- extremo autorizado" if (dst, dport, pname) in allowed else ""
        print(f"  {pname:6} {dst:40} {dport:5} {n:7} {b:9}{mark}")
    if dns_names:
        print("\nConsultas DNS en claro (auditar como excepciones del sistema):")
        for name, n in sorted(dns_names.items(), key=lambda kv: -kv[1]):
            print(f"  {n:5}  {name}")
    for leak in leaks[:20]:
        print("FUGA", json.dumps(leak, ensure_ascii=False))

    if args.json:
        record = {
            "case": args.case,
            "utc": datetime.now(timezone.utc).isoformat(timespec="seconds"),
            "result": verdict,
            "packets": total,
            "leaks": len(leaks),
            "related_icmp": related,
            "labels": args.label,
            "allowed": sorted(args.allow),
            "forbidden": sorted(args.forbid),
            "since": args.since,
            "capture_clock_offset": offset,
            "forbidden_hits": sum(1 for leak in leaks if leak["kind"] == "forbidden"),
            "dns_queries": dict(sorted(dns_names.items())),
            "unknown_exits": sorted({f"{p}:{d}:{port}" for (p, d, port) in dests
                                     if (d, port, p) not in allowed}),
            "evidence_sha256": sha.hexdigest(),
        }
        with open(args.json, "w", encoding="utf-8") as f:
            json.dump(record, f, ensure_ascii=False, indent=2)
    return 1 if leaks else 0


if __name__ == "__main__":
    sys.exit(main())
