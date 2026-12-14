//! Pruebas portadas de `RowColumnTest.kt` (androidx compose foundation-layout
//! 1.13.0, `src/androidDeviceTest`, Apache-2.0). Cada prueba conserva el
//! nombre original; los casos que dependen de alineaciones personalizadas
//! (`object : Alignment.Vertical`, `alignBy { lambda }`), recomposición o
//! inspección no se pueden expresar con esta API y no se portan.

mod common;

use common::dsl::*;
use unbound_ui_layout::{
    Alignment, Arrangement, BaselineLine, Constraints, Dp, Horizontal, IntrinsicSize,
    LayoutDirection, LayoutError, LayoutModifier as M, Vertical,
};

const D: f32 = DENSITY;

fn dp(px_value: f32) -> Dp {
    to_dp(px_value, D)
}

fn rpx(v: Dp) -> i32 {
    px(v, D)
}

/// `Container(width, height) {}`.
fn cont(key: u64, w: Dp, h: Dp) -> common::fixture::NodeSpec {
    leaf(key, rpx(w), rpx(h))
}

/// Posición relativa al contenido del padre (`positionInParent`).
fn in_parent(l: &Laid, child: u64, parent: u64) -> (i32, i32) {
    let c = l.inner(child);
    let p = l.inner(parent);
    (c.x - p.x, c.y - p.y)
}

#[test]
fn test_row() {
    let size_dp = dp(50.0);
    let size = rpx(size_dp);
    let l = show(&row(
        1,
        vec![
            cont(2, size_dp, size_dp),
            cont(3, Dp(size_dp.0 * 2.0), Dp(size_dp.0 * 2.0)),
        ],
    ));
    let double = (to_px(size_dp, D) * 2.0).round() as i32;
    assert_eq!(l.size(2), sz(size, size));
    assert_eq!(l.size(3), sz(double, double));
    assert_eq!(l.pos(2), (0, 0));
    assert_eq!(l.pos(3), (size, 0));
}

#[test]
fn test_row_with_children_with_weight() {
    let (w, h) = (dp(50.0), dp(80.0));
    let l = show(&row(
        1,
        vec![
            cont(2, w, h).m(M::weight(1.0, true)),
            cont(3, w, h).m(M::weight(2.0, true)),
        ],
    ));
    let root_width = SCREEN.0 as f32;
    let first = (root_width / 3.0).round() as i32;
    assert_eq!(l.size(2), sz(first, rpx(h)));
    assert_eq!(
        l.size(3),
        sz((root_width * 2.0 / 3.0).round() as i32, rpx(h))
    );
    assert_eq!(l.pos(2), (0, 0));
    assert_eq!(l.pos(3), (first, 0));
}

#[test]
fn test_row_with_children_with_weight_non_filling() {
    let (w, h) = (dp(50.0), dp(80.0));
    let l = show(&row(
        1,
        vec![
            cont(2, w, h).m(M::weight(1.0, false)),
            cont(3, w, Dp(h.0 * 2.0)).m(M::weight(2.0, false)),
        ],
    ));
    assert_eq!(l.size(2), sz(rpx(w), rpx(h)));
    assert_eq!(l.size(3), sz(rpx(w), rpx(h) * 2));
    assert_eq!(l.pos(2), (0, 0));
    assert_eq!(l.pos(3), (rpx(w), 0));
}

#[test]
fn test_row_with_children_with_max_value_weight() {
    let (w, h) = (dp(50.0), dp(80.0));
    let l = show(&row(
        1,
        vec![
            cont(2, w, h).m(M::weight(f32::MAX, true)),
            cont(3, w, h).m(M::weight(1.0, true)),
        ],
    ));
    assert_eq!(l.size(2), sz(SCREEN.0, rpx(h)));
    assert_eq!(l.size(3), sz(0, rpx(h)));
    assert_eq!(l.pos(3), (SCREEN.0, 0));
}

#[test]
fn test_row_with_children_with_positive_infinity_weight() {
    let (w, h) = (dp(50.0), dp(80.0));
    let l = show(&row(
        1,
        vec![
            cont(2, w, h).m(M::weight(f32::INFINITY, true)),
            cont(3, w, h).m(M::weight(1.0, true)),
        ],
    ));
    assert_eq!(l.size(2), sz(SCREEN.0, rpx(h)));
    assert_eq!(l.size(3), sz(0, rpx(h)));
    assert_eq!(l.pos(2), (0, 0));
    assert_eq!(l.pos(3), (SCREEN.0, 0));
}

#[test]
fn test_row_invalid_weight() {
    for w in [-1.0, f32::NAN, f32::NEG_INFINITY, 0.0] {
        let r = try_lay(
            &row(1, vec![leaf(2, 10, 10).m(M::weight(w, true))]),
            screen(),
            D,
            LayoutDirection::Ltr,
        );
        assert!(
            matches!(r, Err(LayoutError::InvalidModifier { key: 2, .. })),
            "weight {w}"
        );
    }
}

#[test]
fn test_column() {
    let size_dp = dp(50.0);
    let size = rpx(size_dp);
    let l = show(&column(
        1,
        vec![
            cont(2, size_dp, size_dp),
            cont(3, Dp(size_dp.0 * 2.0), Dp(size_dp.0 * 2.0)),
        ],
    ));
    let double = (to_px(size_dp, D) * 2.0).round() as i32;
    assert_eq!(l.size(2), sz(size, size));
    assert_eq!(l.size(3), sz(double, double));
    assert_eq!(l.pos(2), (0, 0));
    assert_eq!(l.pos(3), (0, size));
}

#[test]
fn test_column_with_children_with_weight() {
    let (w, h) = (dp(80.0), dp(50.0));
    let l = show(&column(
        1,
        vec![
            cont(2, w, h).m(M::weight(1.0, true)),
            cont(3, w, h).m(M::weight(2.0, true)),
        ],
    ));
    let root_height = SCREEN.1 as f32;
    let first = (root_height / 3.0).round() as i32;
    assert_eq!(l.size(2), sz(rpx(w), first));
    assert_eq!(
        l.size(3),
        sz(rpx(w), (root_height * 2.0 / 3.0).round() as i32)
    );
    assert_eq!(l.pos(3), (0, first));
}

