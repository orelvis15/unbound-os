//! Pruebas portadas de `SizeTest.kt` y `SpacerTest.kt` (androidx compose
//! foundation-layout 1.13.0, `src/androidDeviceTest`, Apache-2.0). Las de
//! recomposición, igualdad de modificadores e inspección no se portan.

mod common;

use common::dsl::*;
use common::fixture::NodeSpec;
use unbound_ui_layout::{
    Alignment, Constraints, Dp, Horizontal, LayoutDirection, LayoutModifier as M, Vertical,
};

const D: f32 = DENSITY;

fn dp(px_value: f32) -> Dp {
    to_dp(px_value, D)
}

fn rpx(v: Dp) -> i32 {
    px(v, D)
}

const U: Dp = Dp::UNSPECIFIED;

#[test]
fn test_preferred_size_with_width_size_modifiers() {
    let s = dp(50.0);
    let size = rpx(s);
    let d = Dp(s.0 * 2.0);
    let l = show(&column(
        1,
        vec![
            leaf(2, 0, 0).m(M::width_in(s, d)).m(M::height(s)),
            leaf(3, 0, 0).m(M::width_in(U, d)).m(M::height(s)),
            leaf(4, 0, 0).m(M::width_in(s, U)).m(M::height(s)),
            leaf(5, 0, 0)
                .m(M::width_in(U, s))
                .m(M::width_in(d, U))
                .m(M::height(s)),
            leaf(6, 0, 0)
                .m(M::width_in(d, U))
                .m(M::width_in(U, s))
                .m(M::height(s)),
            leaf(7, 0, 0).m(M::size(s)),
        ],
    ));
    assert_eq!((l.size(2), l.pos(2)), (sz(size, size), (0, 0)));
    assert_eq!((l.size(3), l.pos(3)), (sz(0, size), (0, size)));
    assert_eq!((l.size(4), l.pos(4)), (sz(size, size), (0, size * 2)));
    assert_eq!((l.size(5), l.pos(5)), (sz(size, size), (0, size * 3)));
    assert_eq!((l.size(6), l.pos(6)), (sz(rpx(d), size), (0, size * 4)));
    assert_eq!((l.size(7), l.pos(7)), (sz(size, size), (0, size * 5)));
}

#[test]
fn test_preferred_size_with_height_size_modifiers() {
    let s = dp(10.0);
    let size = rpx(s);
    let d = Dp(s.0 * 2.0);
    let l = show(&row(
        1,
        vec![
            leaf(2, 0, 0).m(M::height_in(s, d)).m(M::width(s)),
            leaf(3, 0, 0).m(M::height_in(U, d)).m(M::width(s)),
            leaf(4, 0, 0).m(M::height_in(s, U)).m(M::width(s)),
            leaf(5, 0, 0)
                .m(M::height_in(U, s))
                .m(M::height_in(d, U))
                .m(M::width(s)),
            leaf(6, 0, 0)
                .m(M::height_in(d, U))
                .m(M::height_in(U, s))
                .m(M::width(s)),
            leaf(7, 0, 0).m(M::height(s)).m(M::width(s)),
        ],
    ));
    assert_eq!((l.size(2), l.pos(2)), (sz(size, size), (0, 0)));
    assert_eq!((l.size(3), l.pos(3)), (sz(size, 0), (size, 0)));
    assert_eq!((l.size(4), l.pos(4)), (sz(size, size), (size * 2, 0)));
    assert_eq!((l.size(5), l.pos(5)), (sz(size, size), (size * 3, 0)));
    assert_eq!((l.size(6), l.pos(6)), (sz(size, rpx(d)), (size * 4, 0)));
    assert_eq!((l.size(7), l.pos(7)), (sz(size, size), (size * 5, 0)));
}

#[test]
fn test_preferred_size_modifiers_respect_max_constraint() {
    let s = dp(100.0);
    let size = rpx(s);
    let l = show(
        &boxed(
            1,
            vec![
                boxed(2, vec![leaf(3, 0, 0).m(M::fill_max_size(1.0))])
                    .m(M::width(Dp(s.0 * 2.0)))
                    .m(M::height(Dp(s.0 * 3.0))),
            ],
        )
        .m(M::size(s)),
    );
    assert_eq!(l.size(2), sz(size, size));
    assert_eq!(l.size(3), sz(size, size));
    assert_eq!(l.pos(3), (0, 0));
}

