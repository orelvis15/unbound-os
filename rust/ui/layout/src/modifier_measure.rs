//! Medida, intrínsecas y colocación de los modificadores de diseño.
//!
//! Cada brazo cita el nodo de Compose del que se porta (androidx 1.13.0):
//! `compose/foundation/foundation-layout` (`Padding.kt`, `Size.kt`,
//! `Offset.kt`, `AspectRatio.kt`, `Intrinsic.kt`) y `compose/foundation/foundation`
//! (`Scroll.kt`, `CheckScrollableContainerConstraints.kt`). Los modificadores
//! sin intrínsecas propias usan las de `NodeMeasuringIntrinsics`
//! (`compose/ui/ui`, `LayoutModifierNode.kt`): miden con
//! `Constraints(maxHeight = h)` (o `maxWidth = w`) sobre un envuelto
//! intrínseco.

use crate::constraints::{Constraints, coerce_in};
use crate::engine::{Engine, Intrinsic, Mode, Place};
use crate::error::LayoutError;
use crate::modifier::{FillDirection, IntrinsicSize, LayoutModifier};
use crate::units::{Dp, round_f32};

impl Engine<'_> {
    /// Modificador de diseño del coordinador `i` (< n) de `node`.
    #[inline]
    fn layout_modifier(&self, node: u32, i: u32) -> LayoutModifier {
        let p = self.prep(node);
        let mi = self.b_chain(p.base + i);
        self.nodes[node as usize].modifiers[mi as usize]
    }

    /// Mide el modificador `i` de `node`; devuelve el tamaño de su `layout()`
    /// y la colocación que pide para el envuelto.
    pub(crate) fn modifier_measure(
        &mut self,
        node: u32,
        i: u32,
        c: Constraints,
        mode: Mode,
    ) -> Result<(i32, i32, Place), LayoutError> {
        let d = self.density;
        let next = i + 1;
        match self.layout_modifier(node, i) {
            // PaddingNode (Padding.kt).
            LayoutModifier::Padding {
                start,
                top,
                end,
                bottom,
            }
            | LayoutModifier::AbsolutePadding {
                left: start,
                top,
                right: end,
                bottom,
            } => {
                let rtl_aware = matches!(
                    self.layout_modifier(node, i),
                    LayoutModifier::Padding { .. }
                );
                let horizontal = start.round_to_px(d).wrapping_add(end.round_to_px(d));
                let vertical = top.round_to_px(d).wrapping_add(bottom.round_to_px(d));
                let cc = self.cons(
                    node,
                    c.offset(horizontal.wrapping_neg(), vertical.wrapping_neg()),
                )?;
                let p = self.measure_target(node, next, cc, mode)?;
                let w = c.constrain_width(p.w.wrapping_add(horizontal));
                let h = c.constrain_height(p.h.wrapping_add(vertical));
                let (x, y) = (start.round_to_px(d), top.round_to_px(d));
                let place = if rtl_aware {
                    Place::Relative(x, y)
                } else {
                    Place::Absolute(x, y)
                };
                Ok((w, h, place))
            }
            // SizeNode (Size.kt).
            LayoutModifier::Size {
                min_width,
                max_width,
                min_height,
                max_height,
                enforce_incoming,
            } => {
                let t = self.size_target(node, min_width, max_width, min_height, max_height)?;
                let wc = if enforce_incoming {
                    self.cons(node, c.constrain(t))?
                } else {
                    let min_w = if min_width.is_specified() {
                        t.min_width
                    } else {
                        c.min_width.min(t.max_width)
                    };
                    let max_w = if max_width.is_specified() {
                        t.max_width
                    } else {
                        c.max_width.max(t.min_width)
                    };
                    let min_h = if min_height.is_specified() {
                        t.min_height
                    } else {
                        c.min_height.min(t.max_height)
                    };
                    let max_h = if max_height.is_specified() {
                        t.max_height
                    } else {
                        c.max_height.max(t.min_height)
                    };
                    self.cons(node, Constraints::new(min_w, max_w, min_h, max_h))?
                };
                let p = self.measure_target(node, next, wc, mode)?;
                Ok((p.w, p.h, Place::Relative(0, 0)))
            }
            // FillNode (Size.kt).
            LayoutModifier::Fill {
                direction,
                fraction,
            } => {
                let (min_w, max_w) =
                    if c.has_bounded_width() && direction != FillDirection::Vertical {
                        let w = coerce_in(
                            round_f32(c.max_width as f32 * fraction),
                            c.min_width,
                            c.max_width,
                        );
                        (w, w)
                    } else {
                        (c.min_width, c.max_width)
                    };
                let (min_h, max_h) =
                    if c.has_bounded_height() && direction != FillDirection::Horizontal {
                        let h = coerce_in(
                            round_f32(c.max_height as f32 * fraction),
                            c.min_height,
                            c.max_height,
                        );
                        (h, h)
                    } else {
                        (c.min_height, c.max_height)
                    };
                let cc = self.cons(node, Constraints::new(min_w, max_w, min_h, max_h))?;
                let p = self.measure_target(node, next, cc, mode)?;
                Ok((p.w, p.h, Place::Relative(0, 0)))
            }
            // WrapContentNode (Size.kt).
            LayoutModifier::WrapContentWidth { .. }
            | LayoutModifier::WrapContentHeight { .. }
            | LayoutModifier::WrapContentSize { .. } => {
                let m = self.layout_modifier(node, i);
                let (horizontal, vertical, unbounded) = match m {
                    LayoutModifier::WrapContentWidth { unbounded, .. } => (true, false, unbounded),
                    LayoutModifier::WrapContentHeight { unbounded, .. } => (false, true, unbounded),
                    LayoutModifier::WrapContentSize { unbounded, .. } => (true, true, unbounded),
                    _ => unreachable!(),
                };
                let cc = self.cons(
                    node,
                    Constraints::new(
                        if horizontal { 0 } else { c.min_width },
                        if horizontal && unbounded {
                            Constraints::INFINITY
                        } else {
                            c.max_width
                        },
                        if vertical { 0 } else { c.min_height },
                        if vertical && unbounded {
                            Constraints::INFINITY
                        } else {
                            c.max_height
                        },
                    ),
                )?;
                let p = self.measure_target(node, next, cc, mode)?;
                let wrapper_w = coerce_in(p.w, c.min_width, c.max_width);
                let wrapper_h = coerce_in(p.h, c.min_height, c.max_height);
                let free_w = wrapper_w.wrapping_sub(p.w);
                let free_h = wrapper_h.wrapping_sub(p.h);
                let (x, y) = match m {
                    LayoutModifier::WrapContentWidth { align, .. } => {
                        (align.align(0, free_w, self.direction), 0)
                    }
                    LayoutModifier::WrapContentHeight { align, .. } => (0, align.align(0, free_h)),
                    LayoutModifier::WrapContentSize { align, .. } => align.align(
                        crate::units::Size::new(0, 0),
                        crate::units::Size::new(free_w, free_h),
                        self.direction,
                    ),
                    _ => unreachable!(),
                };
                Ok((wrapper_w, wrapper_h, Place::Absolute(x, y)))
            }
            // UnspecifiedConstraintsNode (Size.kt).
            LayoutModifier::DefaultMinSize {
                min_width,
                min_height,
            } => {
                let min_w = if min_width.is_specified() && c.min_width == 0 {
                    coerce_in(min_width.round_to_px(d), 0, c.max_width)
                } else {
                    c.min_width
                };
                let min_h = if min_height.is_specified() && c.min_height == 0 {
                    coerce_in(min_height.round_to_px(d), 0, c.max_height)
                } else {
                    c.min_height
                };
                let cc = self.cons(
                    node,
                    Constraints::new(min_w, c.max_width, min_h, c.max_height),
                )?;
                let p = self.measure_target(node, next, cc, mode)?;
                Ok((p.w, p.h, Place::Relative(0, 0)))
            }
            // OffsetNode (Offset.kt).
            LayoutModifier::Offset { x, y } | LayoutModifier::AbsoluteOffset { x, y } => {
                let rtl_aware =
                    matches!(self.layout_modifier(node, i), LayoutModifier::Offset { .. });
                let p = self.measure_target(node, next, c, mode)?;
                let (x, y) = (x.round_to_px(d), y.round_to_px(d));
                let place = if rtl_aware {
                    Place::Relative(x, y)
                } else {
                    Place::Absolute(x, y)
                };
                Ok((p.w, p.h, place))
            }
            // AspectRatioNode (AspectRatio.kt).
            LayoutModifier::AspectRatio {
                ratio,
                match_height_constraints_first,
            } => {
                let size = find_aspect_size(c, ratio, match_height_constraints_first);
                let cc = if size != (0, 0) {
                    self.cons(node, Constraints::fixed(size.0, size.1))?
                } else {
                    c
                };
                let p = self.measure_target(node, next, cc, mode)?;
                Ok((p.w, p.h, Place::Relative(0, 0)))
            }
            // IntrinsicWidthNode / IntrinsicSizeModifier (Intrinsic.kt).
            LayoutModifier::IntrinsicWidth {
                size,
                enforce_incoming,
            } => {
                let content = if enforce_incoming && c.has_fixed_width() {
                    c
                } else {
                    let k = if size == IntrinsicSize::Min {
                        Intrinsic::MinWidth
                    } else {
                        Intrinsic::MaxWidth
                    };
                    let w = self.intrinsic(node, next, k, c.max_height)?.max(0);
                    self.cons(node, Constraints::fixed_width(w))?
                };
                let cc = if enforce_incoming {
                    self.cons(node, c.constrain(content))?
                } else {
                    content
                };
                let p = self.measure_target(node, next, cc, mode)?;
                Ok((p.w, p.h, Place::Relative(0, 0)))
            }
            // IntrinsicHeightNode (Intrinsic.kt).
            LayoutModifier::IntrinsicHeight {
                size,
                enforce_incoming,
            } => {
                let content = if enforce_incoming && c.has_fixed_height() {
                    c
                } else {
                    let k = if size == IntrinsicSize::Min {
                        Intrinsic::MinHeight
                    } else {
                        Intrinsic::MaxHeight
                    };
                    let h = self.intrinsic(node, next, k, c.max_width)?.max(0);
                    self.cons(node, Constraints::fixed_height(h))?
                };
                let cc = if enforce_incoming {
                    self.cons(node, c.constrain(content))?
                } else {
                    content
                };
                let p = self.measure_target(node, next, cc, mode)?;
                Ok((p.w, p.h, Place::Relative(0, 0)))
            }
            // ScrollNode (Scroll.kt) con `state.value == 0`.
            LayoutModifier::VerticalScroll | LayoutModifier::HorizontalScroll => {
                let vertical = matches!(
                    self.layout_modifier(node, i),
                    LayoutModifier::VerticalScroll
                );
                // checkScrollableContainerConstraints.
                if (vertical && c.max_height == Constraints::INFINITY)
                    || (!vertical && c.max_width == Constraints::INFINITY)
                {
                    return Err(LayoutError::InfiniteScrollConstraints {
                        key: self.key(node),
                        vertical,
                    });
                }
                let cc = self.cons(
                    node,
                    Constraints::new(
                        c.min_width,
                        if vertical {
                            c.max_width
                        } else {
                            Constraints::INFINITY
                        },
                        c.min_height,
                        if vertical {
                            Constraints::INFINITY
                        } else {
                            c.max_height
                        },
                    ),
                )?;
                let p = self.measure_target(node, next, cc, mode)?;
                let w = p.w.min(c.max_width);
                let h = p.h.min(c.max_height);
                // `placeRelativeWithLayer(xOffset = 0, yOffset = 0)`.
                Ok((w, h, Place::Relative(0, 0)))
            }
            LayoutModifier::Weight { .. }
            | LayoutModifier::Align(_)
            | LayoutModifier::MatchParentSize
            | LayoutModifier::AlignByBaseline
            | LayoutModifier::AlignBy(_) => {
                unreachable!("dato para el padre en la cadena de diseño")
            }
        }
    }

    /// `SizeNode.targetConstraints`.
    fn size_target(
        &self,
        node: u32,
        min_width: Dp,
        max_width: Dp,
        min_height: Dp,
        max_height: Dp,
    ) -> Result<Constraints, LayoutError> {
        let d = self.density;
        let max_w = if max_width.is_specified() {
            max_width.round_to_px(d).max(0)
        } else {
            Constraints::INFINITY
        };
        let max_h = if max_height.is_specified() {
            max_height.round_to_px(d).max(0)
        } else {
            Constraints::INFINITY
        };
        let min_w = if min_width.is_specified() {
            let v = coerce_in(min_width.round_to_px(d), 0, max_w);
            if v != Constraints::INFINITY { v } else { 0 }
        } else {
            0
        };
        let min_h = if min_height.is_specified() {
            let v = coerce_in(min_height.round_to_px(d), 0, max_h);
            if v != Constraints::INFINITY { v } else { 0 }
        } else {
            0
        };
        self.cons(node, Constraints::new(min_w, max_w, min_h, max_h))
    }

    /// Intrínseca del modificador `i` (< n) de `node`.
    pub(crate) fn modifier_intrinsic(
        &mut self,
        node: u32,
        i: u32,
        k: Intrinsic,
        arg: i32,
    ) -> Result<i32, LayoutError> {
        let next = i + 1;
        let d = self.density;
        match self.layout_modifier(node, i) {
            LayoutModifier::Size {
                min_width,
                max_width,
                min_height,
                max_height,
                enforce_incoming,
            } => {
                let t = self.size_target(node, min_width, max_width, min_height, max_height)?;
                if k.is_width() {
                    if t.has_fixed_width() {
                        Ok(t.max_width)
                    } else {
                        let child_h = if enforce_incoming {
                            arg
                        } else {
                            t.constrain_height(arg)
                        };
                        Ok(t.constrain_width(self.intrinsic(node, next, k, child_h)?))
                    }
                } else if t.has_fixed_height() {
                    Ok(t.max_height)
                } else {
                    let child_w = if enforce_incoming {
                        arg
                    } else {
                        t.constrain_width(arg)
                    };
                    Ok(t.constrain_height(self.intrinsic(node, next, k, child_w)?))
                }
            }
            LayoutModifier::DefaultMinSize {
                min_width,
                min_height,
            } => {
                let v = self.intrinsic(node, next, k, arg)?;
                let floor = if k.is_width() {
                    if min_width.is_specified() {
                        min_width.round_to_px(d)
                    } else {
                        0
                    }
                } else if min_height.is_specified() {
                    min_height.round_to_px(d)
                } else {
                    0
                };
                Ok(v.max(floor))
            }
            LayoutModifier::AspectRatio { ratio, .. } => {
                if arg != Constraints::INFINITY {
                    Ok(if k.is_width() {
                        round_f32(arg as f32 * ratio)
                    } else {
                        round_f32(arg as f32 / ratio)
                    })
                } else {
                    self.intrinsic(node, next, k, arg)
                }
            }
            LayoutModifier::IntrinsicWidth { size, .. } => {
                let k = if k.is_width() {
                    if size == IntrinsicSize::Min {
                        Intrinsic::MinWidth
                    } else {
                        Intrinsic::MaxWidth
                    }
                } else {
                    k
                };
                self.intrinsic(node, next, k, arg)
            }
            LayoutModifier::IntrinsicHeight { size, .. } => {
                let k = if !k.is_width() {
                    if size == IntrinsicSize::Min {
                        Intrinsic::MinHeight
                    } else {
                        Intrinsic::MaxHeight
                    }
                } else {
                    k
                };
                self.intrinsic(node, next, k, arg)
            }
            LayoutModifier::VerticalScroll => {
                let arg = if k.is_width() {
                    Constraints::INFINITY
                } else {
                    arg
                };
                self.intrinsic(node, next, k, arg)
            }
            LayoutModifier::HorizontalScroll => {
                let arg = if k.is_width() {
                    arg
                } else {
                    Constraints::INFINITY
                };
                self.intrinsic(node, next, k, arg)
            }
            _ => {
                // NodeMeasuringIntrinsics: intrínsecas por defecto.
                let c = if k.is_width() {
                    Constraints::new(0, Constraints::INFINITY, 0, arg)
                } else {
                    Constraints::new(0, arg, 0, Constraints::INFINITY)
                };
                let c = self.cons(node, c)?;
                let (w, h, _) = self.modifier_measure(node, i, c, Mode::Intrinsic(k))?;
                self.intrinsic_layout(node, w, h, k)
            }
        }
    }
}

