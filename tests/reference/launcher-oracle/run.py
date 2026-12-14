#!/usr/bin/env python3
# Copyright 2026 The Unbound OS Authors
# SPDX-License-Identifier: Apache-2.0
"""Oráculo de Launcher3: compara el port de Rust (rust/apps/launcher/src/l3)
con el Java original de Launcher3 ejecutado en un dispositivo Android.

Pasos:
  1. Genera el corpus determinista (gen_corpus.py).
  2. Compila build/l3oracle.dex (build.sh) y lo ejecuta con app_process en el
     dispositivo: info, normalization, probe y run por idioma.
  3. Compila y ejecuta el ejemplo l3_oracle de Rust con las mismas entradas.
  4. Compara sección a sección, clasifica cada diferencia y escribe
     results/summary.json. Las salidas completas quedan en build/work/ (no se
     versionan).

Uso:
  python3 -I tests/reference/launcher-oracle/run.py [--serial emulator-5570]
      [--locales en-US,es-ES,...] [--skip-device] [--work DIR]

Solo usa el dispositivo para ejecutar el oráculo en /data/local/tmp: no
instala apps ni cambia ajustes.
"""

import argparse
import hashlib
import json
import os
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.dirname(os.path.dirname(os.path.dirname(HERE)))
RUST = os.path.join(REPO, "rust")
LOCALES = ["en-US", "es-ES", "tr-TR", "de-DE", "lt-LT", "zh-CN", "ja-JP", "ar"]
DEV_DIR = "/data/local/tmp"
MAIN = "l3oracle.Main"
GRID = ("matches", "matches_space", "label_cmp", "app_cmp")


def log(msg):
    print(msg, flush=True)


def sh(cmd, **kw):
    return subprocess.run(cmd, check=True, **kw)


class Device:
    def __init__(self, serial):
        sdk = os.environ.get("ANDROID_HOME", os.path.expanduser("~/Library/Android/sdk"))
        self.adb = os.path.join(sdk, "platform-tools", "adb")
        self.serial = serial

    def cmd(self, *args, **kw):
        return sh([self.adb, "-s", self.serial, *args], **kw)

    def shell_out(self, *args):
        r = subprocess.run([self.adb, "-s", self.serial, "shell", *args], check=True,
                           capture_output=True, text=True)
        return r.stdout, r.stderr

    def oracle(self, *args):
        return self.shell_out("CLASSPATH=%s/l3oracle.dex" % DEV_DIR, "app_process",
                              "/system/bin", MAIN, *args)


# ------------------------------------------------------------------ lectura

def load_sections(path):
    secs = {}
    cur = None
    with open(path, encoding="ascii") as f:
        for line in f.read().split("\n"):
            if line.startswith("#"):
                cur = line[1:]
                secs[cur] = []
            elif cur is not None:
                secs[cur].append(line)
    for k in secs:
        if secs[k] and secs[k][-1] == "":
            secs[k].pop()
    return secs


def dec(h):
    return [] if h in ("", "-") else [int(h[i:i + 4], 16) for i in range(0, len(h), 4)]


def code_points(u):
    out = []
    i = 0
    while i < len(u):
        c = u[i]
        if 0xD800 <= c <= 0xDBFF and i + 1 < len(u) and 0xDC00 <= u[i + 1] <= 0xDFFF:
            out.append(0x10000 + ((c - 0xD800) << 10) + (u[i + 1] - 0xDC00))
            i += 2
        else:
            out.append(c)
            i += 1
    return out


def read_corpus(path):
    lines = open(path, encoding="ascii").read().split("\n")
    n = int(lines[1].split()[1])
    labels = [dec(h) for h in lines[2:2 + n]]
    m = int(lines[2 + n].split()[1])
    queries = [dec(h) for h in lines[3 + n:3 + n + m]]
    k = int(lines[3 + n + m].split()[1])
    apps = [l.split() for l in lines[4 + n + m:4 + n + m + k]]
    return labels, queries, apps


