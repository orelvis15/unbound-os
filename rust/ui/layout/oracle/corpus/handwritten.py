"""Casos de paridad escritos a mano, por categoría.

Uso: python3 handwritten.py <dir de fixtures>

Escribe NN_categoría.json en el formato de tests/common/fixture.rs; las
claves se numeran en preorden. Para añadir un caso, añádelo aquí y ejecuta
../regenerate.sh, que también regenera los goldens con Compose.
"""
import sys, os
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from dsl import *

OUT = sys.argv[1]
total = 0
def save(name, corpus):
    global total
    n = corpus.write(os.path.join(OUT, name))
    total += n
    print(f"{name}: {n}")

# ---------------------------------------------------------------- básicos
c = Corpus()
c.add("box_leaf_ltr", box(leaf(10, 20, fb=15), mods=[pad(5, 7)]), c=(0, 100, 0, 100))
c.add("box_leaf_rtl", box(leaf(10, 20), mods=[pad(5, 7)]), density=2.625, dir="Rtl", c=(0, 100, 0, INF))
c.add("scroll", col(leaf(10, 300), mods=[fms(), vs()]), c=(0, 100, 0, 200))
c.add("weight_error", row(leaf(10, 300, wt(0))), c=(0, 100, 0, 200))
save("00_basics.json", c)

# ---------------------------------------------------------------- disposición
c = Corpus()
H_ARR = ["Start", "End", "Center", "SpaceEvenly", "SpaceBetween", "SpaceAround",
         "Absolute.Left", "Absolute.Center", "Absolute.Right", "Absolute.SpaceBetween",
         "Absolute.SpaceEvenly", "Absolute.SpaceAround",
         spaced(7), spaced(7.5, h="Start"), spaced(7.5, h="CenterHorizontally"), spaced(7.5, h="End"),
         spaced(3.3, h="Left"), spaced(3.3, h="Right"), spaced(4, h=bias(0.3)),
         aspaced(7), aspaced(5.5, h="End"), aspaced(5.5, h="CenterHorizontally"), aspaced(2, h="Right"),
         {"alignedHorizontal": "Start"}, {"alignedHorizontal": "End"}, {"alignedHorizontal": "CenterHorizontally"},
         {"alignedHorizontal": bias(-0.4)}, {"alignedHorizontal": absbias(0.6)},
         {"absoluteAligned": "End"}, {"absoluteAligned": "CenterHorizontally"}, {"absoluteAligned": "Left"}]
for i, a in enumerate(H_ARR):
    for d in DIRS:
        for dens in (1.0, 2.625):
            c.add(f"row_arrangement_{i}_{d}_{dens}", row(leaf(13, 10), leaf(21, 17), leaf(7, 5),
                  mods=[width(101)], arr=a), density=dens, dir=d)
    # Sin hijos, un hijo y desbordamiento.
    c.add(f"row_arrangement_{i}_single", row(leaf(13, 10), mods=[width(50)], arr=a))
    c.add(f"row_arrangement_{i}_empty", row(mods=[width(50)], arr=a))
    c.add(f"row_arrangement_{i}_overflow_Rtl", row(leaf(60, 10), leaf(70, 10), mods=[width(101)], arr=a), dir="Rtl")
V_ARR = ["Top", "Bottom", "Center", "SpaceEvenly", "SpaceBetween", "SpaceAround",
         spaced(7), spaced(7.5, v="Top"), spaced(7.5, v="CenterVertically"), spaced(7.5, v="Bottom"),
         spaced(3, v=bias(0.7)), aspaced(6.5), aspaced(6.5, v="Bottom"),
         {"alignedVertical": "Top"}, {"alignedVertical": "Bottom"}, {"alignedVertical": "CenterVertically"},
         {"alignedVertical": bias(0.25)}]
for i, a in enumerate(V_ARR):
    for d in DIRS:
        for dens in (1.0, 2.75):
            c.add(f"column_arrangement_{i}_{d}_{dens}", col(leaf(13, 10), leaf(21, 17), leaf(7, 5),
                  mods=[height(97)], arr=a), density=dens, dir=d)
    c.add(f"column_arrangement_{i}_overflow", col(leaf(10, 60), leaf(10, 70), mods=[height(101)], arr=a))
    c.add(f"column_arrangement_{i}_wrap", col(leaf(10, 6), leaf(10, 7), arr=a), c=(0, 100, 0, INF))
save("01_arrangement.json", c)

# ---------------------------------------------------------------- alineación
c = Corpus()
ALIGN2 = ["TopStart", "TopCenter", "TopEnd", "CenterStart", "Center", "CenterEnd", "BottomStart",
          "BottomCenter", "BottomEnd", "TopLeft", "TopRight", "CenterLeft", "CenterRight",
          "BottomLeft", "BottomRight", bias(0.3, -0.7), absbias(-0.5, 0.9), bias(2, 1.5)]
for i, a in enumerate(ALIGN2):
    for d in DIRS:
        c.add(f"box_content_alignment_{i}_{d}", box(leaf(13, 10), leaf(20, 7), mods=[size(51, 40)], align=a), dir=d)
        c.add(f"box_child_align_{i}_{d}", box(leaf(13, 10, alb(a)), leaf(20, 7), mods=[size(50, 41)],
              align="BottomEnd"), dir=d, density=1.5)
V_AL = ["Top", "CenterVertically", "Bottom", bias(0.5), bias(-0.25)]
for i, a in enumerate(V_AL):
    c.add(f"row_vertical_alignment_{i}", row(leaf(10, 10), leaf(10, 23), leaf(10, 4), mods=[height(31)], va=a))
    c.add(f"row_child_align_{i}", row(leaf(10, 10, alv(a)), leaf(10, 23), mods=[height(30)], va="Bottom"))