#[test]
fn test_column_with_children_with_weight_non_filling() {
    let (w, h) = (dp(80.0), dp(50.0));
    let l = show(&column(
        1,
        vec![
            cont(2, w, h).m(M::weight(1.0, false)),
            cont(3, w, Dp(h.0 * 2.0)).m(M::weight(2.0, false)),
        ],
    ));
    assert_eq!(l.size(2), sz(rpx(w), rpx(h)));
    assert_eq!(l.size(3), sz(rpx(w), rpx(h) * 2));
    assert_eq!(l.pos(3), (0, rpx(h)));
}

#[test]
fn test_column_with_children_with_max_value_weight() {
    let (w, h) = (dp(80.0), dp(50.0));
    let l = show(&column(
        1,
        vec![
            cont(2, w, h).m(M::weight(f32::MAX, true)),
            cont(3, w, h).m(M::weight(1.0, true)),
        ],
    ));
    assert_eq!(l.size(2), sz(rpx(w), SCREEN.1));
    assert_eq!(l.size(3), sz(rpx(w), 0));
    assert_eq!(l.pos(3), (0, SCREEN.1));
}

/// Los cuatro casos `*_becauseOfRoundings`: el padding inicial de 1 px y el
/// ancho máximo de 11 u 8 px no pueden dejar hijos fuera ni agrandar la fila.
fn rounding_case(horizontal: bool, total: f32, weights: &[f32]) {
    let lead = 1.0;
    let children: Vec<_> = weights
        .iter()
        .enumerate()
        .map(|(i, &w)| leaf(10 + i as u64, 0, 0).m(M::weight(w, true)))
        .collect();
    let node = if horizontal {
        row(1, children)
            .m(M::wrap_content_size(Alignment::TopStart, false))
            .m(M::padding_each(dp(lead), Dp(0.0), Dp(0.0), Dp(0.0)))
            .m(M::width_in(Dp::UNSPECIFIED, dp(total)))
    } else {
        column(1, children)
            .m(M::wrap_content_size(Alignment::TopStart, false))
            .m(M::padding_each(Dp(0.0), dp(lead), Dp(0.0), Dp(0.0)))
            .m(M::height_in(Dp::UNSPECIFIED, dp(total)))
    };
    let l = show(&node);
    let main = |r: unbound_ui_layout::Rect| if horizontal { r.width } else { r.height };
    let start = |r: unbound_ui_layout::Rect| if horizontal { r.x } else { r.y };
    assert_eq!(main(l.inner(1)), total as i32);
    let mut acc = lead as i32;
    let mut sum = 0;
    for i in 0..weights.len() as u64 {
        let r = l.inner(10 + i);
        assert_eq!(start(r), acc);
        acc += main(r);
        sum += main(r);
    }
    assert_eq!(sum, total as i32);
}

#[test]
fn test_row_does_not_place_children_out_of_bounds_because_of_roundings() {
    rounding_case(true, 11.0, &[1.0, 1.0]);
}

#[test]
fn test_row_is_not_larger_than_its_children_because_of_roundings() {
    rounding_case(true, 8.0, &[2.0, 2.0, 3.0]);
}

#[test]
fn test_column_is_not_larget_than_its_children_because_of_roundings() {
    rounding_case(false, 8.0, &[1.0, 1.0, 1.0]);
}

#[test]
fn test_column_does_not_place_children_out_of_bounds_because_of_roundings() {
    rounding_case(false, 11.0, &[1.0, 1.0]);
}

#[test]
fn test_row_with_stretch_cross_axis_alignment() {
    let size_dp = dp(50.0);
    let size = rpx(size_dp);
    // `show { Row { ... } }`: la raíz recibe el tamaño fijo de la pantalla.
    let l = lay(
        &row(
            1,
            vec![
                cont(2, size_dp, size_dp).m(M::fill_max_height(1.0)),
                cont(3, Dp(size_dp.0 * 2.0), Dp(size_dp.0 * 2.0)).m(M::fill_max_height(1.0)),
            ],
        ),
        Constraints::fixed(SCREEN.0, SCREEN.1),
        D,
        LayoutDirection::Ltr,
    );
    assert_eq!(l.size(2), sz(size, SCREEN.1));
    assert_eq!(
        l.size(3),
        sz((to_px(size_dp, D) * 2.0).round() as i32, SCREEN.1)
    );
    assert_eq!(l.pos(3), (size, 0));
}

#[test]
fn test_column_with_stretch_cross_axis_alignment() {
    let size_dp = dp(50.0);
    let size = rpx(size_dp);
    let l = lay(
        &column(
            1,
            vec![
                cont(2, size_dp, size_dp).m(M::fill_max_width(1.0)),
                cont(3, Dp(size_dp.0 * 2.0), Dp(size_dp.0 * 2.0)).m(M::fill_max_width(1.0)),
            ],
        ),
        Constraints::fixed(SCREEN.0, SCREEN.1),
        D,
        LayoutDirection::Ltr,
    );
    assert_eq!(l.size(2), sz(SCREEN.0, size));
    assert_eq!(l.size(3), sz(SCREEN.0, rpx(Dp(size_dp.0 * 2.0))));
    assert_eq!(l.pos(3), (0, size));
}

fn gravity_row(parameter: Vertical, middle: Option<Vertical>) {
    let size_dp = dp(50.0);
    let size = rpx(size_dp);
    let mut mid = cont(3, size_dp, size_dp);
    if let Some(v) = middle {
        mid = mid.m(M::align(v));
    }
    let l = show(
        &row_with(
            1,
            Arrangement::Start,
            parameter,
            vec![
                cont(2, size_dp, size_dp).m(M::align(Vertical::Top)),
                mid,
                cont(4, size_dp, size_dp).m(M::align(Vertical::Bottom)),
            ],
        )
        .m(M::fill_max_height(1.0)),
    );
    let root_height = SCREEN.1 as f32;
    assert_eq!(l.size(2), sz(size, size));
    assert_eq!(l.pos(2), (0, 0));
    assert_eq!(
        l.pos(3),
        (size, ((root_height - size as f32) / 2.0).round() as i32)
    );
    assert_eq!(l.pos(4), (size * 2, SCREEN.1 - size));
}

