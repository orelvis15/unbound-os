//! Pruebas portadas de `IntrinsicTest.kt`, `AspectRatioTest.kt` y
//! `OffsetTest.kt` (androidx compose foundation-layout 1.13.0,
//! `src/androidDeviceTest`, Apache-2.0). Los desplazamientos en píxeles por
//! lambda (`offset { IntOffset }`), la recomposición y la inspección no se
//! pueden expresar con esta API y no se portan.

mod common;

use common::dsl::*;
use common::fixture::NodeSpec;
use unbound_ui_layout::{
    Alignment, Constraints, Dp, IntrinsicSize, LayoutDirection, LayoutError, LayoutModifier as M,
};

const D: f32 = DENSITY;

fn rpx(v: Dp) -> i32 {
    px(v, D)
}

// ------------------------------------------------------------ IntrinsicTest

/// `FixedIntrinsicsBox(minW = 10, width = 20, maxW = 30, minH = 40,
/// height = 50, maxH = 60)` en dp.
fn fixed_intrinsics_box(key: u64) -> NodeSpec {
    intrinsic_leaf(
        key,
        rpx(Dp(20.0)),
        rpx(Dp(50.0)),
        [rpx(Dp(10.0)), rpx(Dp(30.0)), rpx(Dp(40.0)), rpx(Dp(60.0))],
    )
}

fn d(v: f32) -> i32 {
    rpx(Dp(v))
}

#[test]
fn test_max_intrinsic_handle_negative() {
    let neg = |key| intrinsic_leaf(key, 0, 0, [-1, -1, -1, -1]);
    let l = show(&column(
        1,
        vec![
            neg(2)
                .m(M::width_intrinsic(IntrinsicSize::Min))
                .m(M::height_intrinsic(IntrinsicSize::Min)),
            neg(3)
                .m(M::width_intrinsic(IntrinsicSize::Max))
                .m(M::height_intrinsic(IntrinsicSize::Max)),
        ],
    ));
    assert_eq!((l.size(2), l.pos(2)), (sz(0, 0), (0, 0)));
    assert_eq!((l.size(3), l.pos(3)), (sz(0, 0), (0, 0)));
}

/// `show { Box { ConstrainedBox(c) { FixedIntrinsicsBox(modifier) } } }`.
fn intrinsic_box(modifier: M, c: Constraints) -> Laid {
    lay(
        &fixed_intrinsics_box(1).m(modifier),
        screen().constrain(c),
        D,
        LayoutDirection::Ltr,
    )
}

fn any() -> Constraints {
    Constraints::new(0, INF, 0, INF)
}

#[test]
fn test_min_intrinsic_width() {
    let l = intrinsic_box(M::width_intrinsic(IntrinsicSize::Min), any());
    assert_eq!(l.size(1), sz(d(10.0), d(50.0)));
    assert_eq!(l.pos(1), (0, 0));
}

#[test]
fn test_min_intrinsic_height() {
    let l = intrinsic_box(M::height_intrinsic(IntrinsicSize::Min), any());
    assert_eq!(l.size(1), sz(d(20.0), d(40.0)));
}

#[test]
fn test_max_intrinsic_width() {
    let l = intrinsic_box(M::width_intrinsic(IntrinsicSize::Max), any());
    assert_eq!(l.size(1), sz(d(30.0), d(50.0)));
}

#[test]
fn test_max_intrinsic_height() {
    let l = intrinsic_box(M::height_intrinsic(IntrinsicSize::Max), any());
    assert_eq!(l.size(1), sz(d(20.0), d(60.0)));
}

#[test]
fn test_min_intrinsic_width_respects_incoming_max_constraints() {
    let l = intrinsic_box(
        M::width_intrinsic(IntrinsicSize::Min),
        Constraints::new(0, d(5.0), 0, INF),
    );
    assert_eq!(l.size(1), sz(d(5.0), d(50.0)));
}

#[test]
fn test_min_intrinsic_width_respects_incoming_min_constraints() {
    let l = intrinsic_box(
        M::width_intrinsic(IntrinsicSize::Min),
        Constraints::new(d(15.0), INF, 0, INF),
    );
    assert_eq!(l.size(1), sz(d(15.0), d(50.0)));
}

#[test]
fn test_min_intrinsic_height_respects_max_incoming_constraints() {
    let l = intrinsic_box(
        M::height_intrinsic(IntrinsicSize::Min),
        Constraints::new(0, INF, 0, d(35.0)),
    );
    assert_eq!(l.size(1), sz(d(20.0), d(35.0)));
}