H_AL = ["Start", "CenterHorizontally", "End", "Left", "Right", bias(0.5), absbias(0.5)]
for i, a in enumerate(H_AL):
    for d in DIRS:
        c.add(f"column_horizontal_alignment_{i}_{d}", col(leaf(10, 10), leaf(23, 10), leaf(4, 10),
              mods=[width(31)], ha=a), dir=d)
        c.add(f"column_child_align_{i}_{d}", col(leaf(10, 10, alh(a)), leaf(23, 10), mods=[width(30)], ha="End"), dir=d)
# Alineación con tamaños mayores que el espacio (posiciones negativas).
c.add("box_center_overflow", box(leaf(80, 70, req(80, 70)), mods=[size(31, 20)], align="Center"))
c.add("box_bottom_end_overflow_rtl", box(leaf(80, 70, req(81, 71)), mods=[size(30, 21)], align="BottomEnd"), dir="Rtl")
save("02_alignment.json", c)

# ---------------------------------------------------------------- pesos
c = Corpus()
WEIGHTS = [[1, 1, 1], [1, 2, 3], [0.3, 0.7], [1, 1, 1, 1, 1, 1, 1], [0.1, 0.1, 0.1], [5, 0.001], [1e-6, 1], [2.5, 1.25, 3.75]]
for i, ws in enumerate(WEIGHTS):
    for total_w in (100, 101, 7, 1000, 0):
        for fill in (True, False):
            kids = [leaf(3, 10, wt(w, fill)) for w in ws]
            c.add(f"row_weights_{i}_{total_w}_{fill}", row(*kids, mods=[width(total_w)]))
    kids = [leaf(10, 3, wt(w)) for w in ws]
    c.add(f"column_weights_{i}", col(*kids, mods=[height(103)]))
    c.add(f"column_weights_{i}_d2625", col(*kids, mods=[height(103)]), density=2.625)
    c.add(f"row_weights_{i}_spaced_rtl", row(*[leaf(3, 10, wt(w)) for w in ws], leaf(11, 10), mods=[width(120)],
          arr=spaced(4.5)), dir="Rtl", density=1.5)
# Fijos que no caben: espacio restante negativo.
c.add("row_weights_negative_remaining", row(leaf(80, 10), leaf(10, 10, wt(1)), leaf(30, 10), leaf(10, 10, wt(2)), mods=[width(100)]))
c.add("row_weights_mixed_fill", row(leaf(80, 10, wt(1, False)), leaf(10, 10, wt(1)), leaf(5, 10), mods=[width(100)]))
c.add("row_weight_with_padding_and_size", row(leaf(3, 10, pad(5, 0, 7, 0), wt(1)), leaf(3, 10, width(20), wt(1)),
      leaf(3, 10, wt(1), width(20)), mods=[width(100)]))
c.add("row_weight_outer_wins", row(leaf(3, 10, wt(1), wt(3)), leaf(3, 10, wt(1)), mods=[width(100)]))
c.add("row_weight_min_constraints", row(leaf(3, 10, wt(1)), leaf(3, 10, wt(1, False)), mods=[sizein(90, 100, 0, 50)]))
# Eje principal infinito: Compose no lanza; el objetivo es el mínimo.
c.add("row_weight_infinite_width", row(leaf(30, 10, wt(1)), leaf(20, 10, wt(2)), leaf(7, 10)), c=(0, INF, 0, 100))
c.add("row_weight_infinite_width_min", row(leaf(30, 10, wt(1)), leaf(20, 10, wt(2, False))), c=(50, INF, 0, 100))
c.add("column_weight_infinite_height", col(leaf(10, 30, wt(1)), leaf(10, 20, wt(2)), leaf(10, 7)), c=(0, 100, 0, INF))
c.add("column_weight_in_scroll", col(leaf(10, 30, wt(1)), leaf(10, 20), mods=[fms(), vs()]), c=(0, 100, 0, 200))
c.add("row_weight_in_horizontal_scroll", row(leaf(30, 10, wt(1)), leaf(20, 10), mods=[hs()]), c=(0, 100, 0, 200))
c.add("row_weight_nested", row(row(leaf(5, 5, wt(1)), leaf(5, 5, wt(1)), mods=[wt(1)]), leaf(5, 5, wt(1)), mods=[width(99)]))
for dens in DENSITIES:
    c.add(f"row_weights_density_{dens}", row(leaf(3, 10, wt(1)), leaf(3, 10, wt(1)), leaf(3, 10, wt(1)), spacer(width(1.3)),
          mods=[width(100.7)], arr=spaced(0.7)), density=dens)
save("03_weight.json", c)