#[test]
fn test_max_modifiers_with_infinite_value() {
    let s = dp(20.0);
    let size = rpx(s);
    let inf = Dp::INFINITY;
    let l = show(&row(
        1,
        vec![
            boxed(2, vec![leaf(3, size, size)]).m(M::width_in(U, inf)),
            boxed(4, vec![leaf(5, size, size)]).m(M::height_in(U, inf)),
            leaf(6, 0, 0)
                .m(M::width(s))
                .m(M::height(s))
                .m(M::width_in(U, inf))
                .m(M::height_in(U, inf)),
            boxed(7, vec![leaf(8, size, size)]).m(M::size_in(U, U, inf, inf)),
        ],
    ));
    for k in [3, 5, 6, 8] {
        assert_eq!(l.size(k), sz(size, size), "nodo {k}");
    }
}

fn required_pair(first: Dp, second: Dp) -> Laid {
    show(
        &boxed(1, vec![])
            .m(M::wrap_content_size(Alignment::TopStart, false))
            .m(M::required_size(first))
            .m(M::required_size(second)),
    )
}

#[test]
fn test_size_smaller_in_larger() {
    let size = 64;
    let s = dp(size as f32);
    let l = required_pair(Dp(s.0 * 2.0), s);
    assert_eq!(l.size(1), sz(size, size));
    assert_eq!(l.pos(1), (size / 2, size / 2));
}

#[test]
fn test_size_smaller_box_in_larger_box() {
    let size = 64;
    let s = dp(size as f32);
    let l = show(
        &box_aligned(
            1,
            Alignment::TopStart,
            true,
            vec![boxed(2, vec![]).m(M::required_size(s))],
        )
        .m(M::wrap_content_size(Alignment::TopStart, false))
        .m(M::required_size(Dp(s.0 * 2.0))),
    );
    assert_eq!(l.size(2), sz(size, size));
    assert_eq!(l.pos(2), (size / 2, size / 2));
}

#[test]
fn test_size_larger_in_smaller() {
    let size = 64;
    let s = dp(size as f32);
    let l = required_pair(s, Dp(s.0 * 2.0));
    assert_eq!(l.size(1), sz(size * 2, size * 2));
    assert_eq!(l.pos(1), (-size / 2, -size / 2));
}

/// `assertConstraints(incoming, modifier, expected)`: restricciones que recibe
/// el contenido tras el modificador.
fn assert_constraints(incoming: Constraints, m: M, expected: Constraints) {
    let l = lay(&leaf(1, 0, 0).m(m), incoming, D, LayoutDirection::Ltr);
    assert_eq!(l.constraints_of(1), expected, "{m:?}");
}

fn c(min_w: i32, max_w: i32, min_h: i32, max_h: i32) -> Constraints {
    Constraints::new(min_w, max_w, min_h, max_h)
}

#[test]
fn test_measurement_constraints_preferred_satisfiable() {
    let inc = c(10, 30, 15, 35);
    assert_constraints(inc, M::width(dp(20.0)), c(20, 20, 15, 35));
    assert_constraints(inc, M::height(dp(20.0)), c(10, 30, 20, 20));
    assert_constraints(inc, M::size(dp(20.0)), c(20, 20, 20, 20));
    assert_constraints(inc, M::width_in(dp(20.0), dp(25.0)), c(20, 25, 15, 35));
    assert_constraints(inc, M::height_in(dp(20.0), dp(25.0)), c(10, 30, 20, 25));
    assert_constraints(
        inc,
        M::size_in(dp(20.0), dp(20.0), dp(25.0), dp(25.0)),
        c(20, 25, 20, 25),
    );
}

#[test]
fn test_measurement_constraints_preferred_unsatisfiable() {
    assert_constraints(c(20, 40, 15, 35), M::width(dp(15.0)), c(20, 20, 15, 35));
    assert_constraints(c(10, 30, 15, 35), M::height(dp(10.0)), c(10, 30, 15, 15));
    assert_constraints(c(10, 30, 15, 35), M::size(dp(40.0)), c(30, 30, 35, 35));
    assert_constraints(
        c(20, 30, 15, 35),
        M::width_in(dp(10.0), dp(15.0)),
        c(20, 20, 15, 35),
    );
    assert_constraints(
        c(10, 30, 15, 35),
        M::height_in(dp(5.0), dp(10.0)),
        c(10, 30, 15, 15),
    );
    assert_constraints(
        c(10, 30, 15, 35),
        M::size_in(dp(40.0), dp(50.0), dp(45.0), dp(55.0)),
        c(30, 30, 35, 35),
    );
}