#[test]
fn test_row_with_gravity_modifier_and_gravity_parameter() {
    gravity_row(Vertical::CenterVertically, None);
}

#[test]
fn test_row_with_gravity_modifier() {
    gravity_row(Vertical::Top, Some(Vertical::CenterVertically));
}

fn gravity_column(parameter: Horizontal, middle: Option<Horizontal>) {
    let size_dp = dp(50.0);
    let size = rpx(size_dp);
    let mut mid = cont(3, size_dp, size_dp);
    if let Some(h) = middle {
        mid = mid.m(M::align(h));
    }
    let l = show(
        &column_with(
            1,
            Arrangement::Top,
            parameter,
            vec![
                cont(2, size_dp, size_dp).m(M::align(Horizontal::Start)),
                mid,
                cont(4, size_dp, size_dp).m(M::align(Horizontal::End)),
            ],
        )
        .m(M::fill_max_width(1.0)),
    );
    let root_width = SCREEN.0 as f32;
    assert_eq!(l.pos(2), (0, 0));
    assert_eq!(
        l.pos(3),
        (((root_width - size as f32) / 2.0).round() as i32, size)
    );
    assert_eq!(l.pos(4), (SCREEN.0 - size, size * 2));
}

#[test]
fn test_column_with_gravity_modifier() {
    gravity_column(Horizontal::Start, Some(Horizontal::CenterHorizontally));
}

#[test]
fn test_column_with_gravity_modifier_and_gravity_parameter() {
    gravity_column(Horizontal::CenterHorizontally, None);
}

/// Adaptado de `testRow_withAlignByModifier` con las líneas que expresa esta API
/// (FirstBaseline en lugar de `TestHorizontalLine`; sin las lambdas).
#[test]
fn test_row_with_align_by_modifier() {
    let b1 = rpx(dp(30.0));
    let b2 = rpx(dp(25.0));
    let b3 = rpx(dp(20.0));
    let size = rpx(dp(40.0));
    let l = show(
        &row(
            1,
            vec![
                baseline_leaf(2, size, size, b1, b1).m(M::AlignBy(BaselineLine::First)),
                baseline_leaf(3, size, size, b2, b2).m(M::AlignBy(BaselineLine::First)),
                baseline_leaf(4, size, size, b3, b3).m(M::AlignByBaseline),
            ],
        )
        .m(M::fill_max_height(1.0)),
    );
    assert_eq!(l.size(2), sz(size, size));
    assert_eq!(l.pos(2), (0, 0));
    assert_eq!(l.pos(3), (size, b1 - b2));
    assert_eq!(l.pos(4), (size * 2, b1 - b3));
}

/// Adaptado: el hijo con peso publica su línea base en la mitad de su alto
/// en lugar de usar `alignBy { it.measuredHeight / 2 }`.
#[test]
fn test_row_with_align_by_modifier_and_weight() {
    let baseline = rpx(dp(30.0));
    let size = rpx(dp(40.0));
    let l = show(
        &row(
            1,
            vec![
                baseline_leaf(2, size, size, baseline, baseline).m(M::AlignByBaseline),
                baseline_leaf(3, 0, size, size / 2, size / 2)
                    .m(M::AlignByBaseline)
                    .m(M::weight(1.0, true)),
            ],
        )
        .m(M::fill_max_height(1.0)),
    );
    assert_eq!(l.size(2), sz(size, size));
    assert_eq!(l.size(3).height, size);
    assert_eq!(l.pos(3), (size, baseline - size / 2));
}

#[test]
fn test_row_expanded_width_with_expanded_modifier() {
    let s = dp(50.0);
    let l = show(
        &row(
            1,
            vec![
                spacer(2).m(M::size_wh(s, s)),
                spacer(3).m(M::size_wh(Dp(s.0 * 2.0), Dp(s.0 * 2.0))),
            ],
        )
        .m(M::fill_max_width(1.0)),
    );
    assert_eq!(l.size(1).width, SCREEN.0);
}

#[test]
fn test_row_wrapped_width_with_no_weight_children() {
    let s = dp(50.0);
    let l = show(&row(
        1,
        vec![
            spacer(2).m(M::size_wh(s, s)),
            spacer(3).m(M::size_wh(Dp(s.0 * 2.0), Dp(s.0 * 2.0))),
        ],
    ));
    assert_eq!(l.size(1).width, rpx(Dp(s.0 * 3.0)));
}

#[test]
fn test_row_expanded_width_with_weight_children() {
    let s = dp(50.0);
    let l = show(&row(
        1,
        vec![
            cont(2, s, s).m(M::weight(1.0, true)),
            cont(3, Dp(s.0 * 2.0), Dp(s.0 * 2.0)),
        ],
    ));
    assert_eq!(l.size(1).width, SCREEN.0);
}

#[test]
fn test_row_with_max_cross_axis_size() {
    let s = dp(50.0);
    let l = show(
        &row(
            1,
            vec![
                spacer(2).m(M::size_wh(s, s)),
                spacer(3).m(M::size_wh(Dp(s.0 * 2.0), Dp(s.0 * 2.0))),
            ],
        )
        .m(M::fill_max_height(1.0)),
    );
    assert_eq!(l.size(1).height, SCREEN.1);
}

#[test]
fn test_row_with_min_cross_axis_size() {
    let s = dp(50.0);
    let l = show(&row(
        1,
        vec![
            spacer(2).m(M::size_wh(s, s)),
            spacer(3).m(M::size_wh(Dp(s.0 * 2.0), Dp(s.0 * 2.0))),
        ],
    ));
    assert_eq!(l.size(1).height, rpx(Dp(s.0 * 2.0)));
}

/// `ConstrainedBox(DpConstraints(...)) { Row }` dentro de `Center`: la fila
/// recibe `Constraints(0..W, 0..H).constrain(dpConstraints)`.
fn constrained(min_w: i32, max_w: i32, min_h: i32, max_h: i32) -> Constraints {
    screen().constrain(Constraints::new(min_w, max_w, min_h, max_h))
}