# ---------------------------------------------------------------- redondeo
c = Corpus()
DPS = [0.5, 1.3, 7.5, 13.7, 33.33, 0.25, 99.99, 0.1]
for dens in DENSITIES:
    for d in DPS:
        c.add(f"round_padding_{dens}_{d}", box(leaf(17, 11), mods=[pad(d, d * 2, d / 2, d + 1)]), density=dens)
        c.add(f"round_size_{dens}_{d}", box(leaf(17, 11, size(d * 3, d)), mods=[size(d * 5 + 1)], align="Center"), density=dens)
        c.add(f"round_offset_{dens}_{d}", box(leaf(17, 11, off(d, -d)), leaf(5, 5, aoff(-d, d))), density=dens, dir="Rtl")
    for f in (0.33, 0.5, 0.25, 0.9999, 0.1, 0.66):
        c.add(f"round_fraction_{dens}_{f}", col(leaf(5, 5, fmw(f)), leaf(5, 5, fms(f)), leaf(5, 5, fmh(f)),
              mods=[size(101.5, 77.7)]), density=dens)
    c.add(f"round_center_odd_{dens}", box(leaf(10, 10), mods=[size(33.3)], align="Center"), density=dens)
    c.add(f"round_space_evenly_{dens}", row(leaf(7, 7), leaf(9, 9), leaf(11, 11), mods=[width(50.5)], arr="SpaceEvenly"), density=dens)
    c.add(f"round_space_around_{dens}", col(leaf(7, 7), leaf(9, 9), leaf(11, 11), mods=[height(50.5)], arr="SpaceAround"), density=dens)
    c.add(f"round_bias_{dens}", box(leaf(7, 7, alb(bias(0.33, -0.66))), mods=[size(41.1)]), density=dens)
    c.add(f"round_font_scale_{dens}", box(leaf(7, 7), mods=[padall(3.3)]), density=dens, fs=1.3)
# Valores frontera de Math.round (x.5) y de las restricciones.
for d in (0.5, 1.5, 2.5, -0.5, 1.25, 0.2):
    c.add(f"round_half_{d}", box(leaf(10, 10, off(d, d)), mods=[pad(abs(d), 0, 0, 0)]), density=1.0)
c.add("round_constraints_limits", box(leaf(10, 10), mods=[size(8191, 131071)]), c=(0, INF, 0, INF))
c.add("round_constraints_limits_2", box(leaf(10, 10), mods=[size(262143, 4)]), c=(0, INF, 0, INF))
save("04_rounding.json", c)

# ---------------------------------------------------------------- RTL
c = Corpus()
for d in DIRS:
    c.add(f"rtl_padding_{d}", box(leaf(10, 10, pad(3, 4, 11, 2)), leaf(10, 10, apad(3, 4, 11, 2))), dir=d)
    c.add(f"rtl_offset_{d}", row(leaf(10, 10, off(5, 3)), leaf(10, 10, aoff(5, 3)), leaf(10, 10)), dir=d)
    c.add(f"rtl_nested_rows_{d}", row(row(leaf(10, 10), leaf(20, 10), mods=[pad(5)]), leaf(7, 7), mods=[fmw()],
          arr="SpaceBetween"), dir=d, density=1.5)
    c.add(f"rtl_wrap_content_{d}", box(leaf(10, 10, fmw(), wcw("Start")), leaf(10, 10, fmw(), wcw("Left")),
          leaf(10, 10, fms(), wcs("CenterEnd"))), dir=d)
    c.add(f"rtl_column_in_row_{d}", row(col(leaf(10, 10), leaf(30, 10), ha="End"), leaf(15, 15, pad(4, 0, 0, 0))), dir=d)
    c.add(f"rtl_offset_padding_order_{d}", box(leaf(10, 10, off(7, 0), pad(3, 0, 0, 0), size(20)),
          leaf(10, 10, pad(3, 0, 0, 0), off(7, 0))), dir=d, density=2.625)
    c.add(f"rtl_horizontal_scroll_{d}", row(leaf(50, 10), leaf(60, 10), mods=[fmw(), hs()]), c=(0, 80, 0, 80), dir=d)
    c.add(f"rtl_horizontal_scroll_short_{d}", row(leaf(20, 10), mods=[fmw(), hs()]), c=(0, 80, 0, 80), dir=d)
    c.add(f"rtl_box_wider_child_{d}", box(leaf(120, 10, req(120, 10)), mods=[width(50)]), dir=d)
    c.add(f"rtl_root_with_offset_{d}", leaf(20, 20, off(5, 5)), dir=d)
    c.add(f"rtl_root_smaller_than_max_{d}", row(leaf(20, 20), leaf(10, 10)), dir=d)
save("05_rtl.json", c)

# ---------------------------------------------------------------- restricciones infinitas
c = Corpus()
for cons in ((0, INF, 0, INF), (0, 300, 0, INF), (0, INF, 0, 300), (10, INF, 20, INF)):
    tag = "_".join(str(x) for x in cons)
    c.add(f"inf_fill_{tag}", col(leaf(10, 10, fms()), leaf(20, 20, fmw()), leaf(5, 5, fmh(0.5))), c=cons)
    c.add(f"inf_nested_columns_{tag}", col(col(leaf(10, 10), col(leaf(30, 15, pad(2))), arr="Center"), row(leaf(3, 3), leaf(4, 4), arr="SpaceBetween")), c=cons)
    c.add(f"inf_wrap_unbounded_{tag}", box(leaf(500, 500, wcs("Center", True)), mods=[size(50)]), c=cons)
    c.add(f"inf_size_in_{tag}", box(leaf(10, 10, sizein(20, None, None, 40)), leaf(100, 100, sizein(None, 50, 60, None))), c=cons)
    c.add(f"inf_spacer_{tag}", row(spacer(width(10)), spacer(fms()), spacer(), spacer(size(3, 4))), c=cons)
    c.add(f"inf_box_fill_{tag}", box(leaf(10, 10), leaf(10, 10, fms()), mods=[fms()]), c=cons)
    c.add(f"inf_required_{tag}", box(leaf(10, 10, req(70, 30)), leaf(10, 10, reqw(30))), c=cons)
    c.add(f"inf_aspect_{tag}", box(leaf(10, 10, ar(2)), leaf(10, 10, ar(0.5, True))), c=cons)
