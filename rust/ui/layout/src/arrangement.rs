//! Disposición en el eje principal de `Row` y `Column`
//! (`androidx.compose.foundation.layout.Arrangement`).
//!
//! Portado de `Arrangement.kt` (androidx `compose/foundation/foundation-layout`
//! 1.13.0). Las posiciones intermedias se acumulan en `f32` y se redondean con
//! [`round_f32`], igual que en Compose, para reproducir los mismos píxeles.

use crate::alignment::{Horizontal, Vertical};
use crate::units::{Density, Dp, LayoutDirection, round_f32};

/// Una disposición de Compose. Las variantes `Start`, `End`, los alineados
/// horizontales y las `Absolute*` solo valen para `Row` (`Arrangement.Horizontal`);
/// `Top`, `Bottom` y los alineados verticales solo para `Column`
/// (`Arrangement.Vertical`); el resto vale para ambos
/// (`Arrangement.HorizontalOrVertical`). Usar una en el eje equivocado es un
/// error de tipos en Kotlin y aquí da [`crate::LayoutError::InvalidArrangement`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Arrangement {
    /// `Arrangement.Start`.
    Start,
    /// `Arrangement.End`.
    End,
    /// `Arrangement.Top`.
    Top,
    /// `Arrangement.Bottom`.
    Bottom,
    /// `Arrangement.Center`.
    Center,
    /// `Arrangement.SpaceEvenly`.
    SpaceEvenly,
    /// `Arrangement.SpaceBetween`.
    SpaceBetween,
    /// `Arrangement.SpaceAround`.
    SpaceAround,
    /// `Arrangement.spacedBy(space)`.
    SpacedBy(Dp),
    /// `Arrangement.spacedBy(space, alignment: Alignment.Horizontal)`.
    SpacedByHorizontal(Dp, Horizontal),
    /// `Arrangement.spacedBy(space, alignment: Alignment.Vertical)`.
    SpacedByVertical(Dp, Vertical),
    /// `Arrangement.aligned(alignment: Alignment.Horizontal)`.
    AlignedHorizontal(Horizontal),
    /// `Arrangement.aligned(alignment: Alignment.Vertical)`.
    AlignedVertical(Vertical),
    /// `Arrangement.Absolute.Left`.
    AbsoluteLeft,
    /// `Arrangement.Absolute.Center`.
    AbsoluteCenter,
    /// `Arrangement.Absolute.Right`.
    AbsoluteRight,
    /// `Arrangement.Absolute.SpaceBetween`.
    AbsoluteSpaceBetween,
    /// `Arrangement.Absolute.SpaceEvenly`.
    AbsoluteSpaceEvenly,
    /// `Arrangement.Absolute.SpaceAround`.
    AbsoluteSpaceAround,
    /// `Arrangement.Absolute.spacedBy(space)`.
    AbsoluteSpacedBy(Dp),
    /// `Arrangement.Absolute.spacedBy(space, alignment: Alignment.Horizontal)`.
    AbsoluteSpacedByHorizontal(Dp, Horizontal),
    /// `Arrangement.Absolute.spacedBy(space, alignment: Alignment.Vertical)`.
    AbsoluteSpacedByVertical(Dp, Vertical),
    /// `Arrangement.Absolute.aligned(alignment: Alignment.Horizontal)`.
    AbsoluteAligned(Horizontal),
}

/// `SpacingAlignmentCalculator` de `SpacedAligned`.
#[derive(Clone, Copy)]
enum SpacingAlign {
    None,
    Horizontal(Horizontal),
    Vertical(Vertical),
}

impl SpacingAlign {
    fn align(self, size: i32, direction: LayoutDirection) -> Option<i32> {
        match self {
            SpacingAlign::None => None,
            SpacingAlign::Horizontal(h) => Some(h.align(0, size, direction)),
            SpacingAlign::Vertical(v) => Some(v.align(0, size)),
        }
    }
}

impl Arrangement {
    /// ¿Es un `Arrangement.Horizontal` (válido en `Row`)?
    pub const fn is_horizontal(self) -> bool {
        !matches!(
            self,
            Arrangement::Top
                | Arrangement::Bottom
                | Arrangement::SpacedByVertical(..)
                | Arrangement::AlignedVertical(_)
                | Arrangement::AbsoluteSpacedByVertical(..)
        )
    }

