//! Pruebas portadas de `BoxTest.kt` y `PaddingTest.kt` (androidx compose
//! foundation-layout 1.13.0, `src/androidDeviceTest`, Apache-2.0). Las que
//! comprueban recomposición o `InspectableValue` no se pueden expresar con
//! esta API y no se portan.

mod common;

use common::dsl::*;
use common::fixture::NodeSpec;
use unbound_ui_layout::{
    Alignment, Constraints, Dp, LayoutDirection, LayoutError, LayoutModifier as M,
};

const D: f32 = DENSITY;

fn dp(px_value: f32) -> Dp {
    to_dp(px_value, D)
}

fn rpx(v: Dp) -> i32 {
    px(v, D)
}

fn in_parent(l: &Laid, child: u64, parent: u64) -> (i32, i32) {
    let c = l.inner(child);
    let p = l.inner(parent);
    (c.x - p.x, c.y - p.y)
}

// ------------------------------------------------------------------ BoxTest

#[test]
fn test_box() {
    let size_dp = dp(50.0);
    let size = rpx(size_dp);
    let l = show(&boxed(
        1,
        vec![
            leaf(2, size, size).m(M::align(Alignment::BottomEnd)),
            leaf(3, 0, 0).m(M::MatchParentSize).m(M::padding(dp(10.0))),
        ],
    ));
    assert_eq!(l.size(1), sz(size, size));
    assert_eq!(l.size(2), sz(size, size));
    assert_eq!(l.pos(2), (0, 0));
    assert_eq!(l.size(3), sz(30, 30));
    assert_eq!(l.pos(3), (10, 10));
}

#[test]
fn test_box_with_multiple_aligned_children() {
    let size = 200;
    let size_dp = dp(size as f32);
    let double = rpx(Dp(size_dp.0 * 2.0));
    let l = show(&boxed(
        1,
        vec![
            leaf(2, rpx(size_dp), rpx(size_dp)).m(M::align(Alignment::BottomEnd)),
            leaf(3, double, double).m(M::align(Alignment::BottomEnd)),
        ],
    ));
    assert_eq!(l.size(1), sz(double, double));
    assert_eq!(l.size(2), sz(size, size));
    assert_eq!(l.pos(2), (size, size));
    assert_eq!(l.size(3), sz(double, double));
    assert_eq!(l.pos(3), (0, 0));
}

#[test]
fn test_box_with_stretch_children() {
    let size = 250;
    let inset = 50;
    let half = rpx(Dp(dp(size as f32).0 / 2.0));
    let i = dp(inset as f32);
    let z = Dp(0.0);
    let l = show(&boxed(
        1,
        vec![
            leaf(2, size, size).m(M::align(Alignment::Center)),
            leaf(3, half, half)
                .m(M::MatchParentSize)
                .m(M::padding_each(i, i, z, z)),
            leaf(4, half, half)
                .m(M::MatchParentSize)
                .m(M::padding_each(z, z, i, i)),
            leaf(5, half, half)
                .m(M::MatchParentSize)
                .m(M::padding_each(i, z, i, z)),
            leaf(6, half, half)
                .m(M::MatchParentSize)
                .m(M::padding_each(z, i, z, i)),
        ],
    ));
    assert_eq!(l.size(1), sz(size, size));
    assert_eq!((l.size(2), l.pos(2)), (sz(size, size), (0, 0)));
    assert_eq!(
        (l.size(3), l.pos(3)),
        (sz(size - inset, size - inset), (inset, inset))
    );
    assert_eq!(
        (l.size(4), l.pos(4)),
        (sz(size - inset, size - inset), (0, 0))
    );
    assert_eq!(
        (l.size(5), l.pos(5)),
        (sz(size - inset * 2, size), (inset, 0))
    );
    assert_eq!(
        (l.size(6), l.pos(6)),
        (sz(size, size - inset * 2), (0, inset))
    );
}