/// `AspectRatioNode.findSize`: `(0, 0)` si ninguna combinación sirve.
fn find_aspect_size(c: Constraints, ratio: f32, match_height_first: bool) -> (i32, i32) {
    let try_max_width = |enforce: bool| -> (i32, i32) {
        let max_w = c.max_width;
        if max_w != Constraints::INFINITY {
            let h = round_f32(max_w as f32 / ratio);
            if h > 0 && (!enforce || satisfied(c, max_w, h)) {
                return (max_w, h);
            }
        }
        (0, 0)
    };
    let try_max_height = |enforce: bool| -> (i32, i32) {
        let max_h = c.max_height;
        if max_h != Constraints::INFINITY {
            let w = round_f32(max_h as f32 * ratio);
            if w > 0 && (!enforce || satisfied(c, w, max_h)) {
                return (w, max_h);
            }
        }
        (0, 0)
    };
    let try_min_width = |enforce: bool| -> (i32, i32) {
        let min_w = c.min_width;
        let h = round_f32(min_w as f32 / ratio);
        if h > 0 && (!enforce || satisfied(c, min_w, h)) {
            return (min_w, h);
        }
        (0, 0)
    };
    let try_min_height = |enforce: bool| -> (i32, i32) {
        let min_h = c.min_height;
        let w = round_f32(min_h as f32 * ratio);
        if w > 0 && (!enforce || satisfied(c, w, min_h)) {
            return (w, min_h);
        }
        (0, 0)
    };
    let order: [&dyn Fn(bool) -> (i32, i32); 4] = if !match_height_first {
        [
            &try_max_width,
            &try_max_height,
            &try_min_width,
            &try_min_height,
        ]
    } else {
        [
            &try_max_height,
            &try_max_width,
            &try_min_height,
            &try_min_width,
        ]
    };
    for enforce in [true, false] {
        for f in order {
            let s = f(enforce);
            if s != (0, 0) {
                return s;
            }
        }
    }
    (0, 0)
}

/// `Constraints.isSatisfiedBy(width, height)` de `AspectRatio.kt`.
fn satisfied(c: Constraints, w: i32, h: i32) -> bool {
    w >= c.min_width && w <= c.max_width && h >= c.min_height && h <= c.max_height
}