c.add("inf_wrap_content_unbounded_width", box(leaf(500, 20, wcw("End", True)), mods=[width(60)]))
c.add("inf_wrap_content_unbounded_height", box(leaf(20, 500, wch("Bottom", True)), mods=[height(60)]))
c.add("inf_padding_infinite", box(leaf(5, 5, pad(3, 4)), mods=[]), c=(0, INF, 0, INF))
save("06_infinite.json", c)

# ---------------------------------------------------------------- intrínsecas
c = Corpus()
T1 = lambda *m: leaf(40, 20, *m, intr=[25, 40, 20, 30])
T2 = lambda *m: leaf(60, 10, *m, intr=[15, 60, 10, 45])
for s in ("Min", "Max"):
    for d in DIRS:
        c.add(f"intrinsic_row_divider_{s}_{d}", row(T1(), leaf(1, 1, width(1), fmh()), T2(), mods=[ih(s)]), dir=d)
        c.add(f"intrinsic_column_fill_width_{s}_{d}", col(T1(fmw()), T2(fmw()), leaf(3, 3, fmw()), mods=[iw(s)]), dir=d)
    c.add(f"intrinsic_box_{s}", box(T1(), T2(fms()), mods=[iw(s), ih(s)]))
    c.add(f"intrinsic_padding_{s}", col(T1(pad(5, 6, 7, 8)), T2(padall(3)), mods=[iw(s), ih(s)]))
    c.add(f"intrinsic_size_{s}", row(T1(size(33)), T2(width(12)), leaf(5, 5, height(70)), mods=[iw(s), ih(s)]))
    c.add(f"intrinsic_required_{s}", box(row(T1(), T2(), mods=[iw(s, False)]), mods=[width(50)]))
    c.add(f"intrinsic_required_height_{s}", box(col(T1(), T2(), mods=[ih(s, False)]), mods=[height(30)]))
    c.add(f"intrinsic_weights_{s}", row(T1(wt(1)), T2(wt(2)), leaf(7, 7), mods=[iw(s), ih(s)]))
    c.add(f"intrinsic_weights_column_{s}", col(T1(wt(1)), T2(wt(3)), leaf(7, 7), mods=[iw(s), ih(s)]))
    c.add(f"intrinsic_spaced_{s}", row(T1(), T2(), T1(), mods=[iw(s)], arr=spaced(5.5)), density=1.5)
    c.add(f"intrinsic_spaced_column_{s}", col(T1(), T2(), T1(), mods=[ih(s)], arr=spaced(5.5)), density=1.5)
    c.add(f"intrinsic_aspect_{s}", box(T1(ar(2)), mods=[iw(s), ih(s)]))
    c.add(f"intrinsic_aspect_hfirst_{s}", box(T1(ar(0.5, True)), mods=[ih(s), iw(s)]))
    c.add(f"intrinsic_nested_{s}", col(row(T1(), T2(), mods=[ih(s)]), row(T2(), mods=[iw(s)]), mods=[iw(s)]))
    c.add(f"intrinsic_default_min_{s}", box(T1(dms(70, 5)), T2(dms(None, 90)), mods=[iw(s), ih(s)]))
    c.add(f"intrinsic_wrap_offset_{s}", box(T1(wcs()), T2(off(10, 10)), mods=[iw(s), ih(s)]))
    c.add(f"intrinsic_fill_{s}", box(T1(fmw(0.5)), T2(fmh(0.3)), mods=[iw(s), ih(s)]))
    c.add(f"intrinsic_spacer_{s}", row(spacer(width(10)), spacer(height(20)), spacer(), mods=[iw(s), ih(s)]))
    c.add(f"intrinsic_constraints_{s}", row(T1(), T2(), mods=[iw(s)]), c=(0, 50, 0, 400))
    c.add(f"intrinsic_constraints_min_{s}", row(T1(), T2(), mods=[iw(s)]), c=(150, 300, 0, 400))
    c.add(f"intrinsic_infinite_{s}", col(T1(), T2(), mods=[ih(s), iw(s)]), c=(0, INF, 0, INF))
    c.add(f"intrinsic_scroll_{s}", col(T1(), T2(), mods=[iw(s), vs()]), c=(0, 300, 0, 300))
    c.add(f"intrinsic_hscroll_{s}", row(T1(), T2(), mods=[ih(s), hs()]), c=(0, 300, 0, 300))
    c.add(f"intrinsic_matchparent_{s}", box(T1(), T2(mps()), mods=[iw(s), ih(s)]))
    for s2 in ("Min", "Max"):
        c.add(f"intrinsic_chain_{s}_{s2}", row(T1(iw(s2)), T2(ih(s2)), mods=[iw(s), ih(s)]))
c.add("intrinsic_text_like", row(leaf(100, 20, intr=[30, 100, 20, 60], fb=15), leaf(1, 1, width(1), fmh()),
      leaf(80, 20, intr=[40, 80, 20, 40]), mods=[ih("Min"), width(120)]))
save("07_intrinsics.json", c)

