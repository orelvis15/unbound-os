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


# Clase de vista → papel que anuncia TalkBack. Compose publica la misma clase
# para Role.Button/RadioButton/Switch; los contenedores son vistas genéricas.
ROLES = {
    "android.widget.Button": "button",
    "android.widget.RadioButton": "radio",
    "android.widget.Switch": "switch",
    "android.widget.CheckBox": "checkbox",
    "android.widget.TextView": "text",
    "android.widget.EditText": "edit",
}


def role(cls: str | None) -> str:
    return ROLES.get(cls or "", "group")


CONTROL_ROLES = {"button", "radio", "switch", "checkbox", "edit"}


def effective_role(nodes: list[dict], i: int) -> str:
    """Papel que anuncia TalkBack al leer el nodo combinado.

    Compose (SemanticsNode.emitFakeNodes) pone el papel de un nodo que combina
    descendientes, como Button o una fila selectable, en un hijo «falso» sin
    texto; el nodo combinado publica android.view.View. TalkBack lo anuncia
    igual que un android.widget.Button con su texto.
    """
    own = role(nodes[i].get("class"))
    if own != "group":
        return own
    depth = nodes[i]["depth"]
    for m in nodes[i + 1 :]:
        if m["depth"] <= depth:
            break
        if m["depth"] == depth + 1 and not m.get("text") and role(m.get("class")) in CONTROL_ROLES:
            return role(m.get("class"))
    return own


def tagged(nodes: list[dict], density: float) -> dict[str, dict]:
    """Nodos con etiqueta de prueba, con lo que percibe una persona y su caja en dp.

    Solo los visibles: Compose no publica los nodos que quedan fuera de la
    ventana (getAllUncoveredSemanticsNodesToIntObjectMap) y las vistas sí, con
    isVisibleToUser() = false; TalkBack recorre los visibles y llega al resto
    desplazando el contenedor.
    """
    out = {}
    for res, i in by_res(nodes).items():
        if ":" in res:
            continue
        n = nodes[i]
        if not n.get("visible", True):
            continue
        l, t, r, b = n["bounds"]
        out[res] = {
            "text": merged_text(nodes, i),
            "desc": n.get("desc"),
            "enabled": n["enabled"],
            "heading": n["heading"],
            "live": n["live"],
            "actionClick": n["actionClick"],
            "actionLongClick": n.get("actionLongClick", False),
            "longClickLabel": n.get("longClickLabel"),
            "role": effective_role(nodes, i),
            "checkable": n.get("checkable", False),
            "checked": n.get("checked", False),
            "coll": n.get("coll"),
            "item": n.get("item"),
            "scrollForward": n.get("scrollForward", False),
            "scrollBackward": n.get("scrollBackward", False),
            "box_dp": [round(l / density, 1), round(t / density, 1), round((r - l) / density, 1), round((b - t) / density, 1)],
        }
        if n.get("editable"):
            out[res].update({k: n.get(k) for k in EDIT_KEYS + EDIT_INFO_KEYS})
            # Lo que anuncia TalkBack: el texto escrito, o si no hay, la pista o
            # el texto de los hijos (el placeholder de Compose).
            if n.get("showingHint") or not n.get("text"):
                own = n.get("hint") if n.get("showingHint") else None
                out[res]["text"] = own or merged_text(nodes, i) or n.get("hint")
    return out


# Solo en campos de texto: lo que lee TalkBack de un campo editable. La pista
# no se compara por sí sola: Compose deja el placeholder en un nodo hijo y una
# vista lo publica como hintText; TalkBack anuncia lo mismo, que es lo que
# compara "text" (texto propio, o pista o hijos si el campo está vacío).
EDIT_KEYS = ("editable", "multiLine", "inputType", "maxTextLength", "sel", "focused",
             "stateDesc", "setText", "setSelection", "imeEnter")
EDIT_INFO_KEYS = ("hint", "showingHint")

BEHAVIOUR_KEYS = ("text", "desc", "enabled", "heading", "live", "actionClick", "actionLongClick", "longClickLabel", "role", "checkable", "checked", "coll",
                  "item", "scrollForward", "scrollBackward")


def compare(a: dict[str, dict], b: dict[str, dict], tolerance_dp: float = 2.0) -> tuple[list[str], list[str]]:
    """Diferencias de comportamiento (fallos) y de geometría (medidas)."""
    behaviour, geometry = [], []
    for tag in sorted(set(a) | set(b)):
        if tag not in a or tag not in b:
            behaviour.append(f"{tag}: solo en {'A' if tag in a else 'B'}")
            continue
        keys = BEHAVIOUR_KEYS + (EDIT_KEYS if a[tag].get("editable") or b[tag].get("editable") else ())
        for k in keys:
            if a[tag].get(k) != b[tag].get(k):
                behaviour.append(f"{tag}.{k}: A={a[tag].get(k)!r} B={b[tag].get(k)!r}")
        da = [abs(x - y) for x, y in zip(a[tag]["box_dp"], b[tag]["box_dp"])]
        if max(da) > tolerance_dp:
            geometry.append(f"{tag}: A={a[tag]['box_dp']} B={b[tag]['box_dp']} (dp: x, y, ancho, alto)")
    return behaviour, geometry