#[test]
fn test_box_rtl() {
    let size_dp = dp(48.0);
    let size = rpx(size_dp);
    let triple = rpx(Dp(size_dp.0 * 3.0));
    let alignments = [
        Alignment::TopStart,
        Alignment::TopCenter,
        Alignment::TopEnd,
        Alignment::CenterStart,
        Alignment::Center,
        Alignment::CenterEnd,
        Alignment::BottomStart,
        Alignment::BottomCenter,
        Alignment::BottomEnd,
    ];
    let children = alignments
        .iter()
        .enumerate()
        .map(|(i, &a)| {
            boxed(10 + i as u64, vec![])
                .m(M::align(a))
                .m(M::size(size_dp))
        })
        .collect();
    let l = show_rtl(
        &boxed(1, vec![boxed(2, children).m(M::size(Dp(size_dp.0 * 3.0)))])
            .m(M::wrap_content_size(Alignment::TopStart, false)),
    );
    assert_eq!(l.size(2), sz(triple, triple));
    let origin = l.pos(2);
    let expected = [
        (size * 2, 0),
        (size, 0),
        (0, 0),
        (size * 2, size),
        (size, size),
        (0, size),
        (size * 2, size * 2),
        (size, size * 2),
        (0, size * 2),
    ];
    for (i, e) in expected.iter().enumerate() {
        let (x, y) = l.pos(10 + i as u64);
        assert_eq!((x - origin.0, y - origin.1), *e, "hijo {i}");
    }
}

#[test]
fn test_box_expanded() {
    let size = 250;
    let half = 125;
    let l = show(
        &boxed(
            1,
            vec![boxed(
                2,
                vec![
                    leaf(3, 0, 0).m(M::fill_max_size(1.0)),
                    leaf(4, half, half).m(M::align(Alignment::BottomEnd)),
                ],
            )],
        )
        .m(M::size(dp(size as f32))),
    );
    assert_eq!(l.size(1), sz(size, size));
    assert_eq!((l.size(3), l.pos(3)), (sz(size, size), (0, 0)));
    assert_eq!(
        (l.size(4), l.pos(4)),
        (sz(half, half), (size - half, size - half))
    );
}

#[test]
fn test_box_alignment_parameter() {
    let (outer, inner) = (50.0, 10.0);
    let l = show(
        &box_aligned(
            1,
            Alignment::BottomEnd,
            false,
            vec![boxed(2, vec![]).m(M::required_size(dp(inner)))],
        )
        .m(M::required_size(dp(outer))),
    );
    assert_eq!(
        in_parent(&l, 2, 1),
        ((outer - inner) as i32, (outer - inner) as i32)
    );
}

#[test]
fn test_box_outermost_gravity_wins() {
    let size = 10.0;
    let l = show(
        &boxed(
            1,
            vec![
                boxed(2, vec![])
                    .m(M::align(Alignment::BottomEnd))
                    .m(M::align(Alignment::TopStart)),
            ],
        )
        .m(M::required_size(dp(size))),
    );
    assert_eq!(in_parent(&l, 2, 1), (size as i32, size as i32));
}

#[test]
fn test_box_can_propagate_min_constraints() {
    let l = show(
        &box_aligned(
            1,
            Alignment::TopStart,
            true,
            vec![boxed(2, vec![]).m(M::width(Dp(10.0)))],
        )
        .m(M::required_width_in(Dp(20.0), Dp(40.0))),
    );
    assert_eq!(l.size(2).width, rpx(Dp(20.0)));
}

/// Segunda mitad de `testBox_tracksPropagateMinConstraintsChanges`: sin
/// propagar, el hijo conserva su ancho.
#[test]
fn test_box_tracks_propagate_min_constraints_changes() {
    for (propagate, expected) in [(true, rpx(Dp(20.0))), (false, rpx(Dp(10.0)))] {
        let l = show(
            &box_aligned(
                1,
                Alignment::Center,
                propagate,
                vec![boxed(2, vec![]).m(M::width(Dp(10.0)))],
            )
            .m(M::required_width_in(Dp(20.0), Dp(40.0))),
        );
        assert_eq!(l.size(2).width, expected);
    }
}

#[test]
fn test_box_has_correct_intrinsic_measurements() {
    let (tw, th) = (rpx(dp(90.0)), rpx(dp(80.0)));
    let test_dimension = 200;
    let b = boxed(
        1,
        vec![
            leaf(2, 0, 0)
                .m(M::align(Alignment::TopStart))
                .m(M::aspect_ratio(2.0, false)),
            leaf(3, tw, th).m(M::align(Alignment::BottomCenter)),
            leaf(4, rpx(Dp(200.0)), rpx(Dp(200.0)))
                .m(M::MatchParentSize)
                .m(M::padding(Dp(10.0))),
        ],
    );
    let mut i = intrinsics(&b);
    assert_eq!(i.min_width(0), tw);
    assert_eq!(i.min_width(test_dimension), test_dimension * 2);
    assert_eq!(i.min_width(INF), tw);
    assert_eq!(i.min_height(0), th);
    assert_eq!(i.min_height(test_dimension), test_dimension / 2);
    assert_eq!(i.min_height(INF), th);
    assert_eq!(i.max_width(0), tw);
    assert_eq!(i.max_width(test_dimension), test_dimension * 2);
    assert_eq!(i.max_width(INF), tw);
    assert_eq!(i.max_height(0), th);
    assert_eq!(i.max_height(test_dimension), test_dimension / 2);
    assert_eq!(i.max_height(INF), th);
}

