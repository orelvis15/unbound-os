//! Modificadores que afectan a la medida y la colocación.
//!
//! Cada variante corresponde a un elemento de modificador de Compose; la
//! cadena de un nodo se aplica en orden, igual que `Modifier.a().b()`: el
//! primero es el más externo. Los de diseño crean un coordinador cada uno
//! (`LayoutModifierNodeCoordinator`); los de datos para el padre
//! (`ParentDataModifierNode`) no miden nada y solo los lee el padre.

use crate::alignment::{Alignment, Horizontal, Vertical};
use crate::units::Dp;

/// `IntrinsicSize` de `Modifier.width(IntrinsicSize.Min)` y compañía.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum IntrinsicSize {
    Min,
    Max,
}

/// Ejes de `fillMax*` (`Direction` de `Size.kt`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FillDirection {
    Horizontal,
    Vertical,
    Both,
}

/// Línea de alineación horizontal por la que alinear hijos de `Row`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BaselineLine {
    /// `FirstBaseline` (al combinar hijos gana el mínimo).
    First,
    /// `LastBaseline` (al combinar hijos gana el máximo).
    Last,
}

impl BaselineLine {
    pub(crate) const fn index(self) -> usize {
        match self {
            BaselineLine::First => 0,
            BaselineLine::Last => 1,
        }
    }
}

/// Alineación propia de un hijo (`Modifier.align` de cada ámbito).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ChildAlignment {
    /// `BoxScope.align(alignment)`.
    Box(Alignment),
    /// `RowScope.align(alignment: Alignment.Vertical)`.
    Vertical(Vertical),
    /// `ColumnScope.align(alignment: Alignment.Horizontal)`.
    Horizontal(Horizontal),
}

impl From<Alignment> for ChildAlignment {
    fn from(a: Alignment) -> Self {
        ChildAlignment::Box(a)
    }
}

impl From<Vertical> for ChildAlignment {
    fn from(a: Vertical) -> Self {
        ChildAlignment::Vertical(a)
    }
}

impl From<Horizontal> for ChildAlignment {
    fn from(a: Horizontal) -> Self {
        ChildAlignment::Horizontal(a)
    }
}

/// Un elemento de la cadena de modificadores de un nodo.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LayoutModifier {
    // --- Modificadores de diseño -------------------------------------------
    /// `Modifier.padding(start, top, end, bottom)` (respeta RTL).
    Padding {
        start: Dp,
        top: Dp,
        end: Dp,
        bottom: Dp,
    },
    /// `Modifier.absolutePadding(left, top, right, bottom)`.
    AbsolutePadding {
        left: Dp,
        top: Dp,
        right: Dp,
        bottom: Dp,
    },
    /// `SizeElement`: `size`, `width`, `height`, `sizeIn`, `widthIn`,
    /// `heightIn` (`enforce_incoming = true`) y sus `required*`
    /// (`enforce_incoming = false`). [`Dp::UNSPECIFIED`] deja la cota libre.
    Size {
        min_width: Dp,
        max_width: Dp,
        min_height: Dp,
        max_height: Dp,
        enforce_incoming: bool,
    },
    /// `fillMaxWidth`, `fillMaxHeight` y `fillMaxSize` con su fracción.
    Fill {
        direction: FillDirection,
        fraction: f32,
    },
    /// `Modifier.wrapContentWidth(align, unbounded)`.
    WrapContentWidth { align: Horizontal, unbounded: bool },
    /// `Modifier.wrapContentHeight(align, unbounded)`.
    WrapContentHeight { align: Vertical, unbounded: bool },
    /// `Modifier.wrapContentSize(align, unbounded)`.
    WrapContentSize { align: Alignment, unbounded: bool },
    /// `Modifier.defaultMinSize(minWidth, minHeight)`.
    DefaultMinSize { min_width: Dp, min_height: Dp },
    /// `Modifier.offset(x, y)` (respeta RTL).
    Offset { x: Dp, y: Dp },
    /// `Modifier.absoluteOffset(x, y)`.
    AbsoluteOffset { x: Dp, y: Dp },
    /// `Modifier.aspectRatio(ratio, matchHeightConstraintsFirst)`.
    AspectRatio {
        ratio: f32,
        match_height_constraints_first: bool,
    },
    /// `Modifier.width(IntrinsicSize)` (`enforce_incoming = true`) y
    /// `requiredWidth(IntrinsicSize)` (`false`).
    IntrinsicWidth {
        size: IntrinsicSize,
        enforce_incoming: bool,
    },
    /// `Modifier.height(IntrinsicSize)` y `requiredHeight(IntrinsicSize)`.
    IntrinsicHeight {
        size: IntrinsicSize,
        enforce_incoming: bool,
    },
    /// `Modifier.verticalScroll(state)` con desplazamiento 0: el anfitrión
    /// desplaza de forma nativa. Ver [`crate::NodeLayout::viewport`].
    VerticalScroll,
    /// `Modifier.horizontalScroll(state)` con desplazamiento 0.
    HorizontalScroll,

    // --- Datos para el padre ------------------------------------------------
    /// `RowScope/ColumnScope.weight(weight, fill)`.
    Weight { weight: f32, fill: bool },
    /// `Modifier.align(...)` del ámbito del padre.
    Align(ChildAlignment),
    /// `BoxScope.matchParentSize()`.
    MatchParentSize,
    /// `RowScope.alignByBaseline()` (= `alignBy(FirstBaseline)`).
    AlignByBaseline,
    /// `RowScope.alignBy(FirstBaseline | LastBaseline)`.
    AlignBy(BaselineLine),
}

