"""DSL para escribir los casos de paridad a mano (ver handwritten.py).

Cada función devuelve el JSON de un nodo o de un modificador tal como lo leen
el oráculo (Oracle.kt) y la prueba de Rust (tests/common/fixture.rs). Los dp
se escriben como números; None/ausente es Dp.Unspecified.
"""
import json, itertools

INF = "inf"

def node(kind, children=None, mods=None, **kw):
    n = {"kind": kind}
    n.update({k: v for k, v in kw.items() if v is not None})
    if mods: n["modifiers"] = mods
    if children: n["children"] = children
    return n

def leaf(w, h, *mods, fb=None, lb=None, intr=None):
    n = {"kind": "leaf", "width": w, "height": h}
    if fb is not None: n["firstBaseline"] = fb
    if lb is not None: n["lastBaseline"] = lb
    if intr is not None: n["intrinsics"] = intr
    if mods: n["modifiers"] = list(mods)
    return n

def box(*children, mods=(), align=None, prop=None):
    return node("box", list(children), list(mods), contentAlignment=align, propagateMinConstraints=prop)

def row(*children, mods=(), arr=None, va=None):
    return node("row", list(children), list(mods), arrangement=arr, verticalAlignment=va)

def col(*children, mods=(), arr=None, ha=None):
    return node("column", list(children), list(mods), arrangement=arr, horizontalAlignment=ha)

def dbuttons(*children, mods=(), main=8, cross=12):
    """Fila de botones de AlertDialog (AlertDialogFlowRow de material3 1.4.0)."""
    return node("dialogButtons", list(children), list(mods), mainAxisSpacing=main, crossAxisSpacing=cross)

def spacer(*mods):
    return node("spacer", None, list(mods))

def pad(start=0, top=0, end=0, bottom=0):
    return {"type": "padding", "start": start, "top": top, "end": end, "bottom": bottom}
def padall(a): return pad(a, a, a, a)
def apad(left=0, top=0, right=0, bottom=0):
    return {"type": "absolutePadding", "left": left, "top": top, "right": right, "bottom": bottom}
def sizein(minw=None, maxw=None, minh=None, maxh=None, enforce=True):
    m = {"type": "size", "enforceIncoming": enforce}
    for k, v in (("minWidth", minw), ("maxWidth", maxw), ("minHeight", minh), ("maxHeight", maxh)):
        if v is not None: m[k] = v
    return m
def size(w, h=None): h = w if h is None else h; return sizein(w, w, h, h)
def width(w): return sizein(w, w, None, None)
def height(h): return sizein(None, None, h, h)
def req(w, h=None): h = w if h is None else h; return sizein(w, w, h, h, enforce=False)
def reqw(w): return sizein(w, w, None, None, enforce=False)
def reqh(h): return sizein(None, None, h, h, enforce=False)
def fmw(f=1): return {"type": "fillMaxWidth", "fraction": f}
def fmh(f=1): return {"type": "fillMaxHeight", "fraction": f}
def fms(f=1): return {"type": "fillMaxSize", "fraction": f}
def wcw(a="CenterHorizontally", unb=False): return {"type": "wrapContentWidth", "align": a, "unbounded": unb}
def wch(a="CenterVertically", unb=False): return {"type": "wrapContentHeight", "align": a, "unbounded": unb}
def wcs(a="Center", unb=False): return {"type": "wrapContentSize", "align": a, "unbounded": unb}
def dms(w=None, h=None):
    m = {"type": "defaultMinSize"}
    if w is not None: m["minWidth"] = w
    if h is not None: m["minHeight"] = h
    return m
def off(x=0, y=0): return {"type": "offset", "x": x, "y": y}
def aoff(x=0, y=0): return {"type": "absoluteOffset", "x": x, "y": y}
def ar(r, hfirst=False): return {"type": "aspectRatio", "ratio": r, "matchHeightConstraintsFirst": hfirst}
def iw(s, enforce=True): return {"type": "intrinsicWidth", "size": s, "enforceIncoming": enforce}
def ih(s, enforce=True): return {"type": "intrinsicHeight", "size": s, "enforceIncoming": enforce}
def vs(): return {"type": "verticalScroll"}
def hs(): return {"type": "horizontalScroll"}
def wt(w, fill=True): return {"type": "weight", "weight": w, "fill": fill}
def alb(a): return {"type": "align", "box": a}
def alv(v): return {"type": "align", "vertical": v}
def alh(h): return {"type": "align", "horizontal": h}
def mps(): return {"type": "matchParentSize"}
def abb(): return {"type": "alignByBaseline"}
def aby(line="First"): return {"type": "alignBy", "line": line}

def bias(*b): return {"bias": list(b) if len(b) > 1 else b[0]}
def absbias(*b): return {"absoluteBias": list(b) if len(b) > 1 else b[0]}
def spaced(dp, h=None, v=None):
    a = {"spacedBy": dp}
    if h is not None: a["horizontal"] = h
    if v is not None: a["vertical"] = v
    return a
def aspaced(dp, h=None, v=None):
    a = {"absoluteSpacedBy": dp}
    if h is not None: a["horizontal"] = h
    if v is not None: a["vertical"] = v
    return a

def _keys(n, counter):
    counter[0] += 1
    out = {"key": counter[0]}
    out.update(n)
    if "children" in n:
        out["children"] = [_keys(c, counter) for c in n["children"]]
    return out

class Corpus:
    def __init__(self):
        self.cases = []
        self.names = set()
    def add(self, name, root, density=1, dir="Ltr", c=(0, 400, 0, 400), fs=1):
        assert name not in self.names, name
        self.names.add(name)
        self.cases.append({"name": name, "density": density, "fontScale": fs,
                           "layoutDirection": dir, "constraints": list(c),
                           "root": _keys(root, [0])})
    def write(self, path):
        with open(path, "w") as f:
            f.write('{"fixtures": [\n')
            for i, c in enumerate(self.cases):
                f.write(json.dumps(c, separators=(",", ":")))
                f.write(",\n" if i + 1 < len(self.cases) else "\n")
            f.write("]}\n")
        return len(self.cases)

DENSITIES = [1.0, 1.5, 2.0, 2.625, 2.75, 3.0, 3.5]
DIRS = ["Ltr", "Rtl"]