#[test]
fn test_min_intrinsic_height_respects_min_incoming_constraints() {
    let l = intrinsic_box(
        M::height_intrinsic(IntrinsicSize::Min),
        Constraints::new(0, INF, d(45.0), INF),
    );
    assert_eq!(l.size(1), sz(d(20.0), d(45.0)));
}

#[test]
fn test_max_intrinsic_width_respects_max_incoming_constraints() {
    let l = intrinsic_box(
        M::width_intrinsic(IntrinsicSize::Max),
        Constraints::new(0, d(25.0), 0, INF),
    );
    assert_eq!(l.size(1), sz(d(25.0), d(50.0)));
}

#[test]
fn test_max_intrinsic_width_respects_min_incoming_constraints() {
    let l = intrinsic_box(
        M::width_intrinsic(IntrinsicSize::Max),
        Constraints::new(d(35.0), INF, 0, INF),
    );
    assert_eq!(l.size(1), sz(d(35.0), d(50.0)));
}

#[test]
fn test_max_intrinsic_height_respects_max_incoming_constraints() {
    let l = intrinsic_box(
        M::height_intrinsic(IntrinsicSize::Max),
        Constraints::new(0, INF, 0, d(55.0)),
    );
    assert_eq!(l.size(1), sz(d(20.0), d(55.0)));
}

#[test]
fn test_max_intrinsic_height_respects_min_incoming_constraints() {
    let l = intrinsic_box(
        M::height_intrinsic(IntrinsicSize::Max),
        Constraints::new(0, INF, d(65.0), INF),
    );
    assert_eq!(l.size(1), sz(d(20.0), d(65.0)));
}

fn fixed100() -> Constraints {
    Constraints::fixed(d(100.0), d(100.0))
}

/// `requiredWidth/Height(IntrinsicSize)` mide el contenido con
/// `Constraints.fixedWidth/fixedHeight`, sin el alto/ancho fijo del padre.
fn required_box(modifier: M) -> unbound_ui_layout::Size {
    intrinsic_box(modifier, fixed100()).size(1)
}

#[test]
fn test_required_min_intrinsic_width() {
    let s = required_box(M::required_width_intrinsic(IntrinsicSize::Min));
    assert_eq!(s, sz(d(10.0), d(50.0)));
}

#[test]
fn test_required_min_intrinsic_height() {
    let s = required_box(M::required_height_intrinsic(IntrinsicSize::Min));
    assert_eq!(s, sz(d(20.0), d(40.0)));
}

#[test]
fn test_required_max_intrinsic_width() {
    let s = required_box(M::required_width_intrinsic(IntrinsicSize::Max));
    assert_eq!(s, sz(d(30.0), d(50.0)));
}

#[test]
fn test_required_max_intrinsic_height() {
    let s = required_box(M::required_height_intrinsic(IntrinsicSize::Max));
    assert_eq!(s, sz(d(20.0), d(60.0)));
}

fn check4(node: NodeSpec, min_w: f32, min_h: f32, max_w: f32, max_h: f32) {
    let mut i = intrinsics(&node);
    assert_eq!(i.min_width(0), d(min_w));
    assert_eq!(i.min_height(0), d(min_h));
    assert_eq!(i.max_width(0), d(max_w));
    assert_eq!(i.max_height(0), d(max_h));
}

#[test]
fn test_min_intrinsic_width_intrinsic_measurements() {
    check4(
        fixed_intrinsics_box(1).m(M::width_intrinsic(IntrinsicSize::Min)),
        10.0,
        40.0,
        10.0,
        60.0,
    );
}

#[test]
fn test_min_intrinsic_height_intrinsic_measurements() {
    check4(
        fixed_intrinsics_box(1).m(M::height_intrinsic(IntrinsicSize::Min)),
        10.0,
        40.0,
        30.0,
        40.0,
    );
}

#[test]
fn test_max_intrinsic_width_intrinsic_measurements() {
    check4(
        fixed_intrinsics_box(1).m(M::width_intrinsic(IntrinsicSize::Max)),
        30.0,
        40.0,
        30.0,
        60.0,
    );
}

#[test]
fn test_max_intrinsic_height_intrinsic_measurements() {
    check4(
        fixed_intrinsics_box(1).m(M::height_intrinsic(IntrinsicSize::Max)),
        10.0,
        60.0,
        30.0,
        60.0,
    );
}

/// `IntrinsicCallCountingMeasurePolicy`: se mide a 10 dp y declara 20 dp en
/// las cuatro intrínsecas.
fn counting(key: u64) -> NodeSpec {
    intrinsic_leaf(key, d(10.0), d(10.0), [d(20.0); 4])
}