    /// ¿Es un `Arrangement.Vertical` (válido en `Column`)?
    pub const fn is_vertical(self) -> bool {
        matches!(
            self,
            Arrangement::Top
                | Arrangement::Bottom
                | Arrangement::Center
                | Arrangement::SpaceEvenly
                | Arrangement::SpaceBetween
                | Arrangement::SpaceAround
                | Arrangement::SpacedBy(_)
                | Arrangement::SpacedByVertical(..)
                | Arrangement::AlignedVertical(_)
                | Arrangement::AbsoluteSpacedBy(_)
                | Arrangement::AbsoluteSpacedByVertical(..)
        )
    }

    /// `spacing`: espacio fijo entre hijos (0 salvo en `spacedBy`).
    pub const fn spacing(self) -> Dp {
        match self {
            Arrangement::SpacedBy(s)
            | Arrangement::SpacedByHorizontal(s, _)
            | Arrangement::SpacedByVertical(s, _)
            | Arrangement::AbsoluteSpacedBy(s)
            | Arrangement::AbsoluteSpacedByHorizontal(s, _)
            | Arrangement::AbsoluteSpacedByVertical(s, _) => s,
            _ => Dp::ZERO,
        }
    }

    /// Parámetros de `SpacedAligned(space, rtlMirror, alignment)` si lo es.
    const fn spaced_aligned(self) -> Option<(Dp, bool, SpacingAlign)> {
        Some(match self {
            Arrangement::SpacedBy(s) => (s, true, SpacingAlign::Horizontal(Horizontal::Start)),
            Arrangement::SpacedByHorizontal(s, h) => (s, true, SpacingAlign::Horizontal(h)),
            Arrangement::SpacedByVertical(s, v) => (s, false, SpacingAlign::Vertical(v)),
            Arrangement::AlignedHorizontal(h) => (Dp::ZERO, true, SpacingAlign::Horizontal(h)),
            Arrangement::AlignedVertical(v) => (Dp::ZERO, false, SpacingAlign::Vertical(v)),
            Arrangement::AbsoluteSpacedBy(s) => (s, false, SpacingAlign::None),
            Arrangement::AbsoluteSpacedByHorizontal(s, h) => {
                (s, false, SpacingAlign::Horizontal(h))
            }
            Arrangement::AbsoluteSpacedByVertical(s, v) => (s, false, SpacingAlign::Vertical(v)),
            Arrangement::AbsoluteAligned(h) => (Dp::ZERO, false, SpacingAlign::Horizontal(h)),
            _ => return None,
        })
    }

    /// `Arrangement.Horizontal.arrange(totalSize, sizes, layoutDirection,
    /// outPositions)`.
    pub fn arrange_horizontal(
        self,
        density: Density,
        total_size: i32,
        sizes: &[i32],
        direction: LayoutDirection,
        out: &mut [i32],
    ) {
        let rtl = direction == LayoutDirection::Rtl;
        match self {
            Arrangement::Start => {
                if rtl {
                    place_right_or_bottom(total_size, sizes, out, true)
                } else {
                    place_left_or_top(sizes, out, false)
                }
            }
            Arrangement::End => {
                if rtl {
                    place_left_or_top(sizes, out, true)
                } else {
                    place_right_or_bottom(total_size, sizes, out, false)
                }
            }
            Arrangement::Center => place_center(total_size, sizes, out, rtl),
            Arrangement::SpaceEvenly => place_space_evenly(total_size, sizes, out, rtl),
            Arrangement::SpaceBetween => place_space_between(total_size, sizes, out, rtl),
            Arrangement::SpaceAround => place_space_around(total_size, sizes, out, rtl),
            Arrangement::AbsoluteLeft => place_left_or_top(sizes, out, false),
            Arrangement::AbsoluteCenter => place_center(total_size, sizes, out, false),
            Arrangement::AbsoluteRight => place_right_or_bottom(total_size, sizes, out, false),
            Arrangement::AbsoluteSpaceBetween => place_space_between(total_size, sizes, out, false),
            Arrangement::AbsoluteSpaceEvenly => place_space_evenly(total_size, sizes, out, false),
            Arrangement::AbsoluteSpaceAround => place_space_around(total_size, sizes, out, false),
            other => {
                // Solo quedan los `SpacedAligned` (las verticales puras se
                // rechazan antes de medir).
                if let Some((space, rtl_mirror, align)) = other.spaced_aligned() {
                    spaced_aligned(
                        space.round_to_px(density),
                        rtl_mirror,
                        align,
                        total_size,
                        sizes,
                        direction,
                        out,
                    )
                } else {
                    place_left_or_top(sizes, out, false)
                }
            }
        }
    }