#[test]
fn test_box_has_correct_intrinsic_measurements_with_no_aligned_children() {
    let b = boxed(
        1,
        vec![
            leaf(2, rpx(Dp(200.0)), rpx(Dp(200.0)))
                .m(M::MatchParentSize)
                .m(M::padding(Dp(10.0))),
        ],
    );
    let mut i = intrinsics(&b);
    let d50 = rpx(Dp(50.0));
    for v in [d50, INF] {
        assert_eq!(i.min_width(v), 0);
        assert_eq!(i.min_height(v), 0);
        assert_eq!(i.max_width(v), 0);
        assert_eq!(i.max_height(v), 0);
    }
}

// --------------------------------------------------------------- PaddingTest

#[test]
fn negative_padding_throws() {
    let z = Dp(0.0);
    let m = Dp(-1.0);
    for p in [
        M::padding_each(m, z, z, z),
        M::padding_each(z, m, z, z),
        M::padding_each(z, z, m, z),
        M::padding_each(z, z, z, m),
    ] {
        let r = try_lay(&leaf(1, 1, 1).m(p), screen(), D, LayoutDirection::Ltr);
        assert!(matches!(
            r,
            Err(LayoutError::InvalidModifier { key: 1, .. })
        ));
    }
}

#[test]
fn all_and_symmetric_equal_to_explicit_sides() {
    assert_eq!(
        M::padding(Dp(10.0)),
        M::padding_each(Dp(10.0), Dp(10.0), Dp(10.0), Dp(10.0))
    );
    assert_eq!(
        M::padding_hv(Dp(10.0), Dp(20.0)),
        M::padding_each(Dp(10.0), Dp(20.0), Dp(10.0), Dp(20.0))
    );
}

/// `testPadding*Implementation`: un `ConstrainedBox` fijo de 50 dp centrado en
/// la pantalla contiene `TestBox(padding)` con un `Container` dentro.
fn padded(padding: M) -> Laid {
    lay(
        &box_aligned(
            1,
            Alignment::TopStart,
            false,
            vec![
                box_aligned(
                    2,
                    Alignment::TopStart,
                    false,
                    vec![leaf(4, 0, 0).m(M::fill_max_size(1.0))],
                )
                .m(M::align(Alignment::Center))
                .m(M::size(Dp(50.0)))
                .m(padding),
            ],
        )
        .m(M::fill_max_size(1.0)),
        Constraints::fixed(SCREEN.0, SCREEN.1),
        D,
        LayoutDirection::Ltr,
    )
}

fn check_insets(l: &Laid, left: Dp, top: Dp, right: Dp, bottom: Dp) {
    let size = rpx(Dp(50.0));
    let (pl, pt, pr, pb) = (rpx(left), rpx(top), rpx(right), rpx(bottom));
    assert_eq!(l.size(4), sz(size - pl - pr, size - pt - pb));
    let left_x = ((SCREEN.0 - size) as f32 / 2.0).round() as i32 + pl;
    let top_y = ((SCREEN.1 - size) as f32 / 2.0).round() as i32 + pt;
    assert_eq!(l.pos(4), (left_x, top_y));
}

#[test]
fn padding_all_applied_to_child() {
    let p = Dp(10.0);
    check_insets(&padded(M::padding(p)), p, p, p, p);
}

#[test]
fn padding_padding_values_applied_to_child() {
    let l = padded(M::padding_each(Dp(1.0), Dp(3.0), Dp(6.0), Dp(10.0)));
    check_insets(&l, Dp(1.0), Dp(3.0), Dp(6.0), Dp(10.0));
}

#[test]
fn absolute_padding_applied_to_child() {
    let l = padded(M::absolute_padding(Dp(10.0), Dp(15.0), Dp(20.0), Dp(30.0)));
    check_insets(&l, Dp(10.0), Dp(15.0), Dp(20.0), Dp(30.0));
}