#[test]
fn test_measurement_constraints_compulsory_satisfiable() {
    let inc = c(10, 30, 15, 35);
    assert_constraints(inc, M::required_width(dp(20.0)), c(20, 20, 15, 35));
    assert_constraints(inc, M::required_height(dp(20.0)), c(10, 30, 20, 20));
    assert_constraints(inc, M::required_size(dp(20.0)), c(20, 20, 20, 20));
    assert_constraints(
        inc,
        M::required_width_in(dp(20.0), dp(25.0)),
        c(20, 25, 15, 35),
    );
    assert_constraints(
        inc,
        M::required_height_in(dp(20.0), dp(25.0)),
        c(10, 30, 20, 25),
    );
    assert_constraints(
        inc,
        M::required_size_in(dp(20.0), dp(20.0), dp(25.0), dp(25.0)),
        c(20, 25, 20, 25),
    );
}

#[test]
fn test_measurement_constraints_compulsory_unsatisfiable() {
    assert_constraints(
        c(20, 40, 15, 35),
        M::required_width(dp(15.0)),
        c(15, 15, 15, 35),
    );
    assert_constraints(
        c(10, 30, 15, 35),
        M::required_height(dp(10.0)),
        c(10, 30, 10, 10),
    );
    assert_constraints(
        c(10, 30, 15, 35),
        M::required_size(dp(40.0)),
        c(40, 40, 40, 40),
    );
    assert_constraints(
        c(20, 30, 15, 35),
        M::required_width_in(dp(10.0), dp(15.0)),
        c(10, 15, 15, 35),
    );
    assert_constraints(
        c(10, 30, 15, 35),
        M::required_height_in(dp(5.0), dp(10.0)),
        c(10, 30, 5, 10),
    );
    assert_constraints(
        c(10, 30, 15, 35),
        M::required_size_in(dp(40.0), dp(50.0), dp(45.0), dp(55.0)),
        c(40, 45, 50, 55),
    );
    assert_constraints(
        c(10, 10, 10, 10),
        M::required_size_in(dp(20.0), dp(30.0), U, U),
        c(20, 20, 30, 30),
    );
    assert_constraints(
        c(40, 40, 40, 40),
        M::required_size_in(U, U, dp(20.0), dp(30.0)),
        c(20, 20, 30, 30),
    );
}

#[test]
fn test_default_min_size() {
    let l = show(
        &leaf(1, 0, 0)
            .m(M::wrap_content_size(Alignment::Center, false))
            .m(M::required_size_in(U, U, dp(30.0), dp(40.0)))
            .m(M::default_min_size(dp(10.0), dp(20.0))),
    );
    assert_eq!(l.constraints_of(1), c(10, 30, 20, 40));
    let l = show(
        &leaf(1, 0, 0)
            .m(M::required_size_in(
                dp(10.0),
                dp(20.0),
                dp(100.0),
                dp(110.0),
            ))
            .m(M::default_min_size(dp(50.0), dp(50.0))),
    );
    assert_eq!(l.constraints_of(1), c(10, 100, 20, 110));
    let l = show(
        &leaf(1, 0, 0)
            .m(M::required_size_in(
                dp(10.0),
                dp(20.0),
                dp(100.0),
                dp(110.0),
            ))
            .m(M::default_min_size(U, U)),
    );
    assert_eq!(l.constraints_of(1), c(10, 100, 20, 110));
}

#[test]
fn test_default_min_size_with_coercing_max_constraints() {
    let l = show(
        &leaf(1, 0, 0)
            .m(M::wrap_content_size(Alignment::Center, false))
            .m(M::required_size_in(U, U, dp(30.0), dp(40.0)))
            .m(M::default_min_size(dp(70.0), dp(80.0))),
    );
    assert_eq!(l.constraints_of(1), c(30, 30, 40, 40));
}

/// `Container(modifier) { Container(Modifier.aspectRatio(1f)) {} }`.
fn ar_container(m: M) -> NodeSpec {
    box_aligned(
        1,
        Alignment::Center,
        false,
        vec![leaf(2, 0, 0).m(M::aspect_ratio(1.0, false))],
    )
    .m(m)
}