impl LayoutModifier {
    /// ¿Crea un coordinador de diseño? (Los demás son datos para el padre.)
    pub const fn is_layout(&self) -> bool {
        !matches!(
            self,
            LayoutModifier::Weight { .. }
                | LayoutModifier::Align(_)
                | LayoutModifier::MatchParentSize
                | LayoutModifier::AlignByBaseline
                | LayoutModifier::AlignBy(_)
        )
    }

    // Constructores con los nombres de la API de Compose.

    /// `padding(all)`.
    pub const fn padding(all: Dp) -> Self {
        LayoutModifier::Padding {
            start: all,
            top: all,
            end: all,
            bottom: all,
        }
    }

    /// `padding(horizontal, vertical)`.
    pub const fn padding_hv(horizontal: Dp, vertical: Dp) -> Self {
        LayoutModifier::Padding {
            start: horizontal,
            top: vertical,
            end: horizontal,
            bottom: vertical,
        }
    }

    /// `padding(start, top, end, bottom)`.
    pub const fn padding_each(start: Dp, top: Dp, end: Dp, bottom: Dp) -> Self {
        LayoutModifier::Padding {
            start,
            top,
            end,
            bottom,
        }
    }

    /// `absolutePadding(left, top, right, bottom)`.
    pub const fn absolute_padding(left: Dp, top: Dp, right: Dp, bottom: Dp) -> Self {
        LayoutModifier::AbsolutePadding {
            left,
            top,
            right,
            bottom,
        }
    }

    const fn size_element(
        min_width: Dp,
        max_width: Dp,
        min_height: Dp,
        max_height: Dp,
        enforce_incoming: bool,
    ) -> Self {
        LayoutModifier::Size {
            min_width,
            max_width,
            min_height,
            max_height,
            enforce_incoming,
        }
    }

    /// `size(size)`.
    pub const fn size(size: Dp) -> Self {
        Self::size_element(size, size, size, size, true)
    }

    /// `size(width, height)`.
    pub const fn size_wh(width: Dp, height: Dp) -> Self {
        Self::size_element(width, width, height, height, true)
    }

    /// `width(width)`.
    pub const fn width(width: Dp) -> Self {
        Self::size_element(width, width, Dp::UNSPECIFIED, Dp::UNSPECIFIED, true)
    }

    /// `height(height)`.
    pub const fn height(height: Dp) -> Self {
        Self::size_element(Dp::UNSPECIFIED, Dp::UNSPECIFIED, height, height, true)
    }

    /// `widthIn(min, max)`.
    pub const fn width_in(min: Dp, max: Dp) -> Self {
        Self::size_element(min, max, Dp::UNSPECIFIED, Dp::UNSPECIFIED, true)
    }

    /// `heightIn(min, max)`.
    pub const fn height_in(min: Dp, max: Dp) -> Self {
        Self::size_element(Dp::UNSPECIFIED, Dp::UNSPECIFIED, min, max, true)
    }

    /// `sizeIn(minWidth, minHeight, maxWidth, maxHeight)`.
    pub const fn size_in(min_width: Dp, min_height: Dp, max_width: Dp, max_height: Dp) -> Self {
        Self::size_element(min_width, max_width, min_height, max_height, true)
    }