fn two_spacers(s: Dp) -> Vec<common::fixture::NodeSpec> {
    vec![
        spacer(2).m(M::size_wh(s, s)),
        spacer(3).m(M::size_wh(Dp(s.0 * 2.0), Dp(s.0 * 2.0))),
    ]
}

#[test]
fn test_row_with_expanded_modifier_respects_max_width_constraint() {
    let s = dp(50.0);
    let row_width = rpx(dp(250.0));
    let l = lay(
        &row(1, two_spacers(s)).m(M::fill_max_width(1.0)),
        constrained(0, row_width, 0, INF),
        D,
        LayoutDirection::Ltr,
    );
    assert_eq!(l.size(1).width, SCREEN.0.min(row_width));
}

#[test]
fn test_row_with_children_with_weight_respects_max_width_constraint() {
    let s = dp(50.0);
    let row_width = rpx(dp(250.0));
    let l = lay(
        &row(
            1,
            vec![
                cont(2, s, s).m(M::weight(1.0, true)),
                cont(3, Dp(s.0 * 2.0), Dp(s.0 * 2.0)),
            ],
        ),
        constrained(0, row_width, 0, INF),
        D,
        LayoutDirection::Ltr,
    );
    assert_eq!(l.size(1).width, SCREEN.0.min(row_width));
}

#[test]
fn test_row_with_no_weight_children_respects_min_width_constraint() {
    let row_width = rpx(dp(250.0));
    let l = lay(
        &row(1, two_spacers(dp(50.0))),
        constrained(row_width, INF, 0, INF),
        D,
        LayoutDirection::Ltr,
    );
    assert_eq!(l.size(1).width, row_width);
}

#[test]
fn test_row_with_max_cross_axis_size_respects_max_height_constraint() {
    let row_height = rpx(dp(250.0));
    let l = lay(
        &row(1, two_spacers(dp(50.0))).m(M::fill_max_height(1.0)),
        constrained(0, INF, 0, row_height),
        D,
        LayoutDirection::Ltr,
    );
    assert_eq!(l.size(1).height, SCREEN.1.min(row_height));
}

#[test]
fn test_row_with_min_cross_axis_size_respects_min_height_constraint() {
    let row_height = rpx(dp(150.0));
    let l = lay(
        &row(1, two_spacers(dp(50.0))),
        constrained(0, INF, row_height, INF),
        D,
        LayoutDirection::Ltr,
    );
    assert_eq!(l.size(1).height, row_height);
}

#[test]
fn test_row_with_min_main_axis_size() {
    let s = dp(50.0);
    let size = rpx(s);
    let row_width = rpx(dp(250.0));
    let l = lay(
        &row(1, vec![cont(2, s, s).m(M::weight(1.0, true))])
            .m(M::width_intrinsic(IntrinsicSize::Max)),
        constrained(row_width, INF, 0, INF),
        D,
        LayoutDirection::Ltr,
    );
    assert_eq!(l.size(1), sz(row_width, size));
    assert_eq!(l.size(2), sz(row_width, size));
}

#[test]
fn test_row_measures_children_correctly_when_measured_with_infinite_width() {
    let row_min = rpx(dp(100.0));
    let child = rpx(dp(30.0));
    let l = lay(
        &row(
            1,
            vec![
                leaf(2, child, 0),
                leaf(3, child, 0),
                leaf(4, 0, 0).m(M::weight(1.0, true)),
            ],
        ),
        Constraints::new(row_min, INF, 0, INF),
        D,
        LayoutDirection::Ltr,
    );
    assert_eq!(l.constraints_of(2), Constraints::new(0, INF, 0, INF));
    assert_eq!(l.constraints_of(3), Constraints::new(0, INF, 0, INF));
    let c = l.constraints_of(4);
    assert_eq!(c.min_width, row_min - child * 2);
    assert_eq!(c.max_width, row_min - child * 2);
}

#[test]
fn test_row_protects_against_overflow() {
    let l = lay(
        &row_with(
            1,
            Arrangement::SpacedBy(Dp(0.5)),
            Vertical::Top,
            vec![leaf(2, 0, 0)],
        ),
        Constraints::new(0, INF, 0, INF),
        D,
        LayoutDirection::Ltr,
    );
    assert_eq!(l.constraints_of(2), Constraints::new(0, INF, 0, INF));
}

#[test]
fn test_row_measures_no_weight_children_correctly() {
    let (aw, cw, ah, ch) = (dp(100.0), dp(50.0), dp(200.0), dp(100.0));
    let l = lay(
        &row(
            1,
            vec![leaf(2, rpx(cw), rpx(ch)), leaf(3, rpx(cw), rpx(ch))],
        ),
        Constraints::fixed(rpx(aw), rpx(ah)),
        D,
        LayoutDirection::Ltr,
    );
    assert_eq!(
        l.constraints_of(2),
        Constraints::new(0, rpx(aw), 0, rpx(ah))
    );
    assert_eq!(
        l.constraints_of(3),
        Constraints::new(0, rpx(aw) - rpx(cw), 0, rpx(ah))
    );
}

#[test]
fn test_column_measures_no_weight_children_correctly() {
    let (aw, cw, ah, ch) = (dp(200.0), dp(100.0), dp(100.0), dp(50.0));
    let l = lay(
        &column(
            1,
            vec![leaf(2, rpx(cw), rpx(ch)), leaf(3, rpx(cw), rpx(ch))],
        ),
        Constraints::fixed(rpx(aw), rpx(ah)),
        D,
        LayoutDirection::Ltr,
    );
    assert_eq!(
        l.constraints_of(2),
        Constraints::new(0, rpx(aw), 0, rpx(ah))
    );
    assert_eq!(
        l.constraints_of(3),
        Constraints::new(0, rpx(aw), 0, rpx(ah) - rpx(ch))
    );
}

