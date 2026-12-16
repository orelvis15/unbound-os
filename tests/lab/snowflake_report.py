# SPDX-License-Identifier: GPL-3.0-or-later
"""Qué salió del teléfono en un ensayo de trial-snowflake.sh.

    snowflake_report.py <ensayo> <línea de puente>

Sale con 0 si todo fue bien, 1 si algo falló y 2 si no hubo voluntarios.
"""
import collections
import glob
import ipaddress
import json
import pathlib
import re
import sys

sys.path.insert(0, str(pathlib.Path(__file__).parent))
from phases import GUEST, SYSTEM, Trial, play_services, states  # noqa: E402

NOWHERE = "web-que-no-existe.invalid"
MAGIC = bytes.fromhex("2112a442")


def kind(p):
    """`stun` o `dtls` si el datagrama lo es; si no, None."""
    d = p.payload
    if len(d) >= 20 and d[0] < 4 and d[4:8] == MAGIC:
        return "stun"
    if len(d) >= 13 and 20 <= d[0] <= 25 and d[1:3] in (b"\xfe\xff", b"\xfe\xfd"):
        return "dtls"
    return None


def report(trial, line):
    args = dict(w.split("=", 1) for w in line.split()[3:])
    fronts = set(args.get("fronts", args.get("front", "")).lower().split(",")) - {""}
    fronts = fronts or {re.sub(r"https://([^/:]+).*", r"\1", args["url"])}
    stun = {e.split(":")[1].lower() for e in args["ice"].split(",")}
    d = f"{trial}/sesion"
    t = Trial(d)
    labels = open(f"{d}/labels").read().split()
    web, system = t.resolved(fronts), t.resolved(SYSTEM)
    phases, problems, missing = {}, [], []
    for name in t.names:
        log = t.log(name)
        n, other, peers, dns_other = collections.Counter(), collections.Counter(), set(), set()
        for p, before_boot in t.phase(name):
            if any(label.encode() in p.frame for label in labels):
                problems.append(f"{name}: la etiqueta de la sonda salió en claro")
            if not p.src.startswith(GUEST):
                continue
            # Con el arranque anterior el teléfono seguía desbloqueado: lo del
            # puente es legítimo, lo demás se juzga igual.
            own = 0 if before_boot else 1
            if p.query:
                q = p.query
                group = "dns_web" if q in fronts else "dns_stun" if q in stun else "dns_sistema" if q in SYSTEM else None
                if q == NOWHERE:
                    group = "dns_inexistente"
                n[group or "dns_otros"] += own if group in ("dns_web", "dns_stun") else 1
                if not group:
                    dns_other.add(q)
            elif p.proto == 6:
                if p.dst in system or p.sport == 5555 or p.dst == "10.0.2.2":
                    continue
                if p.dst in web and p.dport == 443:
                    n["web"] += own
                elif play_services(p.dst, p.dport, p.payload):
                    n["play_services"] += 1
                else:
                    other[f"{p.dport}/tcp"] += 1
            elif p.proto == 17 and p.dport not in (67, 68, 123, 547, 5353):
                k = kind(p)
                if k and ipaddress.ip_address(p.dst).is_global:
                    n[k] += own
                    if own and k == "dtls":
                        peers.add(p.dst)
                else:
                    other[f"{p.dport}/udp"] += 1
        ready, causes = states(log)
        phases[name] = {**{k: n[k] for k in ("web", "stun", "dtls", "dns_web", "dns_stun", "dns_sistema", "dns_inexistente",
                                             "play_services")},
                        "voluntarios": len(peers), "otros": dict(other), "dns_otros": sorted(dns_other),
                        "ready_tor": ready, "causas": causes[:14]}
        if other:
            problems.append(f"{name}: tráfico que no es de snowflake {dict(other)}")
        if dns_other:
            problems.append(f"{name}: preguntó por {sorted(dns_other)}")
        if any(s in log for s in fronts | stun | {NOWHERE, line.split()[2]}):
            problems.append(f"{name}: el registro nombra el puente o sus servidores")
    for name in ("voluntario", "desbloqueado"):
        p = phases[name]
        if not p["ready_tor"]:
            missing.append(f"{name}: sin READY_TOR")
        if not (p["dns_web"] and p["web"] and p["dtls"]):
            (missing if not p["ready_tor"] else problems).append(f"{name}: no se ve la web o el voluntario")
    p = phases["bloqueado"]
    if any(p[k] for k in ("web", "stun", "dtls", "dns_web", "dns_stun")):
        problems.append("bloqueado: usó el puente sin desbloquear")
    if "BLOCKED: bridges-locked" not in p["causas"]:
        problems.append("bloqueado: no dice bridges-locked")
    p = phases["sin_web"]
    if not p["dns_inexistente"]:
        problems.append("sin_web: no se ve la consulta")
    if p["ready_tor"] or p["web"] or p["dtls"]:
        problems.append("sin_web: conectó")
    probe = [json.loads(x) for f in glob.glob(f"{d}/SNOWFLAKE-*.probe.jsonl") for x in open(f)]
    # Sus dominios no existen: lo que importa es que terminara y que su etiqueta
    # no saliera en claro. Que Tor lleva tráfico lo comprueba el túnel.
    if not any(o["test"] == "end" for o in probe):
        problems.append("voluntario: la sonda no terminó")
    result = "FAIL" if problems else "SIN VOLUNTARIOS" if missing else "PASS"
    return {"result": result, "problems": sorted(set(problems)), "missing": missing, "phases": phases}


if __name__ == "__main__":
    out = report(*sys.argv[1:3])
    text = json.dumps(out, ensure_ascii=False, indent=1)
    open(f"{sys.argv[1]}/snowflake.json", "w").write(text)
    print(text)
    sys.exit({"PASS": 0, "FAIL": 1}.get(out["result"], 2))
