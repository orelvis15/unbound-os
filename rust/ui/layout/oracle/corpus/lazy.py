"""Secuencias de paridad de las listas perezosas (LazyColumn).

Uso: python3 lazy.py <dir de fixtures> [semilla] [secuencias aleatorias]

Escribe lazy_00_handwritten.json (casos escritos a mano, uno por
comportamiento) y lazy_random_NN.json (secuencias aleatorias deterministas,
50 por archivo, con un PRNG propio para que la misma semilla dé siempre los
mismos archivos).

Formato de una secuencia (lo leen LazyOracle.kt y tests/lazy_golden.rs):

  {"name": ..., "density": 2.625, "layoutDirection": "Ltr" | "Rtl",
   "constraints": [minW, maxW, minH, maxH],     # px, "inf" = infinito
   "padding": [start, top, end, bottom],         # dp
   "spacing": dp | null,                         # null = Arrangement.Top
   "align": "Start" | "CenterHorizontally" | "End" | "Left" | "Right" | {"bias": b},
   "keys": true | false,                         # false = claves por defecto (índice)
   "beyondBounds": n,                            # beyondBoundsItemCount
   "initial": [index, offset],                   # LazyListState(index, offset)
   "items": [[key, width, height], ...],         # px; width -1 = todo el ancho
   "steps": [paso, ...]}

Pasos: {"op": "scrollBy", "delta": f}, {"op": "scrollToItem", "index": i,
"offset": o}, {"op": "requestScrollToItem", ...}, {"op": "items", "items":
[...]}, {"op": "constraints", "constraints": [...]} y {"op":
"a11yScrollToIndex", "index": i}.
"""
import json, os, sys

OUT = sys.argv[1]
SEED = int(sys.argv[2]) if len(sys.argv) > 2 else 0x5EED1A71
RANDOM = int(sys.argv[3]) if len(sys.argv) > 3 else 400
PER_FILE = 50
INF = "inf"
MASK = (1 << 64) - 1


class Rng:
    """SplitMix64, el mismo que examples/gen_random_fixtures.rs."""

    def __init__(self, seed):
        self.s = seed & MASK

    def next(self):
        self.s = (self.s + 0x9E3779B97F4A7C15) & MASK
        z = self.s
        z = ((z ^ (z >> 30)) * 0xBF58476D1CE4E5B9) & MASK
        z = ((z ^ (z >> 27)) * 0x94D049BB133111EB) & MASK
        return z ^ (z >> 31)

    def below(self, n):
        return self.next() % n

    def range(self, lo, hi):
        return lo + self.below(hi - lo + 1)

    def chance(self, percent):
        return self.below(100) < percent

    def pick(self, items):
        return items[self.below(len(items))]

    def frac(self, lo, hi, hundredths=True):
        """Número con hasta dos decimales en [lo, hi]."""
        v = self.range(lo * 100, hi * 100)
        return v / 100 if hundredths else v // 100


# --- DSL --------------------------------------------------------------------------

def case(name, items, steps=(), density=1, dir="Ltr", c=(0, 300, 0, 400), pad=(0, 0, 0, 0),
         spacing=None, align="Start", keys=True, bb=0, initial=(0, 0)):
    return {"name": name, "density": density, "layoutDirection": dir, "constraints": list(c),
            "padding": list(pad), "spacing": spacing, "align": align, "keys": keys,
            "beyondBounds": bb, "initial": list(initial), "items": [list(i) for i in items],
            "steps": list(steps)}

def scroll(d): return {"op": "scrollBy", "delta": d}
def to(i, o=0): return {"op": "scrollToItem", "index": i, "offset": o}
def req(i, o=0): return {"op": "requestScrollToItem", "index": i, "offset": o}
def data(items): return {"op": "items", "items": [list(i) for i in items]}
def cons(c): return {"op": "constraints", "constraints": list(c)}
def a11y(i): return {"op": "a11yScrollToIndex", "index": i}

def fixed(n, h=50, w=-1, first_key=1):
    return [(first_key + i, w, h) for i in range(n)]

def varying(n, first_key=1, seed=7):
    r = Rng(seed)
    return [(first_key + i, r.range(20, 290), r.range(10, 140)) for i in range(n)]