/// `[(arg, minW, minH, maxW, maxH)]` con el mismo argumento para las cuatro
/// consultas, como en las pruebas `*_hasCorrectIntrinsicMeasurements`.
fn check_intrinsics(node: &NodeSpec, width_cases: &[(i32, i32)], height_cases: &[(i32, i32)]) {
    let mut i = intrinsics(node);
    for &(arg, expected) in width_cases {
        assert_eq!(i.min_width(arg), expected, "minIntrinsicWidth({arg})");
        assert_eq!(i.max_width(arg), expected, "maxIntrinsicWidth({arg})");
    }
    for &(arg, expected) in height_cases {
        assert_eq!(i.min_height(arg), expected, "minIntrinsicHeight({arg})");
        assert_eq!(i.max_height(arg), expected, "maxIntrinsicHeight({arg})");
    }
}

#[test]
fn test_min_width_modifier_has_correct_intrinsic_measurements() {
    check_intrinsics(
        &ar_container(M::width_in(dp(10.0), U)),
        &[(0, 10), (5, 10), (50, 50), (INF, 10)],
        &[(0, 0), (35, 35), (50, 50), (INF, 0)],
    );
}

#[test]
fn test_max_width_modifier_has_correct_intrinsic_measurements() {
    check_intrinsics(
        &ar_container(M::width_in(U, dp(20.0))),
        &[(0, 0), (15, 15), (50, 20), (INF, 0)],
        &[(0, 0), (15, 15), (50, 50), (INF, 0)],
    );
}

#[test]
fn test_min_height_modifier_has_correct_intrinsic_measurements() {
    check_intrinsics(
        &ar_container(M::height_in(dp(30.0), U)),
        &[(0, 0), (15, 15), (50, 50), (INF, 0)],
        &[(0, 30), (15, 30), (50, 50), (INF, 30)],
    );
}

#[test]
fn test_max_height_modifier_has_correct_intrinsic_measurements() {
    check_intrinsics(
        &ar_container(M::height_in(U, dp(40.0))),
        &[(0, 0), (15, 15), (50, 50), (INF, 0)],
        &[(0, 0), (15, 15), (50, 40), (INF, 0)],
    );
}

#[test]
fn test_width_modifier_has_correct_intrinsic_measurements() {
    check_intrinsics(
        &ar_container(M::width(dp(10.0))),
        &[(0, 10), (10, 10), (75, 10), (INF, 10)],
        &[(0, 0), (35, 35), (70, 70), (INF, 0)],
    );
}

#[test]
fn test_height_modifier_has_correct_intrinsic_measurements() {
    check_intrinsics(
        &ar_container(M::height(dp(10.0))),
        &[(0, 0), (15, 15), (75, 75), (INF, 0)],
        &[(0, 10), (35, 10), (70, 10), (INF, 10)],
    );
}

#[test]
fn test_width_height_modifiers_has_correct_intrinsic_measurements() {
    check_intrinsics(
        &ar_container(M::size_in(dp(10.0), dp(30.0), dp(20.0), dp(40.0))),
        &[(0, 10), (15, 15), (50, 20), (INF, 10)],
        &[(0, 30), (35, 35), (50, 40), (INF, 30)],
    );
}

#[test]
fn test_min_size_modifier_has_correct_intrinsic_measurements() {
    check_intrinsics(
        &ar_container(M::size_in(dp(20.0), dp(30.0), U, U)),
        &[(0, 20), (10, 20), (50, 50), (INF, 20)],
        &[(0, 30), (10, 30), (50, 50), (INF, 30)],
    );
}

#[test]
fn test_max_size_modifier_has_correct_intrinsic_measurements() {
    check_intrinsics(
        &ar_container(M::size_in(U, U, dp(40.0), dp(50.0))),
        &[(0, 0), (15, 15), (50, 40), (INF, 0)],
        &[(0, 0), (15, 15), (75, 50), (INF, 0)],
    );
}

#[test]
fn test_preferred_size_modifier_has_correct_intrinsic_measurements() {
    check_intrinsics(
        &ar_container(M::size_wh(dp(40.0), dp(50.0))),
        &[(0, 40), (35, 40), (75, 40), (INF, 40)],
        &[(0, 50), (35, 50), (70, 50), (INF, 50)],
    );
}