# ---------------------------------------------------------------- aspect ratio
c = Corpus()
for r in (1, 2, 0.5, 1.7777, 0.3333, 3.5, 100, 0.01):
    for hf in (False, True):
        c.add(f"aspect_box_{r}_{hf}", box(leaf(10, 10, ar(r, hf))), c=(0, 300, 0, 200))
        c.add(f"aspect_fill_width_{r}_{hf}", box(leaf(10, 10, fmw(), ar(r, hf))), c=(0, 300, 0, 200))
        c.add(f"aspect_min_{r}_{hf}", box(leaf(10, 10, sizein(50, 100, 60, 120), ar(r, hf))), c=(0, 300, 0, 200))
        c.add(f"aspect_weight_{r}_{hf}", row(leaf(10, 10, wt(1), ar(r, hf)), leaf(10, 10, wt(1))), c=(0, 300, 0, 200))
        c.add(f"aspect_inf_{r}_{hf}", box(leaf(17, 13, ar(r, hf))), c=(0, INF, 0, INF))
        c.add(f"aspect_inf_width_{r}_{hf}", box(leaf(17, 13, height(40), ar(r, hf))), c=(0, INF, 0, 300))
        c.add(f"aspect_fixed_{r}_{hf}", box(leaf(17, 13, ar(r, hf), size(30, 40))), c=(0, 300, 0, 200))
c.add("aspect_in_column_fill", col(leaf(10, 10, fmw(), ar(1.5)), leaf(10, 10, fmw(0.5), ar(1))), density=2.625)
c.add("aspect_min_constraints_violated", box(leaf(10, 10, ar(3))), c=(100, 120, 90, 100))
c.add("aspect_density", box(leaf(10, 10, width(33.3), ar(1.618))), density=2.75)
save("08_aspect_ratio.json", c)

# ---------------------------------------------------------------- tamaños requeridos y modificadores de tamaño
c = Corpus()
for d in DIRS:
    c.add(f"required_bigger_{d}", box(leaf(10, 10, req(150, 130)), mods=[size(100)]), dir=d)
    c.add(f"required_smaller_{d}", box(leaf(10, 10, req(30, 20)), mods=[size(100)], prop=True), dir=d)
    c.add(f"required_in_row_{d}", row(leaf(10, 10, reqw(80)), leaf(10, 10, reqw(80)), mods=[width(100)]), dir=d)
    c.add(f"required_in_padding_{d}", box(leaf(10, 10, pad(10), req(120)), mods=[size(100)]), dir=d)
    c.add(f"required_width_in_{d}", box(leaf(10, 10, sizein(150, 200, None, None, False)), mods=[size(100)]), dir=d)
c.add("size_then_padding", box(leaf(10, 10, size(50), padall(10))))
c.add("padding_then_size", box(leaf(10, 10, padall(10), size(50))))
c.add("size_then_size", box(leaf(10, 10, size(50), size(80))))
c.add("size_then_required", box(leaf(10, 10, size(50), req(80))))
c.add("required_then_size", box(leaf(10, 10, req(80), size(50))))
c.add("size_in_parent_min", box(leaf(10, 10, size(50)), mods=[sizein(70, 100, 70, 100)], prop=True))
c.add("size_in_parent_max", box(leaf(10, 10, size(150)), mods=[size(100)]))
c.add("width_in_height_in", col(leaf(10, 10, sizein(20, 40, None, None)), leaf(100, 100, sizein(None, None, 5, 30)), leaf(10, 10, sizein(30, 20))))
c.add("default_min_size", col(leaf(10, 10, dms(40, 30)), leaf(100, 10, dms(40, 30)), leaf(10, 10, dms(40), size(5))))
c.add("default_min_size_inf", col(leaf(10, 10, dms(40, 30))), c=(0, INF, 0, INF))
c.add("default_min_size_parent_min", box(leaf(10, 10, dms(40, 30)), mods=[sizein(60, 100, 0, 100)], prop=True))
for a in ("Center", "TopStart", "BottomEnd", "CenterEnd", bias(0.6, 0.2)):
    for unb in (False, True):
        tag = a if isinstance(a, str) else "bias"
        c.add(f"wrap_content_size_{tag}_{unb}",
              box(leaf(10, 10, fms(), wcs(a, unb), size(30)), leaf(300, 10, fms(), wcs(a, unb))), dir="Rtl")
for a in ("Start", "CenterHorizontally", "End", "Left", "Right"):
    c.add(f"wrap_content_width_{a}", col(leaf(10, 10, fmw(), wcw(a)), leaf(10, 10, wcw(a), fmw())), dir="Rtl")
for a in ("Top", "CenterVertically", "Bottom"):
    c.add(f"wrap_content_height_{a}", row(leaf(10, 10, fmh(), wch(a)), leaf(10, 10, wch(a), fmh())))
c.add("wrap_content_with_min", box(leaf(10, 10, wcs()), mods=[size(60)], prop=True))
c.add("fill_then_padding", box(leaf(10, 10, fms(), padall(10)), leaf(10, 10, padall(10), fms(0.5))))
c.add("fill_fraction_zero", box(leaf(10, 10, fmw(0)), leaf(10, 10, fmh(0)), mods=[size(100)]))
c.add("fill_in_row", row(leaf(10, 10, fmw()), leaf(10, 10, fmw()), mods=[width(100)]))
c.add("fill_height_in_column", col(leaf(10, 10, fmh()), leaf(10, 10, fmh(0.5)), mods=[height(100)]))
c.add("size_unspecified_and_infinity", box(leaf(10, 10, sizein(None, "Infinity", None, "Infinity")),
      leaf(10, 10, sizein(30, "Infinity", 40, None))))
c.add("size_zero", box(leaf(10, 10, size(0)), leaf(10, 10, width(0)), spacer(size(0))))
c.add("padding_zero_and_nan_size", box(leaf(10, 10, pad(0, 0, 0, 0), sizein("NaN", 50))))
save("09_size.json", c)