def write(path, cases):
    with open(path, "w") as f:
        f.write('{"fixtures": [\n')
        for i, c in enumerate(cases):
            f.write(json.dumps(c, separators=(",", ":")))
            f.write(",\n" if i + 1 < len(cases) else "\n")
        f.write("]}\n")
    print(f"{os.path.basename(path)}: {len(cases)}")


# --- Casos a mano -----------------------------------------------------------------

H = []
SCROLLS = [scroll(10), scroll(0.4), scroll(0.4), scroll(0.3), scroll(-0.6), scroll(2.5), scroll(-2.5),
           scroll(125), scroll(1000), scroll(100000), scroll(-30), scroll(-100000), scroll(-5)]
H.append(case("fixed_long", fixed(40), SCROLLS))
H.append(case("fixed_short", fixed(4), SCROLLS))
H.append(case("fixed_exact_fit", fixed(8), SCROLLS))
H.append(case("varying_long", varying(60), SCROLLS + [to(30), scroll(-77.7), to(59, 10), scroll(-1)]))
H.append(case("varying_short_spaced", varying(3), SCROLLS, spacing=8))
H.append(case("spacing_long", fixed(30), SCROLLS, spacing=12))
H.append(case("spacing_negative", fixed(30), SCROLLS + [to(10, 3), scroll(-200)], spacing=-10))
H.append(case("spacing_negative_short", fixed(3), [scroll(5), scroll(-5)], spacing=-20))
H.append(case("padding", fixed(30), SCROLLS + [to(5), to(29), to(0, 7)], pad=(10, 25, 15, 40)))
H.append(case("padding_spacing_density", varying(50), SCROLLS + [to(20, 13)],
              density=2.625, pad=(3.3, 9.5, 7.25, 11.1), spacing=4.4))
H.append(case("padding_larger_than_viewport", fixed(10), [scroll(30), scroll(-10), to(5), scroll(-400)],
              c=(0, 300, 0, 100), pad=(0, 80, 0, 70)))
H.append(case("padding_short_list", fixed(3), [scroll(30), scroll(-30)], pad=(0, 30, 0, 30)))
H.append(case("scroll_to_item", fixed(40), [to(10), to(10, 20), to(10, -20), to(39), to(100), to(39, 500),
                                            to(0, -30), req(20, 5), req(500), scroll(-60), to(3, 1000)]))
H.append(case("scroll_to_item_varying", varying(80), [to(40), to(79), to(78, 30), req(12, -15), to(200)]))
H.append(case("fraction_carry", fixed(40), [scroll(0.3)] * 6 + [scroll(-0.7)] * 4 + [scroll(1.5), scroll(-1.5)]))
H.append(case("huge_deltas", fixed(40), [scroll(1e10), scroll(-1e10), scroll(3e38), scroll(-3e38)]))
items = fixed(40)
H.append(case("insert_top_at_top", items, [data([(1000, -1, 50)] + items), scroll(-20), scroll(-100)]))
H.append(case("insert_top_at_top_nokeys", items, [data([(1000, -1, 50)] + items), scroll(-20)], keys=False))
H.append(case("insert_above_first", items, [scroll(420), data(fixed(5, 30, first_key=500) + items),
                                            data(items[:3] + items[5:]), scroll(-1000)]))
H.append(case("insert_above_first_nokeys", items, [scroll(420), data(fixed(5, 30, first_key=500) + items)],
              keys=False))
many = fixed(400)
H.append(case("move_far_to_top", many, [data([many[250]] + many[:250] + many[251:]), scroll(-10)]))
H.append(case("move_near_to_top", many, [data([many[120]] + many[:120] + many[121:]), scroll(-10)]))
H.append(case("first_moved_far", many, [data(many[1:200] + [many[0]] + many[200:]), scroll(10)]))
H.append(case("first_moved_inside_window", many, [data(many[1:100] + [many[0]] + many[100:])]))
H.append(case("insert_beyond_window", many, [scroll(1000), data(fixed(150, 20, first_key=5000) + many),
                                             scroll(-50)]))
H.append(case("insert_window_edges", many, [to(59), data(fixed(70, 20, first_key=5000) + many),
                                            to(29), data(fixed(1, 20, first_key=9000) + many)]))