#[test]
fn test_default_min_size_modifier_has_correct_intrinsic_measurements() {
    // El original solo comprueba las mínimas.
    let n = ar_container(M::default_min_size(dp(40.0), dp(50.0)));
    let mut i = intrinsics(&n);
    for (arg, w) in [(0, 40), (35, 40), (55, 55), (INF, 40)] {
        assert_eq!(i.min_width(arg), w);
    }
    for (arg, h) in [(0, 50), (35, 50), (55, 55), (INF, 50)] {
        assert_eq!(i.min_height(arg), h);
    }
}

/// `calculateSizeFor(parentModifier, childModifier)`: `Box(parent) { Box(child) }`
/// en la raíz de la actividad (restricciones fijas de la pantalla).
fn size_for_in(parent: Option<M>, child: &[M]) -> unbound_ui_layout::Size {
    let mut n = boxed(2, vec![]);
    for m in child {
        n = n.m(*m);
    }
    let mut p = boxed(1, vec![n]);
    if let Some(m) = parent {
        p = p.m(m);
    }
    let l = lay(
        &p,
        Constraints::fixed(SCREEN.0, SCREEN.1),
        D,
        LayoutDirection::Ltr,
    );
    l.size(2)
}

/// Con el padre `Modifier.requiredSize(100 x 80)` de las pruebas de relleno.
fn size_for(child: &[M]) -> unbound_ui_layout::Size {
    size_for_in(Some(M::required_size_wh(dp(100.0), dp(80.0))), child)
}

#[test]
fn test_fill_modifier_correct_size() {
    let child = M::size_wh(dp(40.0), dp(30.0));
    assert_eq!(size_for(&[child]), sz(40, 30));
    assert_eq!(size_for(&[M::fill_max_width(1.0), child]), sz(100, 30));
    assert_eq!(size_for(&[M::fill_max_height(1.0), child]), sz(40, 80));
    assert_eq!(size_for(&[M::fill_max_size(1.0), child]), sz(100, 80));
}

#[test]
fn test_fractional_fill_modifier_correct_size_when_smaller_child() {
    let child = M::size_wh(dp(40.0), dp(30.0));
    assert_eq!(size_for(&[M::fill_max_width(0.5), child]), sz(50, 30));
    assert_eq!(size_for(&[M::fill_max_height(0.5), child]), sz(40, 40));
    assert_eq!(size_for(&[M::fill_max_size(0.5), child]), sz(50, 40));
}

#[test]
fn test_fractional_fill_modifier_correct_size_when_larger_child() {
    let child = M::size_wh(dp(70.0), dp(50.0));
    assert_eq!(size_for(&[M::fill_max_width(0.5), child]), sz(50, 50));
    assert_eq!(size_for(&[M::fill_max_height(0.5), child]), sz(70, 40));
    assert_eq!(size_for(&[M::fill_max_size(0.5), child]), sz(50, 40));
}

#[test]
fn test_fractional_fill_modifier_coerced() {
    let child = M::required_size_in(dp(40.0), dp(30.0), dp(60.0), dp(50.0));
    assert_eq!(
        size_for_in(None, &[child, M::fill_max_size(-0.1)]),
        sz(40, 30)
    );
    assert_eq!(
        size_for_in(None, &[child, M::fill_max_size(0.1)]),
        sz(40, 30)
    );
    assert_eq!(
        size_for_in(None, &[child, M::fill_max_size(1.2)]),
        sz(60, 50)
    );
}

/// `verifyIntrinsicMeasurements`: `Container(fill.aspectRatio(2f), 30 x 40)`.
#[test]
fn test_fill_modifier_no_change_intrinsic_measurements() {
    for m in [
        M::fill_max_width(1.0),
        M::fill_max_height(1.0),
        M::fill_max_size(1.0),
    ] {
        let n = leaf(1, rpx(dp(30.0)), rpx(dp(40.0)))
            .m(m)
            .m(M::aspect_ratio(2.0, false));
        let mut i = intrinsics(&n);
        assert_eq!(i.min_width(20), 40);
        assert_eq!(i.min_width(INF), 30);
        assert_eq!(i.max_width(20), 40);
        assert_eq!(i.max_width(INF), 30);
        assert_eq!(i.min_height(40), 20);
        assert_eq!(i.min_height(INF), 40);
        assert_eq!(i.max_height(40), 20);
        assert_eq!(i.max_height(INF), 40);
    }
}