def expand_rle(lines, end):
    arr = bytearray(end)
    pts = [(int(a, 16), int(b)) for a, b in (l.split() for l in lines)]
    for i, (s, v) in enumerate(pts):
        e = pts[i + 1][0] if i + 1 < len(pts) else end
        arr[s:e] = bytes([v]) * (e - s)
    return arr


def ranges(cps):
    out = []
    for c in sorted(cps):
        if out and out[-1][1] == c - 1:
            out[-1][1] = c
        else:
            out.append([c, c])
    return ["%04X" % a if a == b else "%04X-%04X" % (a, b) for a, b in out]


# ---------------------------------------------------------------- probe

PROBE_SECTIONS = [("type", 0x110000), ("alnum", 0x110000), ("han", 0x110000),
                  ("lower_c", 0x10000), ("upper_c", 0x10000), ("title_c", 0x10000)]
CASE_SECTIONS = ["tolower_c", "tolower_en", "tolower_tr", "tolower_lt"]


def compare_probe(dev_path, rust_path):
    d = load_sections(dev_path)
    r = load_sections(rust_path)
    out = {}
    dt = expand_rle(d["type"], 0x110000)
    rt = expand_rle(r["type"], 0x110000)
    new = {i for i in range(0x110000) if dt[i] == 0 and rt[i] != 0}
    type_changed = {i for i in range(0x110000) if dt[i] != 0 and dt[i] != rt[i]}
    sets = {"new": new, "type_changed": type_changed, "script": set(), "case": set()}
    for sec, end in PROBE_SECTIONS:
        a = expand_rle(d[sec], end)
        b = expand_rle(r[sec], end)
        diff = [i for i in range(end) if a[i] != b[i]]
        on_assigned = [i for i in diff if dt[i] != 0]
        entry = {"compared": end, "mismatches": len(diff),
                 "unassigned_on_device": len(diff) - len(on_assigned),
                 "assigned_on_device": len(on_assigned)}
        if sec == "type":
            entry["assigned_on_device_detail"] = [
                {"cp": "%04X" % i, "device": a[i], "rust": b[i]} for i in on_assigned]
        elif sec == "han":
            entry["assigned_on_device_ranges"] = ranges(on_assigned)
            entry["unassigned_on_device_ranges"] = ranges(set(diff) - set(on_assigned))
            sets["script"] = set(diff)
        elif on_assigned:
            entry["assigned_on_device_detail"] = ["%04X" % i for i in on_assigned]
        out[sec] = entry
    out["type"]["new_code_points_ranges"] = len(ranges(new))
    for sec in CASE_SECTIONS:
        a = dict(l.split() for l in d[sec])
        b = dict(l.split() for l in r[sec])
        diff = sorted(int(k, 16) for k in set(a) | set(b) if a.get(k) != b.get(k))
        on_assigned = [c for c in diff if dt[c] != 0]
        sets["case"].update(diff)
        out[sec] = {"compared": 0x10000 if sec == "tolower_c" else 0x110000,
                    "mismatches": len(diff), "assigned_on_device": len(on_assigned),
                    "unassigned_on_device": len(diff) - len(on_assigned),
                    "assigned_on_device_detail": ["%04X" % c for c in on_assigned]}
    da = expand_rle(d["han"], 0x110000)
    ra = expand_rle(r["han"], 0x110000)
    sets["han_any"] = {i for i in range(0x110000) if da[i] or ra[i]}
    return out, sets


# ------------------------------------------------------------- comparación

def implicit_han(c):
    """Clave del peso implícito de un ideograma en la raíz de ICU4X."""
    if 0x4E00 <= c <= 0x9FFF or 0xF900 <= c <= 0xFAFF:
        return (0, c)
    if 0x3400 <= c <= 0x4DBF:
        return (1, c)
    return (2, c)