# ---------------------------------------------------------------- líneas base
c = Corpus()
for d in DIRS:
    c.add(f"baseline_row_{d}", row(leaf(20, 30, abb(), fb=20, lb=25), leaf(20, 15, abb(), fb=5, lb=12),
          leaf(20, 40, abb(), fb=31, lb=35)), dir=d)
    c.add(f"baseline_last_{d}", row(leaf(20, 30, aby("Last"), fb=20, lb=25), leaf(20, 15, aby("Last"), fb=5, lb=12)), dir=d)
c.add("baseline_mixed", row(leaf(20, 30, abb(), fb=20), leaf(20, 15), leaf(20, 15, abb(), fb=3), mods=[height(80)], va="Bottom"))
c.add("baseline_missing_line", row(leaf(20, 30, abb(), fb=20), leaf(20, 15, abb()), leaf(20, 15, abb(), fb=3)))
c.add("baseline_padding", row(leaf(20, 30, abb(), fb=20), leaf(20, 15, pad(0, 13, 0, 0), abb(), fb=5),
      leaf(20, 15, abb(), pad(0, 13, 0, 0), fb=5)))
c.add("baseline_offset", row(leaf(20, 30, abb(), fb=20), leaf(20, 15, off(0, 9), abb(), fb=5), leaf(20, 15, abb(), off(0, 9), fb=5)))
c.add("baseline_size_center", row(leaf(20, 30, abb(), fb=20), leaf(20, 15, size(30, 50), abb(), fb=5),
      leaf(20, 15, abb(), size(30, 50), fb=5)))
c.add("baseline_required_center", row(leaf(20, 30, abb(), fb=20), leaf(20, 15, abb(), req(30, 51), fb=5)), c=(0, 200, 0, 40))
c.add("baseline_through_column", row(leaf(20, 30, abb(), fb=20),
      col(leaf(10, 10, fb=7, lb=8), leaf(10, 12, fb=9, lb=11), mods=[abb()], arr=spaced(4)),
      col(leaf(10, 10, fb=7, lb=8), leaf(10, 12, fb=9, lb=11), mods=[aby("Last")])))
c.add("baseline_through_box", row(leaf(20, 30, abb(), fb=20),
      box(leaf(10, 10, fb=7), leaf(10, 20, alb("BottomEnd"), fb=17), mods=[abb(), size(30)], align="Center")))
c.add("baseline_through_row", row(leaf(20, 30, abb(), fb=20),
      row(leaf(10, 10, fb=7), leaf(10, 20, fb=3), mods=[abb(), padall(2)], va="Bottom")))
c.add("baseline_nested_aligned", row(leaf(20, 30, abb(), fb=20),
      row(leaf(10, 10, abb(), fb=7), leaf(10, 20, abb(), fb=15), mods=[abb()])))
c.add("baseline_density", row(leaf(20, 30, abb(), fb=20), leaf(20, 15, pad(0, 3.3, 0, 0), abb(), fb=5),
      leaf(20, 15, off(0, 1.7), abb(), fb=5)), density=2.625)
c.add("baseline_scaled_offsets", row(leaf(20, 30, abb(), fb=20), col(leaf(20, 15, off(0.5, 1.5), fb=5), mods=[abb(), off(0, 2.5)])), density=1.5)
c.add("baseline_with_weight", row(leaf(20, 30, abb(), wt(1), fb=20), leaf(20, 15, wt(1), abb(), fb=5), mods=[width(100)]))
c.add("baseline_with_align", row(leaf(20, 30, abb(), alv("Bottom"), fb=20), leaf(20, 15, alv("Bottom"), abb(), fb=5), mods=[height(70)]))
c.add("baseline_infinite", row(leaf(20, 30, abb(), fb=20), leaf(20, 15, abb(), fb=5)), c=(0, INF, 0, INF))
c.add("baseline_scroll", row(leaf(20, 30, abb(), fb=20), col(leaf(20, 15, fb=5), mods=[abb(), vs()])), c=(0, 200, 0, 200))
c.add("baseline_wrap_content", row(leaf(20, 30, abb(), fb=20), leaf(20, 15, abb(), height(40), wch("Bottom"), fb=5)))
c.add("baseline_aspect", row(leaf(20, 30, abb(), fb=20), leaf(20, 15, abb(), ar(1), fb=5)))
c.add("baseline_intrinsic", row(leaf(20, 30, abb(), fb=20), leaf(20, 15, abb(), fb=5), mods=[ih("Max"), iw("Min")]))
c.add("baseline_rtl_absolute_offset", row(leaf(20, 30, abb(), fb=20), leaf(20, 15, aoff(3, 3), abb(), fb=5)), dir="Rtl")
save("10_baseline.json", c)