/// Dos `Layout` con contador en un `Column` o `Row` (`modifier` del padre),
/// con `first`/`second` como modificadores de cada uno.
fn two_counting(column: bool, parent: Option<M>, first: [M; 2], second: [M; 2]) -> Laid {
    let a = counting(2).m(first[0]).m(first[1]);
    let b = counting(3).m(second[0]).m(second[1]);
    let mut p = if column {
        common::dsl::column(1, vec![a, b])
    } else {
        common::dsl::row(1, vec![a, b])
    };
    if let Some(m) = parent {
        p = p.m(m);
    }
    show(&p)
}

/// Modificador neutro para rellenar los pares (no afecta a la medida).
fn none() -> M {
    M::padding(Dp(0.0))
}

#[test]
fn test_intrinsic_width_skipped_when_incoming_width_is_fixed() {
    let l = two_counting(
        true,
        None,
        [M::width(Dp(50.0)), M::width_intrinsic(IntrinsicSize::Min)],
        [M::width(Dp(50.0)), M::width_intrinsic(IntrinsicSize::Max)],
    );
    assert_eq!(l.intrinsic_calls, 0);
    assert_eq!(l.size(2), sz(d(50.0), d(10.0)));
    assert_eq!(l.size(3), sz(d(50.0), d(10.0)));
}

#[test]
fn test_intrinsic_width_not_skipped_when_incoming_width_is_not_fixed() {
    let l = two_counting(
        true,
        Some(M::width_in(Dp(10.0), Dp(100.0))),
        [M::width_intrinsic(IntrinsicSize::Min), none()],
        [M::width_intrinsic(IntrinsicSize::Max), none()],
    );
    assert_eq!(l.intrinsic_calls, 2);
    assert_eq!(l.size(2), sz(d(20.0), d(10.0)));
    assert_eq!(l.size(3), sz(d(20.0), d(10.0)));
}

#[test]
fn test_intrinsic_height_skipped_when_incoming_height_is_fixed() {
    let l = two_counting(
        false,
        None,
        [M::height(Dp(50.0)), M::height_intrinsic(IntrinsicSize::Min)],
        [M::height(Dp(50.0)), M::height_intrinsic(IntrinsicSize::Max)],
    );
    assert_eq!(l.intrinsic_calls, 0);
    assert_eq!(l.size(2), sz(d(10.0), d(50.0)));
    assert_eq!(l.size(3), sz(d(10.0), d(50.0)));
}

#[test]
fn test_intrinsic_height_not_skipped_when_incoming_height_is_not_fixed() {
    let l = two_counting(
        false,
        Some(M::height_in(Dp(10.0), Dp(100.0))),
        [M::height_intrinsic(IntrinsicSize::Min), none()],
        [M::height_intrinsic(IntrinsicSize::Max), none()],
    );
    assert_eq!(l.intrinsic_calls, 2);
    assert_eq!(l.size(2), sz(d(10.0), d(20.0)));
    assert_eq!(l.size(3), sz(d(10.0), d(20.0)));
}

#[test]
fn test_required_width_not_skipped_when_incoming_width_is_fixed() {
    let l = two_counting(
        true,
        None,
        [
            M::width(Dp(50.0)),
            M::required_width_intrinsic(IntrinsicSize::Min),
        ],
        [
            M::width(Dp(50.0)),
            M::required_width_intrinsic(IntrinsicSize::Max),
        ],
    );
    assert_eq!(l.intrinsic_calls, 2);
}

#[test]
fn test_required_height_not_skipped_when_incoming_height_is_fixed() {
    let l = two_counting(
        true,
        None,
        [
            M::height(Dp(50.0)),
            M::required_height_intrinsic(IntrinsicSize::Min),
        ],
        [
            M::height(Dp(50.0)),
            M::required_height_intrinsic(IntrinsicSize::Max),
        ],
    );
    assert_eq!(l.intrinsic_calls, 2);
}

// ---------------------------------------------------------- AspectRatioTest

#[test]
fn test_aspect_ratio_modifier_intrinsic_dimensions() {
    let n = leaf(1, d(30.0), d(40.0)).m(M::aspect_ratio(2.0, false));
    let mut i = intrinsics(&n);
    assert_eq!(i.min_width(20), 40);
    assert_eq!(i.max_width(20), 40);
    assert_eq!(i.min_height(40), 20);
    assert_eq!(i.max_height(40), 20);
    assert_eq!(i.min_width(INF), d(30.0));
    assert_eq!(i.max_width(INF), d(30.0));
    assert_eq!(i.min_height(INF), d(40.0));
    assert_eq!(i.max_height(INF), d(40.0));
}

#[test]
fn test_aspect_ratio_modifier_zero_and_negative_ratio() {
    for r in [0.0, -2.0] {
        let res = try_lay(
            &leaf(1, 1, 1).m(M::aspect_ratio(r, false)),
            screen(),
            D,
            LayoutDirection::Ltr,
        );
        assert!(matches!(
            res,
            Err(LayoutError::InvalidModifier { key: 1, .. })
        ));
    }
}

