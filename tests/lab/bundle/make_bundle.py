#!/usr/bin/env python3
"""Genera la clave de firma de laboratorio y paquetes de configuración firmados.

Solo laboratorio (§9, §14): la clave de firma de producción vive fuera del
servidor de compilación, con revisión por dos personas. Este script usa el
binario `openssl` para no depender de bibliotecas de Python.

  # 1. Clave de laboratorio + recurso debug con la clave pública de confianza
  python3 -I tests/lab/bundle/make_bundle.py keygen

  # 2. Paquete con un proveedor WireGuard
  python3 -I tests/lab/bundle/make_bundle.py bundle \
      --endpoint 10.0.2.2:51820 --server-pub <b64> --address 10.66.0.2/32 \
      --dns 10.66.0.1 --lab-private-key <b64> --out tests/lab/out/lab.unbound

Formato: apps/tunnel/src/main/java/com/neomambi/unbound/tunnel/core/ConfigBundle.java
"""

import argparse
import base64
import json
import os
import subprocess
import sys
import tempfile
import time

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.abspath(os.path.join(HERE, "..", "..", ".."))
OUT = os.path.join(REPO, "tests", "lab", "out")
KEY = os.path.join(OUT, "lab-signing.pem")
KEY_ID = "lab"
FORMAT = "unbound-bundle/1"
DEBUG_RES = os.path.join(REPO, "apps", "tunnel", "src", "debug", "res", "values", "catalog_keys.xml")


def openssl(*args, data=None):
    return subprocess.run(["openssl", *args], input=data, check=True, capture_output=True).stdout


def public_spki_b64():
    der = openssl("pkey", "-in", KEY, "-pubout", "-outform", "DER")
    return base64.b64encode(der).decode()


def keygen(_args):
    os.makedirs(OUT, exist_ok=True)
    if not os.path.exists(KEY):
        openssl("genpkey", "-algorithm", "EC", "-pkeyopt", "ec_paramgen_curve:P-256", "-out", KEY)
        os.chmod(KEY, 0o600)
        print(f"clave de laboratorio creada: {KEY}")
    else:
        print(f"clave de laboratorio existente: {KEY}")
    os.makedirs(os.path.dirname(DEBUG_RES), exist_ok=True)
    with open(DEBUG_RES, "w", encoding="utf-8") as f:
        f.write('<?xml version="1.0" encoding="utf-8"?>\n'
                "<!-- Generado por tests/lab/bundle/make_bundle.py. Solo variante debug. -->\n"
                "<resources>\n"
                '    <string-array name="catalog_trusted_keys" translatable="false">\n'
                f"        <item>{KEY_ID}:{public_spki_b64()}</item>\n"
                "    </string-array>\n"
                "</resources>\n")
    print(f"recurso debug escrito: {DEBUG_RES}")


def bundle(args):
    if not os.path.exists(KEY):
        print("Falta la clave: ejecutar primero 'keygen'", file=sys.stderr)
        return 2
    now = int(time.time())
    provider = {
        "name": args.name,
        "endpoint": args.endpoint,
        "public_key": args.server_pub,
        "preshared_key": args.psk,
        "addresses": args.address,
        "dns": args.dns,
        "allowed_ips": ["0.0.0.0/0", "::/0"],
        "mtu": args.mtu,
        "persistent_keepalive": 0,
    }
    if args.lab_private_key:
        provider["lab_private_key"] = args.lab_private_key
    payload = {
        "type": "transport-catalog",
        "issued_at": now - 60,
        "expires_at": now + (args.minutes * 60 if args.minutes else args.days * 86400),
        "wireguard": {"providers": [provider]},
        "tor": {"bridges": args.bridge, "use_bridges": bool(args.bridge)},
    }
    payload_bytes = json.dumps(payload, separators=(",", ":")).encode()
    with tempfile.NamedTemporaryFile(delete=False) as msg:
        msg.write(FORMAT.encode() + b"\n" + payload_bytes)
        msg_path = msg.name
    try:
        sig = openssl("dgst", "-sha256", "-sign", KEY, msg_path)
    finally:
        os.unlink(msg_path)
    outer = {
        "format": FORMAT,
        "key_id": KEY_ID,
        "payload": base64.b64encode(payload_bytes).decode(),
        "signature": base64.b64encode(sig).decode(),
    }
    os.makedirs(os.path.dirname(os.path.abspath(args.out)), exist_ok=True)
    with open(args.out, "w", encoding="utf-8") as f:
        json.dump(outer, f)
    os.chmod(args.out, 0o600)
    print(f"paquete firmado: {args.out} (vence en "
          f"{f'{args.minutes} min' if args.minutes else f'{args.days} días'})")
    return 0


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest="cmd", required=True)
    sub.add_parser("keygen")
    b = sub.add_parser("bundle")
    b.add_argument("--name", default="lab-1")
    b.add_argument("--endpoint", required=True)
    b.add_argument("--server-pub", required=True)
    b.add_argument("--psk")
    b.add_argument("--address", action="append", required=True)
    b.add_argument("--dns", action="append", required=True)
    b.add_argument("--mtu", type=int, default=1280, choices=(1280, 1360, 1420))
    b.add_argument("--lab-private-key", help="solo laboratorio; producción usa la clave del equipo")
    b.add_argument("--bridge", action="append", default=[])
    b.add_argument("--days", type=int, default=7)
    b.add_argument("--minutes", type=int, help="en lugar de --days: para ensayar el vencimiento")
    b.add_argument("--out", required=True)
    args = ap.parse_args(argv)
    if args.cmd == "keygen":
        return keygen(args) or 0
    return bundle(args)


if __name__ == "__main__":
    sys.exit(main())