def classify_strings(strings, sets):
    """Categoría de datos que explica una diferencia en esas cadenas, o None."""
    cps = set()
    for u in strings:
        cps.update(code_points(u))
    if cps & (sets["new"] | sets["type_changed"] | sets["case"]):
        return "unicode_version"
    if cps & sets["script"]:
        return "script_table"
    return None


def compare_locale(dev, rust, corpus, sets):
    labels, queries, apps = corpus
    app_label = [labels[int(a[0])] for a in apps]
    res = {}
    examples = {}

    def record(fn, compared, mism, cats, unexplained):
        res[fn] = {"compared": compared, "mismatches": mism, "explained": cats,
                   "unexplained": len(unexplained)}
        if unexplained:
            examples[fn] = unexplained[:20]

    # lower: etiquetas y después consultas.
    texts = labels + queries
    cats, unex, mism = {}, [], 0
    for i, (a, b) in enumerate(zip(dev["lower"], rust["lower"])):
        if a != b:
            mism += 1
            c = classify_strings([texts[i]], sets)
            if c:
                cats[c] = cats.get(c, 0) + 1
            else:
                unex.append({"index": i, "device": a, "rust": b})
    record("toLowerCase", len(texts), mism, cats, unex)

    for sec, fn in (("breaks", "getListOfBreakpoints"),
                    ("breaks_space", "getListOfBreakpoints(space)")):
        cats, unex, mism = {}, [], 0
        for i, (a, b) in enumerate(zip(dev[sec], rust[sec])):
            if a != b:
                mism += 1
                c = classify_strings([labels[i]], sets)
                if c:
                    cats[c] = cats.get(c, 0) + 1
                else:
                    unex.append({"label": i, "device": a, "rust": b})
        record(fn, len(labels), mism, cats, unex)

    for sec, fn in (("matches", "matches"), ("matches_space", "matches(space)")):
        cats, unex, mism = {}, [], 0
        for qi, (a, b) in enumerate(zip(dev[sec], rust[sec])):
            if a == b:
                continue
            for li, (x, y) in enumerate(zip(a, b)):
                if x != y:
                    mism += 1
                    c = classify_strings([queries[qi], labels[li]], sets)
                    if c:
                        cats[c] = cats.get(c, 0) + 1
                    else:
                        unex.append({"query": qi, "label": li, "device": x, "rust": y})
        record(fn, len(queries) * len(labels), mism, cats, unex)

    han_pairs = {}

    def cmp_class(ua, ub, rust_sign=None):
        c = classify_strings([ua, ub], {**sets, "script": set()})
        if c:
            return c
        # Orden Han: el primer punto de código distinto es Han en las dos
        # cadenas, y Rust los ordena por el peso implícito de ICU4X (bloque
        # URO/compatibilidad, después extensión A, después el resto; dentro de
        # cada uno, por punto de código).
        a, b = code_points(ua), code_points(ub)
        k = 0
        while k < len(a) and k < len(b) and a[k] == b[k]:
            k += 1
        if k < len(a) and k < len(b) and a[k] in sets["han_any"] and b[k] in sets["han_any"]:
            expected = "<" if implicit_han(a[k]) < implicit_han(b[k]) else ">"
            if rust_sign is None or rust_sign == expected:
                key = "%04X %04X" % tuple(sorted((a[k], b[k])))
                han_pairs[key] = han_pairs.get(key, 0) + 1
                return "han_order"
        return None

    def has_han_or_new(u):
        cps = set(code_points(u))
        return bool(cps & (sets["han_any"] | sets["new"] | sets["type_changed"]))

    cats, unex, mism = {}, [], 0
    n = len(labels)
    for i, (a, b) in enumerate(zip(dev["label_cmp"], rust["label_cmp"])):
        if a == b:
            continue
        for k, (x, y) in enumerate(zip(a, b)):
            if x != y:
                mism += 1
                j = i + 1 + k
                c = cmp_class(labels[i], labels[j], y)
                if c:
                    cats[c] = cats.get(c, 0) + 1
                else:
                    unex.append({"a": i, "b": j, "device": x, "rust": y})
    record("LabelComparator", n * (n - 1) // 2, mism, cats, unex)

    cats, unex, mism = {}, [], 0
    na = len(apps)
    for i, (a, b) in enumerate(zip(dev["app_cmp"], rust["app_cmp"])):
        if a == b:
            continue
        for k, (x, y) in enumerate(zip(a, b)):
            if x != y:
                mism += 1
                j = k if k < i else k + 1
                c = cmp_class(app_label[i], app_label[j], y)
                if c:
                    cats[c] = cats.get(c, 0) + 1
                else:
                    unex.append({"a": i, "b": j, "device": x, "rust": y})
    record("AppInfoComparator", na * (na - 1), mism, cats, unex)

    # Orden completo: posiciones distintas y, sin las apps con caracteres
    # nuevos o Han, el orden relativo debe ser idéntico.
    ds = [int(x) for x in dev["sorted"][0].split(",")]
    rs = [int(x) for x in rust["sorted"][0].split(",")]
    moved = sum(1 for x, y in zip(ds, rs) if x != y)
    keep = {i for i in range(na) if not has_han_or_new(app_label[i])}
    dsk = [i for i in ds if i in keep]
    rsk = [i for i in rs if i in keep]
    res["sort(List.sort)"] = {
        "compared": na, "mismatches": moved,
        "apps_without_new_or_han_chars": len(keep),
        "relative_order_of_those_identical": dsk == rsk,
        "unexplained": 0 if dsk == rsk else sum(1 for x, y in zip(dsk, rsk) if x != y)}

    def search_cmp(rust_sec, fn):
        cats, unex, mism = {}, [], 0
        for qi, (a, b) in enumerate(zip(dev["search"], rust[rust_sec])):
            if a == b:
                continue
            mism += 1
            ids = {int(x) for x in (a + "," + b).split(",") if x}
            c = classify_strings([queries[qi]] + [app_label[i] for i in ids], sets)
            if c is None and rust_sec == "search" and dev["search"][qi] == rust.get(
                    "search_devorder", [None] * len(queries))[qi]:
                c = "sort_order"
            if c:
                cats[c] = cats.get(c, 0) + 1
            else:
                unex.append({"query": qi, "device": a, "rust": b})
        record(fn, len(queries), mism, cats, unex)

    search_cmp("search", "getTitleMatchResult")
    if "search_devorder" in rust:
        search_cmp("search_devorder", "getTitleMatchResult(device order)")
    if han_pairs:
        examples["han_order_first_differing_code_points"] = dict(
            sorted(han_pairs.items(), key=lambda kv: -kv[1]))
    return res, examples


def new_strings(corpus, sets):
    """Cadenas del corpus con puntos de código nuevos o cambiados en ICU4X."""
    labels, queries, _ = corpus
    changed = sets["new"] | sets["type_changed"] | sets["case"]
    out = []
    for kind, strings in (("label", labels), ("query", queries)):
        for i, u in enumerate(strings):
            cps = [c for c in code_points(u) if c in changed]
            if cps:
                out.append({"kind": kind, "index": i, "code_points": ["%04X" % c for c in cps]})
    return out


# ------------------------------------------------------------------- main

def sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        h.update(f.read())
    return h.hexdigest()


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--serial", default="emulator-5570")
    ap.add_argument("--locales", default=",".join(LOCALES))
    ap.add_argument("--work", default=os.path.join(HERE, "build", "work"))
    ap.add_argument("--skip-device", action="store_true",
                    help="reutiliza las salidas del dispositivo ya presentes en --work")
    args = ap.parse_args()
    locales = args.locales.split(",")
    work = args.work
    os.makedirs(os.path.join(work, "dev"), exist_ok=True)
    os.makedirs(os.path.join(work, "rust"), exist_ok=True)
    corpus_path = os.path.join(work, "corpus.txt")
    t0 = time.time()

    log("== corpus")
    sh([sys.executable, "-I", os.path.join(HERE, "gen_corpus.py"), corpus_path])

    dev = Device(args.serial)
    info_dev = {}
    if not args.skip_device:
        log("== dex")
        sh(["bash", os.path.join(HERE, "build.sh")], stdout=subprocess.DEVNULL)
        dev.cmd("push", os.path.join(HERE, "build", "l3oracle.dex"),
                DEV_DIR + "/l3oracle.dex", stdout=subprocess.DEVNULL)
        dev.cmd("push", corpus_path, DEV_DIR + "/l3corpus.txt", stdout=subprocess.DEVNULL)
        out, _ = dev.oracle("info", *locales)
        open(os.path.join(work, "dev", "info.txt"), "w").write(out)
        out, _ = dev.oracle("normalization")
        open(os.path.join(work, "dev", "normalization.txt"), "w").write(out)
        log("== probe (dispositivo)")
        dev.oracle("probe", DEV_DIR + "/l3probe.txt")
        dev.cmd("pull", DEV_DIR + "/l3probe.txt", os.path.join(work, "dev", "probe.txt"),
                stdout=subprocess.DEVNULL)
        for loc in locales:
            log("== run %s (dispositivo)" % loc)
            remote = "%s/l3out_%s.txt" % (DEV_DIR, loc)
            _, err = dev.oracle("run", DEV_DIR + "/l3corpus.txt", loc, remote)
            open(os.path.join(work, "dev", "time_%s.txt" % loc), "w").write(err)
            dev.cmd("pull", remote, os.path.join(work, "dev", "out_%s.txt" % loc),
                    stdout=subprocess.DEVNULL)
            dev.cmd("shell", "rm", "-f", remote)
        dev.cmd("shell", "rm", "-f", DEV_DIR + "/l3probe.txt")
        sdk, _ = dev.shell_out("getprop", "ro.build.version.sdk")
        rel, _ = dev.shell_out("getprop", "ro.build.version.release")
        open(os.path.join(work, "dev", "build.txt"), "w").write(
            "sdk %s\nrelease %s\n" % (sdk.strip(), rel.strip()))
    for line in open(os.path.join(work, "dev", "info.txt")):
        k, _, v = line.strip().partition(" ")
        if k == "collator":
            info_dev.setdefault("collators", {})[v.split()[0]] = v.split(" ", 1)[1]
        else:
            info_dev[k] = v
    for line in open(os.path.join(work, "dev", "build.txt")):
        k, _, v = line.strip().partition(" ")
        info_dev[k] = v

    log("== Rust")
    sh(["cargo", "build", "--release", "-q", "-p", "unbound-app-launcher", "--example",
        "l3_oracle"], cwd=RUST)
    exe = os.path.join(RUST, "target", "release", "examples", "l3_oracle")
    info_rust = subprocess.run([exe, "info"], check=True, capture_output=True,
                               text=True).stdout.strip().split("\n")
    sh([exe, "probe", os.path.join(work, "rust", "probe.txt")])
    rust_times = {}
    for loc in locales:
        r = subprocess.run([exe, "run", corpus_path, loc,
                            os.path.join(work, "rust", "out_%s.txt" % loc),
                            os.path.join(work, "dev", "out_%s.txt" % loc)],
                           check=True, capture_output=True, text=True)
        rust_times[loc] = r.stderr.strip().split("\n")

    # Idiomas que normalizan: el dispositivo frente a Sorter::normalizes().
    rows = [l.split() for l in open(os.path.join(work, "dev", "normalization.txt"))
            if l.startswith("decomposition")]
    langs = sorted({r[1] for r in rows})
    r = subprocess.run([exe, "normalization", *langs], check=True, capture_output=True,
                       text=True)
    rust_norm = {l.split()[1]: l.split()[2] for l in r.stdout.split("\n") if l}
    norm_mism = [r_[1] for r_ in rows if rust_norm.get(r_[1]) != r_[2]]

    log("== comparación")
    probe, sets = compare_probe(os.path.join(work, "dev", "probe.txt"),
                                os.path.join(work, "rust", "probe.txt"))
    corpus = read_corpus(corpus_path)
    per_locale = {}
    examples = {}
    for loc in locales:
        d = load_sections(os.path.join(work, "dev", "out_%s.txt" % loc))
        r_ = load_sections(os.path.join(work, "rust", "out_%s.txt" % loc))
        per_locale[loc], ex = compare_locale(d, r_, corpus, sets)
        if ex:
            examples[loc] = ex

    dev_times = {}
    for loc in locales:
        p = os.path.join(work, "dev", "time_%s.txt" % loc)
        if os.path.exists(p):
            dev_times[loc] = [l for l in open(p).read().split("\n") if l.startswith("time")]

    summary = {
        "corpus": {"generator": "gen_corpus.py", "sha256": sha256(corpus_path),
                   "labels": len(corpus[0]), "queries": len(corpus[1]),
                   "apps": len(corpus[2])},
        "device": info_dev,
        "rust": info_rust,
        "normalization_by_locale": {"compared": len(rows), "mismatches": len(norm_mism),
                                    "detail": norm_mism},
        "probe": probe,
        "locales": per_locale,
        "examples": examples,
        "strings_with_new_or_changed_code_points": new_strings(corpus, sets),
        "categories": {
            "unicode_version": "la cadena contiene un punto de código sin asignar en el "
                               "ICU del dispositivo o con otra categoría/caso en ICU4X",
            "script_table": "Character.UnicodeScript de Android (tabla propia de libcore) "
                            "no da HAN a ideogramas que ICU4X sí marca como Han",
            "han_order": "orden de los ideogramas Han: ICU de Android usa la raíz "
                         "'unihan' (radical-trazo) y los datos compilados de ICU4X la "
                         "raíz 'implicithan' (orden de punto de código por bloques); en "
                         "zh/ja además cambian los datos de pinyin/JIS de CLDR",
            "sort_order": "la búsqueda difiere solo porque el orden de la lista difiere; "
                          "sobre el orden del dispositivo coincide",
        },
        "notes": [
            "AOSP modifica external/icu/icu4c/source/data/coll/ja.txt: [reorder Kana Hani] "
            "en lugar de [reorder Latn Kana Hani] (CLDR); el port lo reproduce en "
            "rust/apps/launcher/src/l3/android_ja.rs. El resto de coll/*.txt es igual a ICU 75.1.",
            "examples: casos sin explicar por función (como mucho 20) y, en "
            "han_order_first_differing_code_points, los pares de ideogramas que deciden "
            "cada diferencia de orden Han.",
        ],
        "timings_ms": {"device": dev_times, "rust": rust_times},
        "elapsed_s": round(time.time() - t0, 1),
    }
    os.makedirs(os.path.join(HERE, "results"), exist_ok=True)
    with open(os.path.join(HERE, "results", "summary.json"), "w", encoding="utf-8") as f:
        json.dump(summary, f, ensure_ascii=False, indent=1, sort_keys=False)
        f.write("\n")

    # Tabla.
    fns = list(next(iter(per_locale.values())).keys())
    log("%-36s" % "función" + "".join("%14s" % l for l in locales))
    for fn in fns:
        row = []
        for loc in locales:
            e = per_locale[loc][fn]
            row.append("%d/%d" % (e["mismatches"], e["unexplained"]))
        log("%-36s" % fn + "".join("%14s" % c for c in row))
    log("(celda: diferencias/sin explicar; detalle en results/summary.json)")
    total_unex = sum(e["unexplained"] for l in per_locale.values() for e in l.values())
    total_unex += len(norm_mism)
    log("probe: " + ", ".join("%s %d (%d en asignados)" % (k, v["mismatches"],
                                                          v["assigned_on_device"])
                              for k, v in probe.items()))
    log("sin explicar: %d" % total_unex)
    return 1 if total_unex else 0


if __name__ == "__main__":
    sys.exit(main())
