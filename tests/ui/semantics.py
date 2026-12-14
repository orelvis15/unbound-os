"""Normaliza el árbol de accesibilidad para comparar variantes."""

from __future__ import annotations


def by_res(nodes: list[dict]) -> dict[str, int]:
    return {n["res"]: i for i, n in enumerate(nodes) if n.get("res")}


def merged_text(nodes: list[dict], i: int) -> str | None:
    """Texto del nodo o, si no tiene, el de sus descendientes (como TalkBack)."""
    n = nodes[i]
    if n.get("text"):
        return n["text"]
    texts = []
    for m in nodes[i + 1 :]:
        if m["depth"] <= n["depth"]:
            break
        if m.get("text"):
            texts.append(m["text"])
    return " ".join(texts) if texts else None


def tagged(nodes: list[dict], density: float) -> dict[str, dict]:
    """Nodos con etiqueta de prueba, con lo que percibe una persona y su caja en dp."""
    out = {}
    for res, i in by_res(nodes).items():
        if ":" in res:
            continue
        n = nodes[i]
        l, t, r, b = n["bounds"]
        out[res] = {
            "text": merged_text(nodes, i),
            "desc": n.get("desc"),
            "enabled": n["enabled"],
            "heading": n["heading"],
            "live": n["live"],
            "actionClick": n["actionClick"],
            "box_dp": [round(l / density, 1), round(t / density, 1), round((r - l) / density, 1), round((b - t) / density, 1)],
        }
    return out


BEHAVIOUR_KEYS = ("text", "desc", "enabled", "heading", "live", "actionClick")


def compare(a: dict[str, dict], b: dict[str, dict], tolerance_dp: float = 2.0) -> tuple[list[str], list[str]]:
    """Diferencias de comportamiento (fallos) y de geometría (medidas)."""
    behaviour, geometry = [], []
    for tag in sorted(set(a) | set(b)):
        if tag not in a or tag not in b:
            behaviour.append(f"{tag}: solo en {'A' if tag in a else 'B'}")
            continue
        for k in BEHAVIOUR_KEYS:
            if a[tag][k] != b[tag][k]:
                behaviour.append(f"{tag}.{k}: A={a[tag][k]!r} B={b[tag][k]!r}")
        da = [abs(x - y) for x, y in zip(a[tag]["box_dp"], b[tag]["box_dp"])]
        if max(da) > tolerance_dp:
            geometry.append(f"{tag}: A={a[tag]['box_dp']} B={b[tag]['box_dp']} (dp: x, y, ancho, alto)")
    return behaviour, geometry