    /// `requiredSize(size)`.
    pub const fn required_size(size: Dp) -> Self {
        Self::size_element(size, size, size, size, false)
    }

    /// `requiredSize(width, height)`.
    pub const fn required_size_wh(width: Dp, height: Dp) -> Self {
        Self::size_element(width, width, height, height, false)
    }

    /// `requiredWidth(width)`.
    pub const fn required_width(width: Dp) -> Self {
        Self::size_element(width, width, Dp::UNSPECIFIED, Dp::UNSPECIFIED, false)
    }

    /// `requiredHeight(height)`.
    pub const fn required_height(height: Dp) -> Self {
        Self::size_element(Dp::UNSPECIFIED, Dp::UNSPECIFIED, height, height, false)
    }

    /// `requiredWidthIn(min, max)`.
    pub const fn required_width_in(min: Dp, max: Dp) -> Self {
        Self::size_element(min, max, Dp::UNSPECIFIED, Dp::UNSPECIFIED, false)
    }

    /// `requiredHeightIn(min, max)`.
    pub const fn required_height_in(min: Dp, max: Dp) -> Self {
        Self::size_element(Dp::UNSPECIFIED, Dp::UNSPECIFIED, min, max, false)
    }

    /// `requiredSizeIn(minWidth, minHeight, maxWidth, maxHeight)`.
    pub const fn required_size_in(
        min_width: Dp,
        min_height: Dp,
        max_width: Dp,
        max_height: Dp,
    ) -> Self {
        Self::size_element(min_width, max_width, min_height, max_height, false)
    }

    /// `fillMaxWidth(fraction)`.
    pub const fn fill_max_width(fraction: f32) -> Self {
        LayoutModifier::Fill {
            direction: FillDirection::Horizontal,
            fraction,
        }
    }

    /// `fillMaxHeight(fraction)`.
    pub const fn fill_max_height(fraction: f32) -> Self {
        LayoutModifier::Fill {
            direction: FillDirection::Vertical,
            fraction,
        }
    }

    /// `fillMaxSize(fraction)`.
    pub const fn fill_max_size(fraction: f32) -> Self {
        LayoutModifier::Fill {
            direction: FillDirection::Both,
            fraction,
        }
    }

    /// `wrapContentWidth(align, unbounded)`.
    pub const fn wrap_content_width(align: Horizontal, unbounded: bool) -> Self {
        LayoutModifier::WrapContentWidth { align, unbounded }
    }

    /// `wrapContentHeight(align, unbounded)`.
    pub const fn wrap_content_height(align: Vertical, unbounded: bool) -> Self {
        LayoutModifier::WrapContentHeight { align, unbounded }
    }

    /// `wrapContentSize(align, unbounded)`.
    pub const fn wrap_content_size(align: Alignment, unbounded: bool) -> Self {
        LayoutModifier::WrapContentSize { align, unbounded }
    }

    /// `defaultMinSize(minWidth, minHeight)`.
    pub const fn default_min_size(min_width: Dp, min_height: Dp) -> Self {
        LayoutModifier::DefaultMinSize {
            min_width,
            min_height,
        }
    }

    /// `offset(x, y)`.
    pub const fn offset(x: Dp, y: Dp) -> Self {
        LayoutModifier::Offset { x, y }
    }

    /// `absoluteOffset(x, y)`.
    pub const fn absolute_offset(x: Dp, y: Dp) -> Self {
        LayoutModifier::AbsoluteOffset { x, y }
    }

    /// `aspectRatio(ratio, matchHeightConstraintsFirst)`.
    pub const fn aspect_ratio(ratio: f32, match_height_constraints_first: bool) -> Self {
        LayoutModifier::AspectRatio {
            ratio,
            match_height_constraints_first,
        }
    }

    /// `width(IntrinsicSize)`.
    pub const fn width_intrinsic(size: IntrinsicSize) -> Self {
        LayoutModifier::IntrinsicWidth {
            size,
            enforce_incoming: true,
        }
    }

    /// `height(IntrinsicSize)`.
    pub const fn height_intrinsic(size: IntrinsicSize) -> Self {
        LayoutModifier::IntrinsicHeight {
            size,
            enforce_incoming: true,
        }
    }

    /// `requiredWidth(IntrinsicSize)`.
    pub const fn required_width_intrinsic(size: IntrinsicSize) -> Self {
        LayoutModifier::IntrinsicWidth {
            size,
            enforce_incoming: false,
        }
    }