#[test]
fn insufficient_space_available() {
    let l = padded(M::padding(Dp(30.0)));
    let size = rpx(Dp(50.0));
    let p = rpx(Dp(30.0));
    assert_eq!(l.size(4), sz(0, 0));
    let left_x = ((SCREEN.0 - size) as f32 / 2.0).round() as i32 + p;
    let top_y = ((SCREEN.1 - size) as f32 / 2.0).round() as i32 + p;
    assert_eq!(l.pos(4), (left_x, top_y));
}

#[test]
fn intrinsic_measurements() {
    let padding = dp(100.0);
    let b = boxed(1, vec![leaf(2, 0, 0).m(M::aspect_ratio(2.0, false))]).m(M::padding(padding));
    let mut i = intrinsics(&b);
    let total = rpx(Dp(padding.0 * 2.0));
    let test_dimension = rpx(Dp(padding.0 * 3.0));
    let ar = test_dimension - total;
    let ar_height = (ar as f32 / 2.0).round() as i32;
    let ar_width = ar * 2;
    assert_eq!(i.min_width(0), total);
    assert_eq!(i.min_width(test_dimension), ar_width + total);
    assert_eq!(i.min_width(INF), total);
    assert_eq!(i.min_height(0), total);
    assert_eq!(i.min_height(test_dimension), ar_height + total);
    assert_eq!(i.min_height(INF), total);
    assert_eq!(i.max_width(0), total);
    assert_eq!(i.max_width(test_dimension), ar_width + total);
    assert_eq!(i.max_width(INF), total);
    assert_eq!(i.max_height(0), total);
    assert_eq!(i.max_height(test_dimension), ar_height + total);
    assert_eq!(i.max_height(INF), total);
}

fn rtl_row(children: Vec<NodeSpec>) -> Laid {
    show_rtl(&row(1, children).m(M::fill_max_size(1.0)))
}

#[test]
fn test_padding_rtl() {
    let size_dp = dp(100.0);
    let size = rpx(size_dp);
    let (p1d, p2d, p3d) = (Dp(5.0), Dp(10.0), Dp(15.0));
    let (p1, p2, p3) = (rpx(p1d), rpx(p2d), rpx(p3d));
    let z = Dp(0.0);
    let l = rtl_row(vec![
        boxed(2, vec![])
            .m(M::padding_each(p1d, z, p2d, z))
            .m(M::size(size_dp)),
        boxed(3, vec![])
            .m(M::padding_each(z, z, p3d, z))
            .m(M::size(size_dp)),
        boxed(4, vec![])
            .m(M::padding_each(p1d, z, z, z))
            .m(M::size(size_dp)),
    ]);
    let w = SCREEN.0;
    assert_eq!((l.pos(2), l.size(2)), ((w - p1 - size, 0), sz(size, size)));
    assert_eq!(
        (l.pos(3), l.size(3)),
        ((w - p1 - p2 - size * 2, 0), sz(size, size))
    );
    assert_eq!(
        (l.pos(4), l.size(4)),
        ((w - size * 3 - p1 * 2 - p2 - p3, 0), sz(size, size))
    );
}

#[test]
fn test_absolute_padding_rtl() {
    let size_dp = dp(100.0);
    let size = rpx(size_dp);
    let (p1d, p2d, p3d) = (Dp(5.0), Dp(10.0), Dp(15.0));
    let (p1, p2, p3) = (rpx(p1d), rpx(p2d), rpx(p3d));
    let z = Dp(0.0);
    let l = rtl_row(vec![
        boxed(2, vec![])
            .m(M::absolute_padding(p1d, z, p2d, z))
            .m(M::size(size_dp)),
        boxed(3, vec![])
            .m(M::absolute_padding(z, z, p3d, z))
            .m(M::size(size_dp)),
    ]);
    let w = SCREEN.0;
    assert_eq!(l.pos(2), (w - p2 - size, 0));
    assert_eq!(l.pos(3), (w - size * 2 - p1 - p2 - p3, 0));
}

#[test]
fn test_padding_values_rtl() {
    let (box_size, start, end) = (10, 1, 2);
    let z = Dp(0.0);
    let l = show_rtl(
        &boxed(1, vec![])
            .m(M::size(dp(box_size as f32)))
            .m(M::padding_each(dp(start as f32), z, dp(end as f32), z)),
    );
    assert_eq!(l.size(1).width, box_size - start - end);
}