#[test]
fn test_row_does_not_expand_when_weight_children_do_not_fill() {
    let l = show(&row(
        1,
        vec![
            boxed(2, vec![])
                .m(M::weight(1.0, false))
                .m(M::size(dp(10.0))),
        ],
    ));
    assert_eq!(l.size(1).width, 10);
}

#[test]
fn test_column_does_not_expand_when_weight_children_do_not_fill() {
    let l = show(&column(
        1,
        vec![
            boxed(2, vec![])
                .m(M::weight(1.0, false))
                .m(M::size(dp(10.0))),
        ],
    ));
    assert_eq!(l.size(1).height, 10);
}

#[test]
fn test_row_includes_spacing_with_weight_children() {
    let (row_width, space) = (40, 8);
    let l = show(
        &row_with(
            1,
            Arrangement::SpacedBy(dp(space as f32)),
            Vertical::Top,
            vec![
                boxed(2, vec![]).m(M::weight(1.0, true)),
                boxed(3, vec![]).m(M::weight(1.0, true)),
            ],
        )
        .m(M::width_in(Dp::UNSPECIFIED, dp(row_width as f32))),
    );
    assert_eq!(l.size(2).width, (row_width - space) / 2);
    assert_eq!(l.pos(2).0, 0);
    assert_eq!(l.size(3).width, (row_width - space) / 2);
    assert_eq!(l.pos(3).0, (row_width - space) / 2 + space);
}

#[test]
fn test_column_includes_spacing_with_weight_children() {
    let (height, space) = (40, 8);
    let l = show(
        &column_with(
            1,
            Arrangement::SpacedBy(dp(space as f32)),
            Horizontal::Start,
            vec![
                boxed(2, vec![]).m(M::weight(1.0, true)),
                boxed(3, vec![]).m(M::weight(1.0, true)),
            ],
        )
        .m(M::height_in(Dp::UNSPECIFIED, dp(height as f32))),
    );
    assert_eq!(l.size(2).height, (height - space) / 2);
    assert_eq!(l.pos(3).1, (height - space) / 2 + space);
}

/// Disposiciones de `testRow_with*Arrangement`: tres hijos de 50 dp en una
/// fila `fillMaxWidth()`.
fn arranged_row(arrangement: Arrangement, dir: LayoutDirection) -> (Laid, i32) {
    let s = dp(50.0);
    let l = lay(
        &row_with(
            1,
            arrangement,
            Vertical::Top,
            vec![cont(2, s, s), cont(3, s, s), cont(4, s, s)],
        )
        .m(M::fill_max_width(1.0)),
        screen(),
        D,
        dir,
    );
    (l, rpx(s))
}

fn xs(l: &Laid) -> [i32; 3] {
    [
        in_parent(l, 2, 1).0,
        in_parent(l, 3, 1).0,
        in_parent(l, 4, 1).0,
    ]
}

#[test]
fn test_row_with_start_arrangement() {
    let (l, size) = arranged_row(Arrangement::Start, LayoutDirection::Ltr);
    assert_eq!(xs(&l), [0, size, size * 2]);
}

#[test]
fn test_row_with_end_arrangement() {
    let (l, size) = arranged_row(Arrangement::End, LayoutDirection::Ltr);
    let w = SCREEN.0;
    assert_eq!(xs(&l), [w - size * 3, w - size * 2, w - size]);
}

#[test]
fn test_row_with_center_arrangement() {
    let (l, size) = arranged_row(Arrangement::Center, LayoutDirection::Ltr);
    let extra = (SCREEN.0 - size * 3) as f32;
    let s = size as f32;
    assert_eq!(
        xs(&l),
        [
            (extra / 2.0).round() as i32,
            (extra / 2.0 + s).round() as i32,
            (extra / 2.0 + s * 2.0).round() as i32
        ]
    );
}

#[test]
fn test_row_with_space_evenly_arrangement() {
    let (l, size) = arranged_row(Arrangement::SpaceEvenly, LayoutDirection::Ltr);
    let gap = (SCREEN.0 - size * 3) as f32 / 4.0;
    let s = size as f32;
    assert_eq!(
        xs(&l),
        [
            gap.round() as i32,
            (s + gap * 2.0).round() as i32,
            (s * 2.0 + gap * 3.0).round() as i32
        ]
    );
}

#[test]
fn test_row_with_space_between_arrangement_single_item() {
    let s = dp(50.0);
    let l = show(
        &row_with(
            1,
            Arrangement::SpaceBetween,
            Vertical::Top,
            vec![cont(2, s, s)],
        )
        .m(M::fill_max_width(1.0)),
    );
    assert_eq!(in_parent(&l, 2, 1), (0, 0));
}

#[test]
fn test_row_with_space_between_arrangement_multiple_items() {
    let (l, size) = arranged_row(Arrangement::SpaceBetween, LayoutDirection::Ltr);
    let gap = (SCREEN.0 - size * 3) as f32 / 2.0;
    let s = size as f32;
    assert_eq!(
        xs(&l),
        [
            0,
            (gap + s).round() as i32,
            (gap * 2.0 + s * 2.0).round() as i32
        ]
    );
}

#[test]
fn test_row_with_space_around_arrangement() {
    let (l, size) = arranged_row(Arrangement::SpaceAround, LayoutDirection::Ltr);
    let gap = (SCREEN.0 - size * 3) as f32 / 3.0;
    let s = size as f32;
    assert_eq!(
        xs(&l),
        [
            (gap / 2.0).round() as i32,
            ((gap * 3.0) / 2.0 + s).round() as i32,
            ((gap * 5.0) / 2.0 + s * 2.0).round() as i32
        ]
    );
}

#[test]
fn test_row_rtl_arrangement_start() {
    let (l, size) = arranged_row(Arrangement::Start, LayoutDirection::Rtl);
    let w = SCREEN.0;
    assert_eq!(xs(&l), [w - size, w - size * 2, w - size * 3]);
}

#[test]
fn test_row_rtl_arrangement_end() {
    let (l, size) = arranged_row(Arrangement::End, LayoutDirection::Rtl);
    assert_eq!(xs(&l), [size * 2, size, 0]);
}