#[test]
fn test_2d_wrap_content_size() {
    let size = rpx(Dp(50.0));
    let l = lay(
        &box_aligned(
            1,
            Alignment::Center,
            false,
            vec![
                leaf(2, 0, 0)
                    .m(M::fill_max_size(1.0))
                    .m(M::wrap_content_size(Alignment::BottomEnd, false))
                    .m(M::size(Dp(50.0))),
            ],
        ),
        Constraints::fixed(SCREEN.0, SCREEN.1),
        D,
        LayoutDirection::Ltr,
    );
    assert_eq!((l.size(1), l.pos(1)), (sz(SCREEN.0, SCREEN.1), (0, 0)));
    assert_eq!(l.size(2), sz(size, size));
    assert_eq!(l.pos(2), (SCREEN.0 - size, SCREEN.1 - size));
}

#[test]
fn test_1d_wrap_content_size() {
    let size = rpx(Dp(50.0));
    let l = lay(
        &box_aligned(
            1,
            Alignment::Center,
            false,
            vec![
                leaf(2, 0, 0)
                    .m(M::fill_max_size(1.0))
                    .m(M::wrap_content_width(Horizontal::End, false))
                    .m(M::width(Dp(50.0))),
            ],
        ),
        Constraints::fixed(SCREEN.0, SCREEN.1),
        D,
        LayoutDirection::Ltr,
    );
    assert_eq!(l.size(2), sz(size, SCREEN.1));
    assert_eq!(l.pos(2), (SCREEN.0 - size, 0));
}

#[test]
fn test_wrap_content_size_rtl() {
    let s = dp(200.0);
    let size = rpx(s);
    let wrapper = |key: u64, wrap: M| {
        boxed(key, vec![boxed(key + 1, vec![]).m(M::size(s))])
            .m(M::fill_max_size(1.0))
            .m(wrap)
    };
    let l = lay(
        &boxed(
            1,
            vec![
                wrapper(10, M::wrap_content_size(Alignment::TopStart, false)),
                wrapper(
                    20,
                    M::wrap_content_height(Vertical::CenterVertically, false),
                ),
                wrapper(30, M::wrap_content_size(Alignment::BottomEnd, false)),
            ],
        )
        .m(M::fill_max_size(1.0)),
        Constraints::fixed(SCREEN.0, SCREEN.1),
        D,
        LayoutDirection::Rtl,
    );
    assert_eq!(l.pos(11), (SCREEN.0 - size, 0));
    assert_eq!(l.pos(21), (SCREEN.0 - size, (SCREEN.1 - size) / 2));
    assert_eq!(l.pos(31), (0, SCREEN.1 - size));
}

#[test]
fn test_modifier_wraps_content() {
    let content = Dp(50.0);
    let l = show(&box_aligned(
        1,
        Alignment::Center,
        false,
        vec![box_aligned(
            2,
            Alignment::Center,
            false,
            vec![
                leaf(3, 0, 0)
                    .m(M::wrap_content_size(Alignment::TopStart, false))
                    .m(M::size(content)),
            ],
        )],
    ));
    assert_eq!(l.size(2), sz(rpx(content), rpx(content)));
}

#[test]
fn test_wrap_content_size_wraps_content_when_measured_with_infinite_constraints() {
    let size = rpx(Dp(50.0));
    let l = lay(
        &box_aligned(
            1,
            Alignment::Center,
            false,
            vec![
                leaf(2, 0, 0)
                    .m(M::wrap_content_size(Alignment::BottomEnd, false))
                    .m(M::size(Dp(50.0))),
            ],
        ),
        Constraints::new(0, INF, 0, INF),
        D,
        LayoutDirection::Ltr,
    );
    assert_eq!((l.size(1), l.pos(1)), (sz(size, size), (0, 0)));
    assert_eq!((l.size(2), l.pos(2)), (sz(size, size), (0, 0)));
}