/// `getSize(ratio, childConstraints, matchHeightConstraintsFirst)`.
fn get_size(ratio: f32, c: Constraints, height_first: bool) -> unbound_ui_layout::Size {
    let l = lay(
        &leaf(1, 0, 0).m(M::aspect_ratio(ratio, height_first)),
        c,
        D,
        LayoutDirection::Ltr,
    );
    l.size(1)
}

fn cs(min_w: i32, max_w: i32, min_h: i32, max_h: i32) -> Constraints {
    Constraints::new(min_w, max_w, min_h, max_h)
}

#[test]
fn test_aspect_ratio_sizes_correctly() {
    assert_eq!(get_size(1.0, cs(0, 30, 0, INF), false), sz(30, 30));
    assert_eq!(get_size(2.0, cs(0, 30, 0, INF), false), sz(30, 15));
    assert_eq!(get_size(1.0, cs(0, 30, 0, 10), false), sz(10, 10));
    assert_eq!(get_size(2.0, cs(0, 30, 0, 10), false), sz(20, 10));
    assert_eq!(get_size(2.0, cs(10, INF, 5, INF), false), sz(10, 5));
    assert_eq!(get_size(2.0, cs(5, INF, 10, INF), false), sz(20, 10));
    assert_eq!(get_size(2.0, Constraints::fixed(20, 20), false), sz(20, 10));
    assert_eq!(get_size(2.0, cs(50, INF, 20, INF), false), sz(50, 25));
}

#[test]
fn test_aspect_ratio_sizes_correctly_for_height_first() {
    assert_eq!(get_size(1.0, cs(0, INF, 0, 30), true), sz(30, 30));
    assert_eq!(get_size(0.5, cs(0, INF, 0, 30), true), sz(15, 30));
    assert_eq!(get_size(1.0, cs(0, 10, 0, 30), true), sz(10, 10));
    assert_eq!(get_size(0.5, cs(0, 10, 0, 30), true), sz(10, 20));
    assert_eq!(get_size(0.5, cs(5, INF, 10, INF), true), sz(5, 10));
    assert_eq!(get_size(0.5, cs(10, INF, 5, INF), true), sz(10, 20));
    assert_eq!(get_size(0.5, Constraints::fixed(20, 20), true), sz(10, 20));
    assert_eq!(get_size(0.5, cs(20, INF, 50, INF), true), sz(25, 50));
}

// --------------------------------------------------------------- OffsetTest

/// `Box(Modifier.wrapContentSize(TopStart).offset(x, y))`.
fn offset_box(m: M, dir: LayoutDirection) -> Laid {
    lay(
        &boxed(1, vec![])
            .m(M::wrap_content_size(Alignment::TopStart, false))
            .m(m),
        Constraints::fixed(SCREEN.0, SCREEN.1),
        D,
        dir,
    )
}

#[test]
fn offset_position_is_modified() {
    let l = offset_box(M::offset(Dp(10.0), Dp(20.0)), LayoutDirection::Ltr);
    assert_eq!(l.pos(1), (d(10.0), d(20.0)));
}

#[test]
fn absolute_offset_position_modified() {
    let l = offset_box(M::absolute_offset(Dp(10.0), Dp(20.0)), LayoutDirection::Ltr);
    assert_eq!(l.pos(1), (d(10.0), d(20.0)));
}

/// `wrapContentSize(TopEnd).width(30.dp).wrapContentSize(TopStart).offset`,
/// con un hijo de 1 px, en RTL.
fn offset_rtl(m: M) -> Laid {
    lay(
        &boxed(2, vec![boxed(3, vec![]).m(M::required_size(to_dp(1.0, D)))])
            .m(M::wrap_content_size(Alignment::TopEnd, false))
            .m(M::width(Dp(30.0)))
            .m(M::wrap_content_size(Alignment::TopStart, false))
            .m(m),
        Constraints::fixed(SCREEN.0, SCREEN.1),
        D,
        LayoutDirection::Rtl,
    )
}

#[test]
fn offset_position_is_modified_rtl() {
    let l = offset_rtl(M::offset(Dp(10.0), Dp(20.0)));
    assert_eq!(l.pos(2), (d(30.0) - d(10.0) - 1, d(20.0)));
}

#[test]
fn absolute_offset_position_modified_rtl() {
    let l = offset_rtl(M::absolute_offset(Dp(10.0), Dp(20.0)));
    assert_eq!(l.pos(2), (d(30.0) - 1 + d(10.0), d(20.0)));
}