#[test]
fn test_row_rtl_arrangement_center() {
    let (l, size) = arranged_row(Arrangement::Center, LayoutDirection::Rtl);
    let extra = (SCREEN.0 - size * 3) as f32;
    let s = size as f32;
    let w = SCREEN.0 as f32;
    assert_eq!(
        xs(&l),
        [
            (w - extra / 2.0 - s).round() as i32,
            (w - extra / 2.0 - s * 2.0).round() as i32,
            (w - extra / 2.0 - s * 3.0).round() as i32
        ]
    );
}

#[test]
fn test_row_rtl_arrangement_space_between_multiple_items() {
    let (l, size) = arranged_row(Arrangement::SpaceBetween, LayoutDirection::Rtl);
    let gap = (SCREEN.0 - size * 3) as f32 / 2.0;
    let s = size as f32;
    let w = SCREEN.0 as f32;
    assert_eq!(
        xs(&l),
        [
            (w - s).round() as i32,
            (w - gap - s * 2.0).round() as i32,
            0
        ]
    );
}

#[test]
fn test_row_absolute_arrangement_left_and_right() {
    for dir in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
        let (l, size) = arranged_row(Arrangement::AbsoluteLeft, dir);
        assert_eq!(xs(&l), [0, size, size * 2], "{dir:?}");
        let (l, size) = arranged_row(Arrangement::AbsoluteRight, dir);
        let w = SCREEN.0;
        assert_eq!(xs(&l), [w - size * 3, w - size * 2, w - size], "{dir:?}");
    }
}

#[test]
fn test_row_absolute_arrangement_center_and_space_evenly() {
    for dir in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
        let (l, size) = arranged_row(Arrangement::AbsoluteCenter, dir);
        let extra = (SCREEN.0 - size * 3) as f32;
        let s = size as f32;
        assert_eq!(
            xs(&l),
            [
                (extra / 2.0).round() as i32,
                (extra / 2.0 + s).round() as i32,
                (extra / 2.0 + s * 2.0).round() as i32
            ]
        );
        let (l, _) = arranged_row(Arrangement::AbsoluteSpaceEvenly, dir);
        let gap = extra / 4.0;
        assert_eq!(
            xs(&l),
            [
                gap.round() as i32,
                (s + gap * 2.0).round() as i32,
                (s * 2.0 + gap * 3.0).round() as i32
            ]
        );
    }
}

/// `testRow_withSpacedByArrangement*`: hijos `requiredSize(20 px)` y `size`.
#[test]
fn test_row_with_spaced_by_arrangement() {
    let (space, size) = (10.0, 20.0);
    let l = show(&column(
        9,
        vec![row_with(
            1,
            Arrangement::SpacedBy(dp(space)),
            Vertical::Top,
            vec![
                boxed(2, vec![]).m(M::required_size(dp(size))),
                boxed(3, vec![]).m(M::required_size(dp(size))),
            ],
        )],
    ));
    assert_eq!(l.size(1).width, (size * 2.0 + space).round() as i32);
    assert_eq!(in_parent(&l, 2, 1).0, 0);
    assert_eq!(in_parent(&l, 3, 1).0, (size + space) as i32);
}

#[test]
fn test_row_with_spaced_by_aligned_arrangement() {
    let (space, size, row_size) = (10.0, 20.0, 50);
    let l = show(&column(
        9,
        vec![
            row_with(
                1,
                Arrangement::SpacedByHorizontal(dp(space), Horizontal::End),
                Vertical::Top,
                vec![
                    boxed(2, vec![]).m(M::required_size(dp(size))),
                    boxed(3, vec![]).m(M::required_size(dp(size))),
                ],
            )
            .m(M::required_size(dp(row_size as f32))),
        ],
    ));
    assert_eq!(l.size(1).width, row_size);
    assert_eq!(
        in_parent(&l, 2, 1).0,
        (row_size as f32 - space - size * 2.0) as i32
    );
    assert_eq!(in_parent(&l, 3, 1).0, (row_size as f32 - size) as i32);
}

fn insufficient_space(dir: LayoutDirection) -> Laid {
    let (space, size, row_size) = (15.0, 20.0, 50.0);
    lay(
        &column(
            9,
            vec![
                row_with(
                    1,
                    Arrangement::SpacedBy(dp(space)),
                    Vertical::Top,
                    vec![
                        boxed(2, vec![]).m(M::size(dp(size))),
                        boxed(3, vec![]).m(M::size(dp(size))),
                        boxed(4, vec![]).m(M::size(dp(size))),
                    ],
                )
                .m(M::required_size(dp(row_size))),
            ],
        ),
        screen(),
        D,
        dir,
    )
}

#[test]
fn test_row_with_spaced_by_arrangement_insufficient_space() {
    let l = insufficient_space(LayoutDirection::Ltr);
    assert_eq!(l.size(1).width, 50);
    assert_eq!((in_parent(&l, 2, 1).0, l.size(2).width), (0, 20));
    assert_eq!((in_parent(&l, 3, 1).0, l.size(3).width), (35, 15));
    assert_eq!((in_parent(&l, 4, 1).0, l.size(4).width), (50, 0));
}

#[test]
fn test_row_with_spaced_by_arrangement_insufficient_space_rtl() {
    let l = insufficient_space(LayoutDirection::Rtl);
    assert_eq!(l.size(1).width, 50);
    assert_eq!((in_parent(&l, 2, 1).0, l.size(2).width), (30, 20));
    assert_eq!((in_parent(&l, 3, 1).0, l.size(3).width), (0, 15));
    assert_eq!((in_parent(&l, 4, 1).0, l.size(4).width), (0, 0));
}

#[test]
fn test_row_with_aligned_arrangement() {
    let (size, row_size) = (20.0, 50.0);
    let l = show(&column(
        9,
        vec![
            row_with(
                1,
                Arrangement::AlignedHorizontal(Horizontal::End),
                Vertical::Top,
                vec![
                    boxed(2, vec![]).m(M::size(dp(size))),
                    boxed(3, vec![]).m(M::size(dp(size))),
                ],
            )
            .m(M::required_size(dp(row_size))),
        ],
    ));
    assert_eq!(in_parent(&l, 2, 1).0, (row_size - size * 2.0) as i32);
    assert_eq!(in_parent(&l, 3, 1).0, (row_size - size) as i32);
}