    /// `requiredHeight(IntrinsicSize)`.
    pub const fn required_height_intrinsic(size: IntrinsicSize) -> Self {
        LayoutModifier::IntrinsicHeight {
            size,
            enforce_incoming: false,
        }
    }

    /// `weight(weight, fill)`.
    pub const fn weight(weight: f32, fill: bool) -> Self {
        LayoutModifier::Weight { weight, fill }
    }

    /// `align(...)` de cualquier ámbito.
    pub fn align(alignment: impl Into<ChildAlignment>) -> Self {
        LayoutModifier::Align(alignment.into())
    }
}

/// Alineación en el eje cruzado leída de los datos del padre
/// (`CrossAxisAlignment` de `RowColumnImpl.kt`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum CrossAxis {
    Vertical(Vertical),
    Horizontal(Horizontal),
    /// `AlignmentLineCrossAxisAlignment` (relativa a los hermanos).
    Line(BaselineLine),
}

/// Datos para el padre resultantes de la cadena, con la misma combinación que
/// `NodeCoordinator.parentData` (androidx `compose/ui/ui` 1.13.0): se aplican
/// del último modificador al primero y cada `modifyParentData` recibe el
/// resultado anterior, así que en caso de conflicto gana el más externo.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub(crate) enum ParentData {
    #[default]
    None,
    /// `FillParentData` de `fillMax*` (solo lo leen `FlowRow`/`FlexBox`).
    Fill,
    /// `RowColumnParentData`.
    RowColumn {
        weight: f32,
        fill: bool,
        cross: Option<CrossAxis>,
    },
    /// `BoxChildDataNode`.
    Box {
        alignment: Alignment,
        match_parent_size: bool,
    },
}

impl ParentData {
    fn row_column(self) -> (f32, bool, Option<CrossAxis>) {
        match self {
            ParentData::RowColumn {
                weight,
                fill,
                cross,
            } => (weight, fill, cross),
            _ => (0.0, true, None),
        }
    }

    /// Combina un modificador de la cadena (`modifyParentData`).
    pub(crate) fn apply(self, m: &LayoutModifier) -> ParentData {
        match *m {
            LayoutModifier::Weight { weight, fill } => {
                let (_, _, cross) = self.row_column();
                // `weight.coerceAtMost(Float.MAX_VALUE)` en `RowScope.weight`.
                ParentData::RowColumn {
                    weight: weight.min(f32::MAX),
                    fill,
                    cross,
                }
            }
            LayoutModifier::Align(ChildAlignment::Vertical(v)) => {
                self.with_cross(CrossAxis::Vertical(v))
            }
            LayoutModifier::Align(ChildAlignment::Horizontal(h)) => {
                self.with_cross(CrossAxis::Horizontal(h))
            }
            LayoutModifier::AlignByBaseline => {
                self.with_cross(CrossAxis::Line(BaselineLine::First))
            }
            LayoutModifier::AlignBy(line) => self.with_cross(CrossAxis::Line(line)),
            // `BoxChildDataNode.modifyParentData` devuelve el propio nodo.
            LayoutModifier::Align(ChildAlignment::Box(alignment)) => ParentData::Box {
                alignment,
                match_parent_size: false,
            },
            LayoutModifier::MatchParentSize => ParentData::Box {
                alignment: Alignment::Center,
                match_parent_size: true,
            },
            // `FillNode` también es `ParentDataModifierNode`.
            LayoutModifier::Fill { .. } => match self {
                ParentData::None | ParentData::Fill => ParentData::Fill,
                other => other,
            },
            _ => self,
        }
    }

    fn with_cross(self, cross: CrossAxis) -> ParentData {
        let (weight, fill, _) = self.row_column();
        ParentData::RowColumn {
            weight,
            fill,
            cross: Some(cross),
        }
    }

    /// Peso, `fill` y alineación cruzada tal como los lee `Row`/`Column`.
    pub(crate) fn rc(self) -> (f32, bool, Option<CrossAxis>) {
        self.row_column()
    }

    /// `matchParentSize` y alineación propia tal como los lee `Box`.
    pub(crate) fn box_data(self) -> (bool, Option<Alignment>) {
        match self {
            ParentData::Box {
                alignment,
                match_parent_size,
            } => (match_parent_size, Some(alignment)),
            _ => (false, None),
        }
    }
}