# ---------------------------------------------------------------- Box
c = Corpus()
c.add("box_match_parent", box(leaf(40, 30), leaf(5, 5, mps()), leaf(5, 5, mps(), padall(3)), leaf(80, 80, mps())))
c.add("box_match_parent_only", box(leaf(40, 30, mps())))
c.add("box_match_parent_align", box(leaf(40, 30), leaf(5, 5, alb("BottomEnd"), mps()), leaf(5, 5, mps(), alb("BottomEnd")), align="BottomEnd"))
c.add("box_propagate_min", box(leaf(10, 10), leaf(80, 80), mods=[sizein(50, 100, 50, 100)], prop=True))
c.add("box_propagate_min_false", box(leaf(10, 10), leaf(80, 80), mods=[sizein(50, 100, 50, 100)], prop=False))
c.add("box_empty", box())
c.add("box_empty_min", box(mods=[sizein(30, 60, 40, 70)]))
c.add("box_fill_child", box(leaf(10, 10, fms()), leaf(20, 20)))
c.add("box_fill_child_wrap", box(box(leaf(10, 10, fms()), leaf(20, 20)), mods=[wcs()]))
c.add("box_root_min", box(leaf(10, 10)), c=(100, 200, 100, 200))
c.add("box_root_fixed", box(leaf(10, 10), align="Center"), c=(101, 101, 33, 33))
c.add("box_root_fixed_rtl", box(leaf(10, 10), align="CenterStart"), c=(101, 101, 33, 33), dir="Rtl")
c.add("box_match_parent_mixed_rtl", box(leaf(40, 30, pad(3, 0, 0, 0)), leaf(5, 5, mps(), pad(7, 0, 0, 0))), dir="Rtl")
c.add("box_deep", box(box(box(box(leaf(5, 5, padall(1)), mods=[padall(1)]), mods=[padall(1)], align="Center"), mods=[size(40)]), align="BottomEnd"))
c.add("box_spacer_root", spacer(size(20)))
c.add("box_leaf_root", leaf(20, 30, padall(5)))
c.add("box_leaf_root_min", leaf(20, 30), c=(50, 60, 50, 60))
save("11_box.json", c)

# ---------------------------------------------------------------- scroll
c = Corpus()
for d in DIRS:
    c.add(f"scroll_column_{d}", col(leaf(30, 100), leaf(40, 120), leaf(20, 50), mods=[fms(), vs()]), c=(0, 100, 0, 200), dir=d)
    c.add(f"scroll_row_{d}", row(leaf(100, 30), leaf(120, 40), mods=[fms(), hs()]), c=(0, 200, 0, 100), dir=d)
    c.add(f"scroll_row_short_{d}", row(leaf(30, 30), leaf(20, 40), mods=[fmw(), hs()]), c=(0, 200, 0, 100), dir=d)
    c.add(f"scroll_padding_after_{d}", col(leaf(30, 300), mods=[fms(), vs(), padall(10)]), c=(0, 100, 0, 200), dir=d)
    c.add(f"scroll_padding_before_{d}", col(leaf(30, 300), mods=[padall(10), vs()]), c=(0, 100, 0, 200), dir=d)
c.add("scroll_content_shorter", col(leaf(30, 50), mods=[fms(), vs()]), c=(0, 100, 0, 200))
c.add("scroll_no_fill", col(leaf(30, 50), leaf(10, 400), mods=[vs()]), c=(0, 100, 0, 200))
c.add("scroll_min_constraints", col(leaf(30, 50), mods=[vs()]), c=(80, 100, 150, 200))
c.add("scroll_fill_child", col(leaf(30, 50, fmh()), leaf(30, 50, fmw()), mods=[fms(), vs()]), c=(0, 100, 0, 200))
c.add("scroll_vertical_in_horizontal", row(col(leaf(30, 500), mods=[fmh(), vs()]), leaf(400, 10), mods=[hs()]), c=(0, 100, 0, 200))
c.add("scroll_nested_vertical_error", col(col(leaf(30, 500), mods=[vs()]), mods=[vs()]), c=(0, 100, 0, 200))
c.add("scroll_nested_horizontal_error", row(row(leaf(500, 30), mods=[hs()]), mods=[hs()]), c=(0, 100, 0, 200))
c.add("scroll_root_infinite_error", col(leaf(30, 500), mods=[vs()]), c=(0, 100, 0, INF))
c.add("scroll_inside_infinite_column_error", col(col(leaf(30, 500), mods=[vs()])), c=(0, 100, 0, INF))
c.add("scroll_weight_in_scrolled_column", col(leaf(30, 50, wt(1)), leaf(30, 50), mods=[fms(), vs()]), c=(0, 100, 0, 200))
c.add("scroll_double_modifier", col(leaf(30, 500), mods=[hs(), vs()]), c=(0, 100, 0, 200))
c.add("scroll_size_after", col(leaf(30, 500), mods=[vs(), size(50, 70)]), c=(0, 100, 0, 200))
c.add("scroll_spaced_content", col(*[leaf(30 + i, 25) for i in range(12)], mods=[fms(), vs()], arr=spaced(8)), c=(0, 100, 0, 200), density=2.625)
c.add("scroll_box_child", box(col(leaf(30, 500), leaf(10, 10, alh("End")), mods=[fms(), vs()]), mods=[padall(5)]), c=(0, 100, 0, 200))
c.add("scroll_intrinsic_height", col(leaf(30, 500, intr=[10, 30, 400, 500]), mods=[ih("Min"), vs()]), c=(0, 100, 0, 200))
save("12_scroll.json", c)

# ---------------------------------------------------------------- errores de Compose
c = Corpus()
c.add("error_unrepresentable", box(leaf(10, 10, req(100000, 100000))), c=(0, INF, 0, INF))
c.add("error_unrepresentable_fill", box(leaf(10, 10, req(70000, 70000))), c=(0, INF, 0, INF))
c.add("error_size_out_of_range", box(leaf(20000000, 10)), c=(0, INF, 0, INF))
c.add("error_negative_padding", box(leaf(10, 10, pad(-1, 0, 0, 0))))
c.add("error_zero_weight", row(leaf(10, 10, wt(0))))
c.add("error_negative_weight", col(leaf(10, 10, wt(-1))))
c.add("error_zero_aspect", box(leaf(10, 10, ar(0))))
c.add("error_negative_aspect", box(leaf(10, 10, ar(-2))))
c.add("not_error_huge_but_representable", box(leaf(10, 10, req(8000, 131000))), c=(0, INF, 0, INF))
save("13_errors.json", c)