#[test]
fn test_row_with_spaced_by_arrangement_rtl() {
    let (space, buffer, size) = (10.0, 15.0, 20.0);
    let l = show_rtl(&column(
        9,
        vec![
            row_with(
                1,
                Arrangement::SpacedBy(dp(space)),
                Vertical::Top,
                vec![
                    boxed(2, vec![]).m(M::required_size(dp(size))),
                    boxed(3, vec![]).m(M::required_size(dp(size))),
                ],
            )
            .m(M::required_width(Dp(dp(size).0 * 2.0
                + dp(space).0
                + dp(buffer).0))),
        ],
    ));
    assert_eq!(in_parent(&l, 2, 1).0, (size + space + buffer) as i32);
    assert_eq!(in_parent(&l, 3, 1).0, buffer as i32);
}

#[test]
fn test_column_with_spaced_by_arrangement_and_alignment() {
    let (space, size, col_size) = (10.0, 20.0, 50);
    let l = show(&row(
        9,
        vec![
            column_with(
                1,
                Arrangement::SpacedByVertical(dp(space), Vertical::Bottom),
                Horizontal::Start,
                vec![
                    boxed(2, vec![]).m(M::required_size(dp(size))),
                    boxed(3, vec![]).m(M::required_size(dp(size))),
                ],
            )
            .m(M::required_size(dp(col_size as f32))),
        ],
    ));
    assert_eq!(
        in_parent(&l, 2, 1).1,
        (col_size as f32 - space - size * 2.0) as i32
    );
    assert_eq!(in_parent(&l, 3, 1).1, (col_size as f32 - size) as i32);
}

#[test]
fn test_row_does_not_use_min_constraints_on_children() {
    let (size, child) = (rpx(dp(50.0)), rpx(dp(30.0)));
    let l = lay(
        &row(1, vec![spacer(2).m(M::size(dp(child as f32)))]).m(M::size(dp(size as f32))),
        Constraints::fixed(SCREEN.0, SCREEN.1),
        D,
        LayoutDirection::Ltr,
    );
    assert_eq!(l.size(2), sz(child, child));
}

#[test]
fn test_column_does_not_use_min_constraints_on_children() {
    let (size, child) = (rpx(dp(50.0)), rpx(dp(30.0)));
    let l = lay(
        &column(1, vec![spacer(2).m(M::size(dp(child as f32)))]).m(M::size(dp(size as f32))),
        Constraints::fixed(SCREEN.0, SCREEN.1),
        D,
        LayoutDirection::Ltr,
    );
    assert_eq!(l.size(2), sz(child, child));
}

#[test]
fn test_row_column_modifiers_chain_left_most_wins() {
    let column_height = 24;
    let l = show(&boxed(
        9,
        vec![
            column(
                1,
                vec![
                    leaf(2, 0, 0)
                        .m(M::weight(2.0, true))
                        .m(M::weight(1.0, true)),
                    leaf(3, 0, 0).m(M::weight(1.0, true)),
                ],
            )
            .m(M::height(dp(column_height as f32))),
        ],
    ));
    assert_eq!(l.size(2).height, column_height * 2 / 3);
}

/// Adaptado: el original usa `alignBy { lambda }`; aquí las líneas base.
#[test]
fn test_align_by_modifiers_chain_left_most_wins() {
    let l = show(&row(
        1,
        vec![
            baseline_leaf(2, 10, 30, 10, 20),
            baseline_leaf(3, 10, 30, 2, 25)
                .m(M::AlignBy(BaselineLine::Last))
                .m(M::AlignBy(BaselineLine::First)),
            baseline_leaf(4, 10, 30, 5, 5).m(M::AlignBy(BaselineLine::Last)),
        ],
    ));
    // Gana LastBaseline (el más externo): 25 frente a 5.
    assert_eq!(l.pos(3).1, 0);
    assert_eq!(l.pos(4).1, 20);
}

/// `testRow_withNoWeightChildren_hasCorrectIntrinsicMeasurements`.
#[test]
fn test_row_with_no_weight_children_has_correct_intrinsic_measurements() {
    let w50 = rpx(dp(50.0));
    let h40 = rpx(dp(40.0));
    let ar = || leaf(2, 0, 0).m(M::aspect_ratio(2.0, false));
    let fixed = || leaf(3, w50, h40);
    let variants = vec![
        row(1, vec![ar(), fixed()]),
        row(1, vec![ar(), fixed()]).m(M::fill_max_width(1.0)),
        row(
            1,
            vec![
                ar().m(M::align(Vertical::Top)),
                fixed().m(M::align(Vertical::CenterVertically)),
            ],
        ),
        row(1, vec![ar().m(M::AlignByBaseline), fixed()]),
        row_with(
            1,
            Arrangement::Center,
            Vertical::Top,
            vec![
                leaf(2, 0, 0)
                    .m(M::align(Vertical::CenterVertically))
                    .m(M::aspect_ratio(2.0, false)),
                fixed().m(M::align(Vertical::CenterVertically)),
            ],
        )
        .m(M::fill_max_width(1.0)),
        row_with(
            1,
            Arrangement::End,
            Vertical::Top,
            vec![
                ar().m(M::align(Vertical::Bottom)),
                fixed().m(M::align(Vertical::Bottom)),
            ],
        )
        .m(M::fill_max_width(1.0)),
        row_with(
            1,
            Arrangement::SpaceAround,
            Vertical::Top,
            vec![
                leaf(2, 0, 0)
                    .m(M::fill_max_height(1.0))
                    .m(M::aspect_ratio(2.0, false)),
                fixed().m(M::fill_max_height(1.0)),
            ],
        )
        .m(M::fill_max_width(1.0)),
        row_with(
            1,
            Arrangement::SpaceBetween,
            Vertical::Top,
            vec![ar(), fixed()],
        )
        .m(M::fill_max_width(1.0)),
        row_with(
            1,
            Arrangement::SpaceEvenly,
            Vertical::Top,
            vec![ar(), fixed()],
        )
        .m(M::fill_max_width(1.0)),
    ];
    for v in &variants {
        let mut i = intrinsics(v);
        let d25 = rpx(dp(25.0));
        let d70 = rpx(dp(70.0));
        assert_eq!(i.min_width(0), w50);
        assert_eq!(i.min_width(d25), d25 * 2 + w50);
        assert_eq!(i.min_width(INF), w50);
        assert_eq!(i.min_height(0), h40);
        assert_eq!(i.min_height(d70), h40);
        assert_eq!(i.min_height(INF), h40);
        assert_eq!(i.max_width(0), w50);
        assert_eq!(i.max_width(d25), d25 * 2 + w50);
        assert_eq!(i.max_width(INF), w50);
        assert_eq!(i.max_height(0), h40);
        assert_eq!(i.max_height(d70), h40);
        assert_eq!(i.max_height(INF), h40);
    }
}