#[test]
fn test_wrap_content_size_respects_min_constraints() {
    let size = rpx(Dp(50.0));
    let double = rpx(Dp(100.0));
    let l = lay(
        &leaf(1, 0, 0)
            .m(M::wrap_content_size(Alignment::Center, false))
            .m(M::size(Dp(50.0))),
        screen().constrain(Constraints::new(double, INF, double, INF)),
        D,
        LayoutDirection::Ltr,
    );
    assert_eq!(l.outer(1).width, double);
    assert_eq!(l.size(1), sz(size, size));
    let offset = ((double - size) as f32 / 2.0).round() as i32;
    assert_eq!(l.pos(1), (offset, offset));
}

#[test]
fn test_wrap_content_size_unbounded() {
    let (outer, inner) = (10.0, 20.0);
    let l = show(
        &boxed(
            1,
            vec![
                boxed(2, vec![])
                    .m(M::wrap_content_size(Alignment::BottomEnd, true))
                    .m(M::required_size(dp(inner))),
                boxed(3, vec![])
                    .m(M::wrap_content_width(Horizontal::End, true))
                    .m(M::required_size(dp(inner))),
                boxed(4, vec![])
                    .m(M::wrap_content_height(Vertical::Bottom, true))
                    .m(M::required_size(dp(inner))),
            ],
        )
        .m(M::required_size(dp(outer))),
    );
    assert_eq!(l.size(1).width, outer as i32);
    let o = l.pos(1);
    let d = (outer - inner) as i32;
    assert_eq!((l.pos(2).0 - o.0, l.pos(2).1 - o.1), (d, d));
    assert_eq!(l.pos(3).0 - o.0, d);
    assert_eq!(l.pos(4).1 - o.1, d);
}

#[test]
fn test_2d_aligned_modifier_has_correct_intrinsic_measurements() {
    let n = leaf(1, 0, 0)
        .m(M::wrap_content_size(Alignment::TopStart, false))
        .m(M::aspect_ratio(2.0, false));
    let (d25, d50) = (rpx(Dp(25.0)), rpx(Dp(50.0)));
    check_intrinsics(
        &n,
        &[(0, 0), (d25, d25 * 2), (INF, 0)],
        &[(d50, (d50 as f32 / 2.0).round() as i32), (INF, 0)],
    );
}

#[test]
fn test_1d_aligned_modifier_has_correct_intrinsic_measurements() {
    let n = leaf(1, 0, 0)
        .m(M::wrap_content_height(Vertical::CenterVertically, false))
        .m(M::aspect_ratio(2.0, false));
    let (d25, d50) = (rpx(Dp(25.0)), rpx(Dp(50.0)));
    check_intrinsics(
        &n,
        &[(0, 0), (d25, d25 * 2), (INF, 0)],
        &[(d50, (d50 as f32 / 2.0).round() as i32), (INF, 0)],
    );
}

#[test]
fn test_aligned_modifier_aligns_correctly_when_odd_dimensions_end_aligned() {
    let child = rpx(dp(1.0));
    let l = lay(
        &box_aligned(
            1,
            Alignment::Center,
            false,
            vec![
                leaf(2, 0, 0)
                    .m(M::fill_max_size(1.0))
                    .m(M::wrap_content_size(Alignment::BottomEnd, false))
                    .m(M::size(dp(1.0))),
            ],
        )
        .m(M::size(dp(100.0))),
        Constraints::new(0, INF, 0, INF),
        D,
        LayoutDirection::Ltr,
    );
    let parent = l.size(1);
    assert_eq!(l.size(2), sz(child, child));
    assert_eq!(l.pos(2), (parent.width - child, parent.height - child));
}

#[test]
fn test_intrinsic_measurements_not_queried_when_constraints_are_fixed() {
    use unbound_ui_layout::IntrinsicSize::{Max, Min};
    let cases = [
        (M::width_intrinsic(Min), M::width(Dp(1.0))),
        (M::width_intrinsic(Max), M::width(Dp(1.0))),
        (M::required_width_intrinsic(Min), M::width(Dp(1.0))),
        (M::required_width_intrinsic(Max), M::width(Dp(1.0))),
        (M::height_intrinsic(Min), M::height(Dp(1.0))),
        (M::height_intrinsic(Max), M::height(Dp(1.0))),
        (M::required_height_intrinsic(Min), M::height(Dp(1.0))),
        (M::required_height_intrinsic(Max), M::height(Dp(1.0))),
    ];
    for (outer, inner) in cases {
        let l = show(&boxed(1, vec![leaf(2, 0, 0).m(inner)]).m(outer));
        assert_eq!(l.intrinsic_calls, 0, "{outer:?}");
    }
}