# ---------------------------------------------------------------- datos del padre de otro ámbito
c = Corpus()
for d in DIRS:
    c.add(f"cross_scope_row_with_column_align_{d}", col(row(leaf(20, 50, alh("End")), leaf(10, 10, alh("CenterHorizontally")),
          mods=[height(100)])), dir=d, density=2.625)
    c.add(f"cross_scope_column_with_row_align_{d}", row(col(leaf(50, 20, alv("Bottom")), leaf(10, 10, alv("CenterVertically")),
          mods=[width(100)])), dir=d, density=2.625)
    c.add(f"cross_scope_column_align_by_baseline_{d}", col(leaf(30, 10, abb(), fb=7), leaf(20, 10, abb(), fb=2),
          leaf(10, 10, aby("Last"), lb=9), mods=[width(100)]), dir=d)
    c.add(f"cross_scope_box_child_align_in_row_{d}", row(leaf(20, 20, alb("BottomEnd")), leaf(10, 50), leaf(10, 10, mps())), dir=d)
    c.add(f"cross_scope_weight_in_box_{d}", box(leaf(20, 20, wt(1)), leaf(10, 10, wt(2, False), alb("Center")), mods=[size(60)]), dir=d)
    c.add(f"cross_scope_box_align_then_weight_{d}", row(leaf(20, 20, alb("Center"), wt(1)), leaf(10, 10), mods=[width(100)]), dir=d)
    c.add(f"cross_scope_weight_then_box_align_{d}", row(leaf(20, 20, wt(1), alb("Center")), leaf(10, 10), mods=[width(100)]), dir=d)
    c.add(f"cross_scope_match_parent_then_weight_{d}", box(leaf(20, 20, mps(), wt(1)), leaf(40, 30)), dir=d)
    c.add(f"cross_scope_weight_then_match_parent_{d}", box(leaf(20, 20, wt(1), mps()), leaf(40, 30)), dir=d)
    c.add(f"cross_scope_fill_then_weight_{d}", row(leaf(20, 20, fmw(0.5), wt(1, False)), leaf(30, 10), mods=[width(100)]), dir=d)
c.add("cross_scope_root_parent_data", leaf(20, 20, wt(1), alb("Center"), mps(), abb(), alh("End")))
c.add("cross_scope_root_box_parent_data", box(leaf(5, 5), mods=[mps(), alv("Bottom")]))
save("14_cross_scope.json", c)

# ---------------------------------------------------------------- fila de botones de AlertDialog
# Medidas de TextButton a 2,625 (Cancelar/Cambiar con labelLarge) y casos
# límite: no caben, un solo botón, cotas mínimas, intrínsecas y RTL.
c = Corpus()
for d in DIRS:
    for dens in (1, 2.625):
        c.add(f"dialog_buttons_two_fit_{d}_{dens}", col(dbuttons(leaf(90, 40), leaf(80, 40)), mods=[width(300)], ha="End"),
              dir=d, density=dens)
        c.add(f"dialog_buttons_wrap_{d}_{dens}", col(dbuttons(leaf(160, 40), leaf(150, 48)), mods=[width(300)], ha="End"),
              dir=d, density=dens)
        c.add(f"dialog_buttons_exact_fit_{d}_{dens}", dbuttons(leaf(146, 40), leaf(146, 40)), c=(0, 300, 0, 300),
              dir=d, density=dens)
        c.add(f"dialog_buttons_three_two_lines_{d}_{dens}", dbuttons(leaf(100, 40), leaf(100, 30), leaf(120, 44)),
              c=(0, 250, 0, 400), dir=d, density=dens)
        c.add(f"dialog_buttons_min_constraints_{d}_{dens}", dbuttons(leaf(50, 40), leaf(60, 40)), c=(200, 300, 80, 300),
              dir=d, density=dens)
        c.add(f"dialog_buttons_padding_{d}_{dens}", dbuttons(leaf(50, 40), leaf(60, 40), mods=[padall(24)]),
              c=(0, 300, 0, 300), dir=d, density=dens)
        c.add(f"dialog_buttons_intrinsic_width_{d}_{dens}",
              col(dbuttons(leaf(100, 40), leaf(120, 40), mods=[iw("Max")]), leaf(10, 10), mods=[iw("Min")]),
              c=(0, 400, 0, 400), dir=d, density=dens)
        c.add(f"dialog_buttons_intrinsic_height_{d}_{dens}",
              row(dbuttons(leaf(100, 40), leaf(120, 30), mods=[ih("Max")]), leaf(10, 70)),
              c=(0, 180, 0, 400), dir=d, density=dens)
    c.add(f"dialog_buttons_single_{d}", dbuttons(leaf(80, 40)), c=(0, 300, 0, 300), dir=d)
    c.add(f"dialog_buttons_empty_{d}", dbuttons(), c=(10, 300, 20, 300), dir=d)
    c.add(f"dialog_buttons_one_too_wide_{d}", dbuttons(leaf(400, 40), leaf(50, 40)), c=(0, 300, 0, 300), dir=d)
    c.add(f"dialog_buttons_infinite_width_{d}", dbuttons(leaf(100, 40), leaf(100, 40)), c=(0, INF, 0, INF), dir=d)
    c.add(f"dialog_buttons_spacing_rounding_{d}", dbuttons(leaf(30, 10), leaf(30, 10), leaf(30, 10), main=3.3, cross=4.7),
          c=(0, 70, 0, 100), dir=d, density=1.5)
save("15_dialog_buttons.json", c)

print("total", total)
