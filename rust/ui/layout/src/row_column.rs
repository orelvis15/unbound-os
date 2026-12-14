//! `Row` y `Column`.
//!
//! Portado de androidx `compose/foundation/foundation-layout` 1.13.0:
//! `RowColumnMeasurePolicy.kt` (`RowColumnMeasurePolicy.measure`),
//! `RowColumnImpl.kt` (`CrossAxisAlignment`, `IntrinsicMeasureBlocks`,
//! `intrinsicMainAxisSize`, `intrinsicCrossAxisSize`), `Row.kt`
//! (`RowMeasurePolicy`, `createRowConstraints`) y `Column.kt`
//! (`ColumnMeasurePolicy`, `createColumnConstraints`). Las sumas que en Kotlin
//! son `Long` se hacen en `i64` y las de `Int` con aritmética envolvente.

use crate::constraints::{Constraints, coerce_in};
use crate::engine::{Engine, Intrinsic, UNSPECIFIED};
use crate::error::LayoutError;
use crate::modifier::CrossAxis;
use crate::tree::NodeKind;
use crate::units::{LayoutDirection, round_f32};

impl Engine<'_> {
    /// `createRowConstraints` / `createColumnConstraints`.
    #[allow(clippy::too_many_arguments)]
    fn rc_constraints(
        &self,
        node: u32,
        horizontal: bool,
        prioritizing: bool,
        main_min: i32,
        cross_min: i32,
        main_max: i32,
        cross_max: i32,
    ) -> Result<Constraints, LayoutError> {
        let c = if horizontal {
            Constraints::new(main_min, main_max, cross_min, cross_max)
        } else {
            Constraints::new(cross_min, cross_max, main_min, main_max)
        };
        if !prioritizing {
            return self.cons(node, c);
        }
        let r = if horizontal {
            Constraints::fit_prioritizing_width(
                c.min_width,
                c.max_width,
                c.min_height,
                c.max_height,
            )
        } else {
            Constraints::fit_prioritizing_height(
                c.min_width,
                c.max_width,
                c.min_height,
                c.max_height,
            )
        };
        r.map_err(|e| self.cons_error(node, c, e))
    }

    /// `RowColumnMeasurePolicy.measure` + `placeHelper` de Row/Column.
    pub(crate) fn row_column_measure(
        &mut self,
        node: u32,
        c: Constraints,
        horizontal: bool,
    ) -> Result<(i32, i32), LayoutError> {
        let nodes = self.nodes;
        let n = &nodes[node as usize];
        let arrangement = match n.kind {
            NodeKind::Row { arrangement, .. } | NodeKind::Column { arrangement, .. } => arrangement,
            _ => unreachable!("row_column_measure en un nodo que no es Row/Column"),
        };
        let (main_min, cross_min, main_max, cross_max) = if horizontal {
            (c.min_width, c.min_height, c.max_width, c.max_height)
        } else {
            (c.min_height, c.min_width, c.max_height, c.max_width)
        };
        let spacing_int = arrangement.spacing().round_to_px(self.density);
        let spacing_px = spacing_int as i64;
        let children = &n.children;
        let count = children.len();

        // Memoria de pila compartida: tamaños en el eje principal y posiciones.
        let base = self.scratch_len();
        self.scratch_grow(base + 2 * count);

        let mut total_weight = 0f32;
        let mut fixed_space = 0i32;
        let mut cross_space = 0i32;
        let mut weight_children = 0i32;
        let mut any_align_by = false;
        let mut space_after_last_no_weight = 0i32;

        // Primero los hijos sin peso.
        for (j, child) in children.iter().enumerate() {
            let ch = child.0;
            let (weight, _, cross) = self.prep(ch).pd.rc();
            any_align_by = any_align_by || matches!(cross, Some(CrossAxis::Line(_)));
            if weight > 0.0 {
                total_weight += weight;
                weight_children += 1;
            } else {
                let remaining = main_max.wrapping_sub(fixed_space);
                let cc = self.rc_constraints(
                    node,
                    horizontal,
                    false,
                    0,
                    0,
                    if main_max == Constraints::INFINITY {
                        Constraints::INFINITY
                    } else {
                        remaining.max(0)
                    },
                    cross_max,
                )?;
                let p = self.measure_coord(ch, 0, cc)?;
                let (pm, pc) = if horizontal { (p.w, p.h) } else { (p.h, p.w) };
                self.scratch_set(base + j, pm);
                space_after_last_no_weight = spacing_int.min(remaining.wrapping_sub(pm).max(0));
                fixed_space = fixed_space
                    .wrapping_add(pm)
                    .wrapping_add(space_after_last_no_weight);
                cross_space = cross_space.max(pc);
            }
        }

        let mut weighted_space = 0i32;
        if weight_children == 0 {
            // `fixedSpace` lleva un espaciado de más tras el último hijo.
            fixed_space = fixed_space.wrapping_sub(space_after_last_no_weight);
        } else {
            let target_space = if main_max != Constraints::INFINITY {
                main_max
            } else {
                main_min
            };
            let spacing_total = spacing_px.wrapping_mul((weight_children - 1) as i64);
            let remaining_to_target = ((target_space.wrapping_sub(fixed_space)) as i64)
                .wrapping_sub(spacing_total)
                .max(0);
            let weight_unit_space = remaining_to_target as f32 / total_weight;
            let mut remainder = remaining_to_target;
            for child in children {
                let (weight, _, _) = self.prep(child.0).pd.rc();
                remainder = remainder.wrapping_sub(round_f32(weight_unit_space * weight) as i64);
            }
            for (j, child) in children.iter().enumerate() {
                let ch = child.0;
                let (weight, fill, _) = self.prep(ch).pd.rc();
                if weight <= 0.0 {
                    continue;
                }
                // El resto del redondeo se reparte de uno en uno entre los
                // primeros hijos con peso.
                let remainder_unit = remainder.signum() as i32;
                remainder = remainder.wrapping_sub(remainder_unit as i64);
                let weighted_size = weight_unit_space * weight;
                let child_main = 0.max(round_f32(weighted_size).wrapping_add(remainder_unit));
                let cc = self.rc_constraints(
                    node,
                    horizontal,
                    true,
                    if fill && child_main != Constraints::INFINITY {
                        child_main
                    } else {
                        0
                    },
                    0,
                    child_main,
                    cross_max,
                )?;
                let p = self.measure_coord(ch, 0, cc)?;
                let (pm, pc) = if horizontal { (p.w, p.h) } else { (p.h, p.w) };
                self.scratch_set(base + j, pm);
                weighted_space = weighted_space.wrapping_add(pm);
                cross_space = cross_space.max(pc);
            }
            weighted_space = coerce_in(
                (weighted_space as i64).wrapping_add(spacing_total) as i32,
                0,
                main_max.wrapping_sub(fixed_space),
            );
        }

        // Alineación por líneas (alignBy / alignByBaseline).
        let mut before_line = 0i32;
        let mut after_line = 0i32;
        if any_align_by {
            for child in children {
                let ch = child.0;
                if let (_, _, Some(CrossAxis::Line(line))) = self.prep(ch).pd.rc() {
                    let pos = self.line_get(ch, line.index());
                    let cc = self.coord(ch, 0);
                    let pc = if horizontal { cc.h } else { cc.w };
                    before_line = before_line.max(if pos != UNSPECIFIED { pos } else { 0 });
                    after_line =
                        after_line.max(pc.wrapping_sub(if pos != UNSPECIFIED { pos } else { pc }));
                }
            }
        }

        let main_layout = fixed_space
            .wrapping_add(weighted_space)
            .max(0)
            .max(main_min);
        let cross_layout = cross_space
            .max(cross_min)
            .max(before_line.wrapping_add(after_line));

        // Posiciones en el eje principal.
        let density = self.density;
        let direction = self.direction;
        {
            let (sizes, positions) = self.scratch_split(base, count);
            if horizontal {
                arrangement.arrange_horizontal(density, main_layout, sizes, direction, positions);
            } else {
                arrangement.arrange_vertical(density, main_layout, sizes, positions);
            }
        }

        // Colocación (`placeable.place`, sin reflejo).
        let (default_vertical, default_horizontal) = match n.kind {
            NodeKind::Row {
                vertical_alignment, ..
            } => (Some(vertical_alignment), None),
            NodeKind::Column {
                horizontal_alignment,
                ..
            } => (None, Some(horizontal_alignment)),
            _ => unreachable!(),
        };
        for (j, child) in children.iter().enumerate() {
            let ch = child.0;
            let cc = self.coord(ch, 0);
            let item_cross = if horizontal { cc.h } else { cc.w };
            // Row alinea en vertical siempre con LTR; Column con la dirección.
            let dir = if horizontal {
                LayoutDirection::Ltr
            } else {
                self.direction
            };
            let cross_pos = match self.prep(ch).pd.rc().2 {
                Some(CrossAxis::Vertical(v)) => v.align(item_cross, cross_layout),
                Some(CrossAxis::Horizontal(h)) => h.align(item_cross, cross_layout, dir),
                Some(CrossAxis::Line(line)) => {
                    let pos = self.line_get(ch, line.index());
                    if pos != UNSPECIFIED {
                        let l = before_line.wrapping_sub(pos);
                        if dir == LayoutDirection::Rtl {
                            cross_layout.wrapping_sub(item_cross).wrapping_sub(l)
                        } else {
                            l
                        }
                    } else {
                        0
                    }
                }
                None => match (default_vertical, default_horizontal) {
                    (Some(v), _) => v.align(item_cross, cross_layout),
                    (_, Some(h)) => h.align(item_cross, cross_layout, dir),
                    _ => unreachable!(),
                },
            };
            let main_pos = self.scratch_get(base + count + j);
            if horizontal {
                self.place_child(ch, main_pos, cross_pos);
            } else {
                self.place_child(ch, cross_pos, main_pos);
            }
        }
        self.scratch_truncate(base);
        self.merge_lines(node);
        Ok(if horizontal {
            (main_layout, cross_layout)
        } else {
            (cross_layout, main_layout)
        })
    }

    /// Intrínsecas de Row/Column (`IntrinsicMeasureBlocks`).
    pub(crate) fn row_column_intrinsic(
        &mut self,
        node: u32,
        k: Intrinsic,
        arg: i32,
    ) -> Result<i32, LayoutError> {
        let (horizontal, arrangement) = match self.nodes[node as usize].kind {
            NodeKind::Row { arrangement, .. } => (true, arrangement),
            NodeKind::Column { arrangement, .. } => (false, arrangement),
            _ => unreachable!(),
        };
        let spacing = arrangement.spacing().round_to_px(self.density);
        use Intrinsic::*;
        match (horizontal, k) {
            (true, MinWidth) => self.intrinsic_main_axis(node, MinWidth, arg, spacing),
            (true, MaxWidth) => self.intrinsic_main_axis(node, MaxWidth, arg, spacing),
            (false, MinHeight) => self.intrinsic_main_axis(node, MinHeight, arg, spacing),
            (false, MaxHeight) => self.intrinsic_main_axis(node, MaxHeight, arg, spacing),
            (true, MinHeight) => self.intrinsic_cross_axis(node, MaxWidth, MinHeight, arg, spacing),
            (true, MaxHeight) => self.intrinsic_cross_axis(node, MaxWidth, MaxHeight, arg, spacing),
            (false, MinWidth) => self.intrinsic_cross_axis(node, MaxHeight, MinWidth, arg, spacing),
            (false, MaxWidth) => self.intrinsic_cross_axis(node, MaxHeight, MaxWidth, arg, spacing),
        }
    }

    /// `intrinsicMainAxisSize`.
    fn intrinsic_main_axis(
        &mut self,
        node: u32,
        main: Intrinsic,
        cross_available: i32,
        spacing: i32,
    ) -> Result<i32, LayoutError> {
        let nodes = self.nodes;
        let children = &nodes[node as usize].children;
        if children.is_empty() {
            return Ok(0);
        }
        let mut weight_unit_space = 0i32;
        let mut fixed_space = 0i32;
        let mut total_weight = 0f32;
        for child in children {
            let ch = child.0;
            let (weight, _, _) = self.prep(ch).pd.rc();
            let size = self.intrinsic(ch, 0, main, cross_available)?;
            if weight == 0.0 {
                fixed_space = fixed_space.wrapping_add(size);
            } else if weight > 0.0 {
                total_weight += weight;
                weight_unit_space = weight_unit_space.max(round_f32(size as f32 / weight));
            }
        }
        Ok(round_f32(weight_unit_space as f32 * total_weight)
            .wrapping_add(fixed_space)
            .wrapping_add((children.len() as i32 - 1).wrapping_mul(spacing)))
    }

    /// `intrinsicCrossAxisSize`.
    fn intrinsic_cross_axis(
        &mut self,
        node: u32,
        main: Intrinsic,
        cross: Intrinsic,
        main_available: i32,
        spacing: i32,
    ) -> Result<i32, LayoutError> {
        let nodes = self.nodes;
        let children = &nodes[node as usize].children;
        if children.is_empty() {
            return Ok(0);
        }
        let mut fixed_space =
            ((children.len() as i32 - 1).wrapping_mul(spacing)).min(main_available);
        let mut cross_max = 0i32;
        let mut total_weight = 0f32;
        for child in children {
            let ch = child.0;
            let (weight, _, _) = self.prep(ch).pd.rc();
            if weight == 0.0 {
                let remaining = if main_available == Constraints::INFINITY {
                    Constraints::INFINITY
                } else {
                    main_available.wrapping_sub(fixed_space)
                };
                let main_space = self
                    .intrinsic(ch, 0, main, Constraints::INFINITY)?
                    .min(remaining);
                fixed_space = fixed_space.wrapping_add(main_space);
                cross_max = cross_max.max(self.intrinsic(ch, 0, cross, main_space)?);
            } else if weight > 0.0 {
                total_weight += weight;
            }
        }
        let weight_unit_space = if total_weight == 0.0 {
            0
        } else if main_available == Constraints::INFINITY {
            Constraints::INFINITY
        } else {
            round_f32(main_available.wrapping_sub(fixed_space).max(0) as f32 / total_weight)
        };
        for child in children {
            let ch = child.0;
            let (weight, _, _) = self.prep(ch).pd.rc();
            if weight > 0.0 {
                let arg = if weight_unit_space != Constraints::INFINITY {
                    round_f32(weight_unit_space as f32 * weight)
                } else {
                    Constraints::INFINITY
                };
                cross_max = cross_max.max(self.intrinsic(ch, 0, cross, arg)?);
            }
        }
        Ok(cross_max)
    }
}