    /// `Arrangement.Vertical.arrange(totalSize, sizes, outPositions)`.
    pub fn arrange_vertical(
        self,
        density: Density,
        total_size: i32,
        sizes: &[i32],
        out: &mut [i32],
    ) {
        match self {
            Arrangement::Top => place_left_or_top(sizes, out, false),
            Arrangement::Bottom => place_right_or_bottom(total_size, sizes, out, false),
            Arrangement::Center => place_center(total_size, sizes, out, false),
            Arrangement::SpaceEvenly => place_space_evenly(total_size, sizes, out, false),
            Arrangement::SpaceBetween => place_space_between(total_size, sizes, out, false),
            Arrangement::SpaceAround => place_space_around(total_size, sizes, out, false),
            other => {
                // `SpacedAligned.arrange(totalSize, sizes, outPositions)` delega
                // en la versión horizontal con LTR.
                if let Some((space, rtl_mirror, align)) = other.spaced_aligned() {
                    spaced_aligned(
                        space.round_to_px(density),
                        rtl_mirror,
                        align,
                        total_size,
                        sizes,
                        LayoutDirection::Ltr,
                        out,
                    )
                } else {
                    place_left_or_top(sizes, out, false)
                }
            }
        }
    }
}

/// Recorre `sizes` en orden directo o inverso (`IntArray.forEachIndexed(reversed)`).
#[inline]
fn for_each_indexed(sizes: &[i32], reversed: bool, mut action: impl FnMut(usize, i32)) {
    if reversed {
        for i in (0..sizes.len()).rev() {
            action(i, sizes[i]);
        }
    } else {
        for (i, &s) in sizes.iter().enumerate() {
            action(i, s);
        }
    }
}

fn consumed(sizes: &[i32]) -> i32 {
    sizes.iter().fold(0i32, |a, &b| a.wrapping_add(b))
}

/// `placeRightOrBottom`.
fn place_right_or_bottom(total_size: i32, sizes: &[i32], out: &mut [i32], reversed: bool) {
    let mut current = total_size.wrapping_sub(consumed(sizes));
    for_each_indexed(sizes, reversed, |i, s| {
        out[i] = current;
        current = current.wrapping_add(s);
    });
}

/// `placeLeftOrTop`.
fn place_left_or_top(sizes: &[i32], out: &mut [i32], reversed: bool) {
    let mut current = 0i32;
    for_each_indexed(sizes, reversed, |i, s| {
        out[i] = current;
        current = current.wrapping_add(s);
    });
}

/// `placeCenter`.
fn place_center(total_size: i32, sizes: &[i32], out: &mut [i32], reversed: bool) {
    let mut current = total_size.wrapping_sub(consumed(sizes)) as f32 / 2.0;
    for_each_indexed(sizes, reversed, |i, s| {
        out[i] = round_f32(current);
        current += s as f32;
    });
}

/// `placeSpaceEvenly`.
fn place_space_evenly(total_size: i32, sizes: &[i32], out: &mut [i32], reversed: bool) {
    let gap = total_size.wrapping_sub(consumed(sizes)) as f32 / (sizes.len() as i32 + 1) as f32;
    let mut current = gap;
    for_each_indexed(sizes, reversed, |i, s| {
        out[i] = round_f32(current);
        current += s as f32 + gap;
    });
}