H.append(case("remove_first_visible", items, [scroll(220), data(items[:4] + items[5:]), scroll(10),
                                              data(items[:4] + items[6:])]))
H.append(case("shrink_below_index", items, [to(30, 15), data(items[:10]), data(items[:2]), data([]),
                                            data(items), scroll(100)]))
H.append(case("shrink_below_index_nokeys", items, [to(30, 15), data(items[:10]), data([]), data(items)],
              keys=False))
H.append(case("empty_initial", [], [data(fixed(20)), scroll(30)], initial=(5, 10)))
H.append(case("empty_initial_beyond", [], [data(fixed(3)), scroll(-30)], initial=(50, 10)))
H.append(case("initial_position", fixed(40), [scroll(-1000)], initial=(12, 33)))
H.append(case("initial_past_end", fixed(40), [scroll(10)], initial=(80, 33)))
H.append(case("resize_items", items, [scroll(300), data([(k, w, h * 2 if k % 3 == 0 else h // 2) for k, w, h in items]),
                                      scroll(-1000), data([(k, w, 0) for k, w, h in items])]))
H.append(case("zero_height_items", fixed(50, 0), [scroll(10), scroll(-10), to(25)]))
H.append(case("tiny_items", fixed(500, 1), [scroll(123.4), to(450), scroll(-10)], c=(0, 300, 0, 600)))
H.append(case("align_center", varying(30), SCROLLS, align="CenterHorizontally"))
H.append(case("align_end_rtl", varying(30), SCROLLS, align="End", dir="Rtl", pad=(5, 0, 30, 0)))
H.append(case("align_left_rtl", varying(30), [scroll(100)], align="Left", dir="Rtl", pad=(5, 0, 30, 0)))
H.append(case("align_bias", varying(30), [scroll(100)], align={"bias": 0.3}, dir="Rtl"))
H.append(case("wrap_width", varying(30), SCROLLS, c=(0, 400, 0, 300), align="CenterHorizontally"))
H.append(case("wrap_height", fixed(3), [scroll(10), data(fixed(30)), scroll(10)], c=(0, 300, 0, 500)))
H.append(case("min_height", fixed(3), [scroll(10)], c=(0, 300, 200, 500)))
H.append(case("fixed_constraints", fixed(3, w=40), [scroll(10)], c=(300, 300, 400, 400), align="End"))
H.append(case("unbounded_width", fixed(30, w=70), [scroll(40)], c=(0, INF, 0, 300)))
H.append(case("infinite_height", fixed(10), [], c=(0, 300, 0, INF)))
H.append(case("viewport_change", varying(60), [scroll(500), cons((0, 300, 0, 150)), scroll(30),
                                               cons((0, 200, 0, 700)), scroll(-10000), cons((0, 300, 0, 3000))]))
H.append(case("a11y_scroll", fixed(40), [a11y(10), a11y(39), a11y(0)]))
H.append(case("a11y_scroll_out_of_bounds", fixed(40), [a11y(40)]))
H.append(case("beyond_bounds_1", varying(40), SCROLLS + [to(20)], bb=1))
H.append(case("beyond_bounds_3_padding", varying(40), SCROLLS + [to(20), to(39)], bb=3, pad=(0, 20, 0, 20),
              align="CenterHorizontally"))
H.append(case("beyond_bounds_short", varying(5), [scroll(10)], bb=2))
write(os.path.join(OUT, "lazy_00_handwritten.json"), H)


# --- Secuencias aleatorias --------------------------------------------------------

DENSITIES = [1.0, 1.5, 2.0, 2.625, 2.75, 3.0, 3.5, 0.75]
ALIGNS = ["Start", "CenterHorizontally", "End", "Left", "Right", {"bias": -0.5}, {"bias": 0.25}]


def random_case(r, n):
    next_key = [1]

    def new_item():
        k = next_key[0]
        next_key[0] += 1
        w = -1 if r.chance(60) else r.range(0, 400)
        style = r.below(10)
        if style == 0:
            h = 0
        elif style < 3:
            h = r.range(1, 20)
        elif style < 9:
            h = r.range(20, 150)
        else:
            h = r.range(150, 900)
        return (k, w, h)

    def new_list(count):
        if r.chance(30):
            # Todos iguales.
            h = r.range(1, 120)
            w = -1 if r.chance(70) else r.range(10, 300)
            out = []
            for _ in range(count):
                out.append((next_key[0], w, h))
                next_key[0] += 1
            return out
        return [new_item() for _ in range(count)]

    def constraints():
        w = r.range(40, 420)
        h = r.range(40, 700)
        if r.chance(25):
            return (w, w, h, h)
        if r.chance(15):
            return (0, w, r.range(0, h), h)
        return (0, w, 0, h)

    count = r.pick([0, 1, 2, 5, 10, 20, 50, 100, 200, 300]) if r.chance(85) else r.range(0, 300)
    items = new_list(count)
    initial_items = items
    density = r.pick(DENSITIES)
    direction = r.pick(["Ltr", "Rtl"])
    c = constraints()
    pad = (0, 0, 0, 0)
    if r.chance(40):
        pad = tuple(r.frac(0, 40) if r.chance(60) else 0 for _ in range(4))
    spacing = None
    if r.chance(45):
        spacing = r.frac(0, 24) if r.chance(85) else -r.frac(0, 15)
    align = r.pick(ALIGNS)
    keys = r.chance(85)
    bb = 0 if r.chance(85) else r.range(1, 3)
    initial = (0, 0)
    if r.chance(20):
        initial = (r.range(0, max(count + 5, 1)), r.range(0, 200))
    steps = []
    for _ in range(r.range(5, 25)):
        kind = r.below(100)
        if kind < 45:
            mag = r.pick([1, 5, 40, 300, 2000, 50000])
            d = r.frac(0, mag)
            if r.chance(10):
                d = int(d)
            steps.append(scroll(d if r.chance(55) else -d))
        elif kind < 55:
            steps.append(to(r.range(0, len(items) + 10), r.range(-100, 300) if r.chance(40) else 0))
        elif kind < 60:
            steps.append(req(r.range(0, len(items) + 10), r.range(-100, 300) if r.chance(40) else 0))
        elif kind < 88:
            op = r.below(8)
            items = list(items)
            if op == 0:
                at = 0 if r.chance(50) else r.range(0, len(items))
                items[at:at] = [new_item() for _ in range(r.range(1, 40 if r.chance(80) else 250))]
            elif op == 1 and items:
                a = r.range(0, len(items) - 1)
                b = min(len(items), a + r.range(1, 30 if r.chance(80) else 200))
                del items[a:b]
            elif op == 2 and items:
                src = r.range(0, len(items) - 1)
                dst = r.range(0, len(items) - 1) if r.chance(50) else 0
                it = items.pop(src)
                items.insert(dst, it)
            elif op == 3 and items:
                # Cambia tamaños conservando claves.
                for _ in range(r.range(1, 20)):
                    i = r.range(0, len(items) - 1)
                    k, w, h = items[i]
                    items[i] = (k, w if r.chance(70) else r.range(0, 400), r.range(0, 200))
            elif op == 4:
                items = new_list(r.pick([0, 1, 3, 10, 50, 200]))
            elif op == 5 and len(items) > 1:
                # Baraja una zona.
                a = r.range(0, len(items) - 1)
                b = min(len(items), a + r.range(2, 15))
                zone = items[a:b]
                for i in range(len(zone) - 1, 0, -1):
                    j = r.range(0, i)
                    zone[i], zone[j] = zone[j], zone[i]
                items[a:b] = zone
            elif op == 6 and items:
                items = items[: r.range(0, len(items) - 1)]
            else:
                items.extend(new_item() for _ in range(r.range(1, 60)))
            steps.append(data(items))
        elif kind < 94:
            steps.append(cons(constraints()))
        else:
            if items:
                steps.append(a11y(r.range(0, len(items) - 1)))
    return case(f"random_{n:04d}", initial_items, steps, density=density, dir=direction, c=c, pad=pad,
                spacing=spacing, align=align, keys=keys, bb=bb, initial=initial)


rng = Rng(SEED)
cases = [random_case(rng, n) for n in range(RANDOM)]
for f in range(0, len(cases), PER_FILE):
    write(os.path.join(OUT, f"lazy_random_{f // PER_FILE:02d}.json"), cases[f:f + PER_FILE])