#[test]
fn size_modifiers_do_not_cause_crashes_when_creating_constraints() {
    let i = Dp::INFINITY;
    for m in [
        M::size_in(Dp(-1.0), U, U, U),
        M::size_in(Dp(10.0), U, Dp(5.0), U),
        M::size_in(U, Dp(-1.0), U, U),
        M::size_in(U, Dp(10.0), U, Dp(5.0)),
        M::size_in(i, i, i, i),
        M::default_min_size(Dp(-1.0), Dp(-1.0)),
    ] {
        show(&boxed(1, vec![]).m(m));
    }
}

/// Adaptado de `requiredWidthChangesMinIntrinsicHeight` y compañía: en lugar
/// de una `Image` de 400 × 400 el contenido es un `aspectRatio(1f)`, que
/// también deriva su alto intrínseco del ancho que recibe.
#[test]
fn required_width_changes_min_and_max_intrinsic_height() {
    use unbound_ui_layout::IntrinsicSize::{Max, Min};
    for size in [Min, Max] {
        let l = show(
            &boxed(
                1,
                vec![
                    boxed(2, vec![leaf(3, 0, 0).m(M::aspect_ratio(1.0, false))])
                        .m(M::required_width(dp(10.0))),
                ],
            )
            .m(M::height_intrinsic(size)),
        );
        assert_eq!(l.size(1), sz(10, 10), "{size:?}");
    }
}

#[test]
fn required_height_changes_min_and_max_intrinsic_width() {
    use unbound_ui_layout::IntrinsicSize::{Max, Min};
    for size in [Min, Max] {
        let l = show(
            &boxed(
                1,
                vec![
                    boxed(2, vec![leaf(3, 0, 0).m(M::aspect_ratio(1.0, false))])
                        .m(M::required_height(dp(10.0))),
                ],
            )
            .m(M::width_intrinsic(size)),
        );
        assert_eq!(l.size(1), sz(10, 10), "{size:?}");
    }
}

// --------------------------------------------------------------- SpacerTest

fn big() -> Constraints {
    Constraints::new(0, 5000, 0, 5000)
}

fn small(width: Dp, height: Dp) -> Constraints {
    screen().constrain(Constraints::new(0, rpx(width), 0, rpx(height)))
}

#[test]
fn fixed_spacer_sizes() {
    let (w, h) = (Dp(40.0), Dp(71.0));
    let l = lay(
        &spacer(1).m(M::size_wh(w, h)),
        big(),
        D,
        LayoutDirection::Ltr,
    );
    assert_eq!(l.size(1), sz(rpx(w), rpx(h)));
}

#[test]
fn fixed_spacer_sizes_with_smaller_container() {
    let (cw, ch) = (Dp(5.0), Dp(7.0));
    let l = lay(
        &spacer(1).m(M::size_wh(Dp(40.0), Dp(71.0))),
        small(cw, ch),
        D,
        LayoutDirection::Ltr,
    );
    assert_eq!(l.size(1), sz(rpx(cw), rpx(ch)));
}

#[test]
fn width_spacer_sizes() {
    let l = lay(
        &spacer(1).m(M::width(Dp(71.0))),
        big(),
        D,
        LayoutDirection::Ltr,
    );
    assert_eq!(l.size(1), sz(rpx(Dp(71.0)), 0));
}

#[test]
fn width_spacer_sizes_with_smaller_container() {
    let l = lay(
        &spacer(1).m(M::width(Dp(40.0))),
        small(Dp(5.0), Dp(7.0)),
        D,
        LayoutDirection::Ltr,
    );
    assert_eq!(l.size(1), sz(rpx(Dp(5.0)), 0));
}

#[test]
fn height_spacer_sizes() {
    let l = lay(
        &spacer(1).m(M::height(Dp(7.0))),
        big(),
        D,
        LayoutDirection::Ltr,
    );
    assert_eq!(l.size(1), sz(0, rpx(Dp(7.0))));
}

#[test]
fn height_spacer_sizes_with_smaller_container() {
    let l = lay(
        &spacer(1).m(M::height(Dp(23.0))),
        small(Dp(5.0), Dp(7.0)),
        D,
        LayoutDirection::Ltr,
    );
    assert_eq!(l.size(1), sz(0, rpx(Dp(7.0))));
}