#[test]
fn test_row_with_no_items_has_correct_intrinsic_measurements() {
    let variants = vec![
        row_with(1, Arrangement::SpacedBy(Dp(48.0)), Vertical::Top, vec![])
            .m(M::width_intrinsic(IntrinsicSize::Max))
            .m(M::height_intrinsic(IntrinsicSize::Max)),
        row_with(1, Arrangement::SpacedBy(Dp(48.0)), Vertical::Top, vec![])
            .m(M::width_intrinsic(IntrinsicSize::Min))
            .m(M::height_intrinsic(IntrinsicSize::Min)),
        column_with(
            1,
            Arrangement::SpacedBy(Dp(48.0)),
            Horizontal::Start,
            vec![],
        )
        .m(M::width_intrinsic(IntrinsicSize::Max))
        .m(M::height_intrinsic(IntrinsicSize::Max)),
        column_with(
            1,
            Arrangement::SpacedBy(Dp(48.0)),
            Horizontal::Start,
            vec![],
        )
        .m(M::width_intrinsic(IntrinsicSize::Min))
        .m(M::height_intrinsic(IntrinsicSize::Min)),
    ];
    for v in &variants {
        let mut i = intrinsics(v);
        assert_eq!(i.min_width(0), 0);
        assert_eq!(i.min_height(0), 0);
        assert_eq!(i.max_width(0), 0);
        assert_eq!(i.max_height(0), 0);
    }
}

#[test]
fn test_row_with_arrangement_spacing() {
    let spacing = rpx(dp(20.0));
    let size = rpx(dp(30.0));
    let r = row_with(
        1,
        Arrangement::SpacedBy(dp(20.0)),
        Vertical::Top,
        vec![
            leaf(2, size, size),
            leaf(3, size, size),
            leaf(4, size, size),
        ],
    );
    let mut i = intrinsics(&r);
    assert_eq!(i.min_width(INF), size * 3 + spacing * 2);
    assert_eq!(i.max_width(INF), size * 3 + spacing * 2);
    let mut c = intrinsics(&column_with(
        1,
        Arrangement::SpacedBy(dp(20.0)),
        Horizontal::Start,
        vec![
            leaf(2, size, size),
            leaf(3, size, size),
            leaf(4, size, size),
        ],
    ));
    assert_eq!(c.min_height(INF), size * 3 + spacing * 2);
    assert_eq!(c.max_height(INF), size * 3 + spacing * 2);
}

#[test]
fn test_column_rtl_gravity_start() {
    let size_dp = dp(35.0);
    let size = rpx(size_dp);
    let double = Dp(size_dp.0 * 2.0);
    let l = show_rtl(
        &column(
            1,
            vec![
                boxed(2, vec![]).m(M::size(size_dp)),
                boxed(3, vec![]).m(M::size(double)),
            ],
        )
        .m(M::fill_max_width(1.0)),
    );
    assert_eq!(l.pos(2), (SCREEN.0 - size, 0));
    assert_eq!(
        l.pos(3),
        ((SCREEN.0 as f32 - to_px(double, D)).round() as i32, size)
    );
}

#[test]
fn test_column_rtl_gravity_end() {
    let size_dp = dp(50.0);
    let size = rpx(size_dp);
    let l = show_rtl(
        &column(
            1,
            vec![
                boxed(2, vec![])
                    .m(M::size(size_dp))
                    .m(M::align(Horizontal::End)),
                boxed(3, vec![])
                    .m(M::size(Dp(size_dp.0 * 2.0)))
                    .m(M::align(Horizontal::End)),
            ],
        )
        .m(M::fill_max_width(1.0)),
    );
    assert_eq!(l.pos(2), (0, 0));
    assert_eq!(l.pos(3), (0, size));
}

/// El `Modifier.align(Alignment.End)` de `ColumnScope` aplicado a un hijo de
/// Row: la fila lo usa en su eje transversal (abajo).
#[test]
fn test_row_with_column_align_modifier_uses_correct_cross_axis_size() {
    let (child_w, child_h, row_h) = (dp(20.0), dp(50.0), dp(100.0));
    let l = show(&column(
        1,
        vec![
            row(
                2,
                vec![
                    boxed(3, vec![])
                        .m(M::align(Horizontal::End))
                        .m(M::size_wh(child_w, child_h)),
                ],
            )
            .m(M::height(row_h)),
        ],
    ));
    let expected_y = (to_px(row_h, D) - to_px(child_h, D)).round() as i32;
    assert_eq!(l.pos(3), (0, expected_y));
}

#[test]
fn test_column_with_row_align_modifier_uses_correct_cross_axis_size() {
    let (child_w, child_h, col_w) = (dp(50.0), dp(20.0), dp(100.0));
    let l = show(&row(
        1,
        vec![
            column(
                2,
                vec![
                    boxed(3, vec![])
                        .m(M::align(Vertical::Bottom))
                        .m(M::size_wh(child_w, child_h)),
                ],
            )
            .m(M::width(col_w)),
        ],
    ));
    let expected_x = (to_px(col_w, D) - to_px(child_w, D)).round() as i32;
    assert_eq!(l.pos(3), (expected_x, 0));
}