/// `placeSpaceBetween`.
fn place_space_between(total_size: i32, sizes: &[i32], out: &mut [i32], reversed: bool) {
    if sizes.is_empty() {
        return;
    }
    let gaps = (sizes.len() as i32 - 1).max(1);
    let gap = total_size.wrapping_sub(consumed(sizes)) as f32 / gaps as f32;
    let mut current = 0.0f32;
    if reversed && sizes.len() == 1 {
        current = gap;
    }
    for_each_indexed(sizes, reversed, |i, s| {
        out[i] = round_f32(current);
        current += s as f32 + gap;
    });
}

/// `placeSpaceAround`.
fn place_space_around(total_size: i32, sizes: &[i32], out: &mut [i32], reversed: bool) {
    let gap = if sizes.is_empty() {
        0.0
    } else {
        total_size.wrapping_sub(consumed(sizes)) as f32 / sizes.len() as i32 as f32
    };
    let mut current = gap / 2.0;
    for_each_indexed(sizes, reversed, |i, s| {
        out[i] = round_f32(current);
        current += s as f32 + gap;
    });
}

/// `Arrangement.SpacedAligned.arrange`.
fn spaced_aligned(
    space_px: i32,
    rtl_mirror: bool,
    align: SpacingAlign,
    total_size: i32,
    sizes: &[i32],
    direction: LayoutDirection,
    out: &mut [i32],
) {
    if sizes.is_empty() {
        return;
    }
    let is_rtl = rtl_mirror && direction == LayoutDirection::Rtl;
    let mut last_space = 0i32;
    let mut free_space;
    if is_rtl {
        free_space = total_size;
        for (i, &s) in sizes.iter().enumerate() {
            out[i] = 0.max(free_space.wrapping_sub(s));
            last_space = space_px.min(out[i]);
            free_space = out[i].wrapping_sub(last_space);
        }
        free_space = free_space.wrapping_add(last_space);
    } else {
        let mut occupied = 0i32;
        for (i, &s) in sizes.iter().enumerate() {
            out[i] = occupied.min(total_size.wrapping_sub(s));
            last_space = space_px.min(total_size.wrapping_sub(out[i]).wrapping_sub(s));
            occupied = out[i].wrapping_add(s).wrapping_add(last_space);
        }
        occupied = occupied.wrapping_sub(last_space);
        free_space = total_size.wrapping_sub(occupied);
    }
    if free_space > 0
        && let Some(group_position) = align.align(free_space, direction)
    {
        let offset = if is_rtl {
            group_position.wrapping_sub(free_space)
        } else {
            group_position
        };
        if offset != 0 {
            for p in out.iter_mut() {
                *p = p.wrapping_add(offset);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use LayoutDirection::*;

    fn h(a: Arrangement, total: i32, sizes: &[i32], dir: LayoutDirection) -> Vec<i32> {
        let mut out = vec![0; sizes.len()];
        a.arrange_horizontal(Density::new(1.0, 1.0), total, sizes, dir, &mut out);
        out
    }

    #[test]
    fn basic_arrangements() {
        assert_eq!(h(Arrangement::Start, 100, &[10, 20], Ltr), [0, 10]);
        assert_eq!(h(Arrangement::Start, 100, &[10, 20], Rtl), [90, 70]);
        assert_eq!(h(Arrangement::End, 100, &[10, 20], Ltr), [70, 80]);
        assert_eq!(h(Arrangement::End, 100, &[10, 20], Rtl), [20, 0]);
        assert_eq!(h(Arrangement::Center, 101, &[10, 20], Ltr), [36, 46]);
        assert_eq!(h(Arrangement::SpaceBetween, 100, &[10], Rtl), [90]);
        assert_eq!(h(Arrangement::SpaceEvenly, 100, &[10, 20], Ltr), [23, 57]);
        assert_eq!(
            h(Arrangement::SpacedBy(Dp(5.0)), 100, &[10, 20], Ltr),
            [0, 15]
        );
        assert_eq!(
            h(Arrangement::SpacedBy(Dp(5.0)), 100, &[10, 20], Rtl),
            [90, 65]
        );
        assert_eq!(
            h(
                Arrangement::SpacedByHorizontal(Dp(5.0), Horizontal::End),
                100,
                &[10, 20],
                Ltr
            ),
            [65, 80]
        );
    }
}
