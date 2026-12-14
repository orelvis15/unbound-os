//! Listas perezosas verticales (`LazyColumn`): medida, desplazamiento,
//! posición por clave y valores de accesibilidad.
//!
//! Portado de androidx `compose/foundation/foundation` 1.13.0 (fuentes
//! idénticas en Compose Multiplatform 1.13.0, el oráculo de `oracle/`):
//!
//! - `lazy/LazyListMeasure.kt`: `measureLazyList`, `createItemsBeforeList`,
//!   `createItemsAfterList` y `calculateItemsOffsets`;
//! - `lazy/LazyListMeasuredItem.kt` y `lazy/LazyListMeasuredItemProvider.kt`;
//! - `lazy/LazyList.kt`: la política de medida de `rememberLazyListMeasurePolicy`
//!   (rellenos, restricciones de los elementos y desplazamiento visual);
//! - `lazy/LazyListState.kt`: `onScroll`, `applyMeasureResult`,
//!   `snapToItemIndexInternal` y `Saver`;
//! - `lazy/LazyListMeasureResult.kt`: `copyWithScrollDeltaWithoutRemeasure`;
//! - `lazy/LazyListScrollPosition.kt`, `lazy/layout/LazyLayoutNearestRangeState.kt`,
//!   `lazy/layout/LazyLayoutKeyIndexMap.kt` (`NearestRangeKeyIndexMap`) y
//!   `lazy/layout/LazyLayoutItemProvider.kt` (`findIndexByKey`);
//! - `lazy/LazyListSemantics.kt`, `lazy/LazyLayoutSemanticState.kt` y
//!   `lazy/layout/LazyLayoutSemantics.kt`;
//! - `gestures/ScrollableState.kt` (`DefaultScrollableState.scrollBy`) y
//!   `CheckScrollableContainerConstraints.kt`.
//!
//! Derivado de AOSP/androidx bajo Apache-2.0 (ver `NOTICE`).
//!
//! # Modelo
//!
//! Compose reparte el comportamiento de una `LazyColumn` entre la función
//! `measureLazyList` y el estado `LazyListState`, y ese estado guarda datos
//! ocultos que cambian resultados: la clave del primer elemento visible, el
//! ancla de la ventana en la que se buscan claves, el desplazamiento
//! fraccionario pendiente (`scrollToBeConsumed`) y la última medida, con la que
//! un desplazamiento pequeño se aplica sin volver a medir. [`LazyListState`]
//! porta ese estado y sus operaciones; el anfitrión guarda uno por lista.
//!
//! El anfitrión aporta los elementos con [`LazyItems`]: la clave de cualquier
//! índice (siempre disponible) y la medida de los que ya ha compuesto. Si el
//! algoritmo necesita un elemento sin componer, la operación no cambia el
//! estado y devuelve en `missing` los índices que faltan; el anfitrión los
//! compone y repite la misma llamada con los mismos argumentos. El resultado
//! final es el de Compose.
//!
//! Cuando una medida mueve la ventana de búsqueda por clave, Compose vuelve a
//! medir (la escritura de `nearestRange` invalida la medida que lo leyó). El
//! port hace esa segunda medida dentro de la misma operación; Compose la hace
//! en el mismo fotograma o en el siguiente según el anfitrión, y en algún
//! caso la pierde (ver `LazyListState::measure_and_settle`).
//!
//! Fuera de alcance: animaciones (`animateItem`), cabeceras fijas, orden
//! inverso, listas horizontales, precarga, elementos fijados (`pinnedItems`) y
//! la pasada de anticipación (`lookahead`).

use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::ops::Range;

use crate::alignment::Horizontal;
use crate::arrangement::Arrangement;
use crate::constraints::{Constraints, ConstraintsError};
use crate::units::{Density, Dp, LayoutDirection, Size, round_f32};

/// `NearestItemsSlidingWindowSize` (`LazyListScrollPosition.kt`): la ventana
/// de búsqueda por clave avanza a saltos de 30 elementos.
const NEAREST_ITEMS_SLIDING_WINDOW_SIZE: usize = 30;

/// `NearestItemsExtraItemCount`: elementos que la ventana añade a cada lado.
const NEAREST_ITEMS_EXTRA_ITEM_COUNT: usize = 100;

// --- Elementos -------------------------------------------------------------------

/// El elemento pedido aún no está compuesto.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct NotComposed;

/// Origen de los elementos de la lista.
///
/// Equivale al `LazyListItemProvider` de Compose más la subcomposición:
/// `key` es `getKey(index)` y `measure` es componer el elemento y medir su
/// nodo raíz (`LazyListMeasuredItemProvider.getAndMeasure`).
pub trait LazyItems {
    /// Clave del elemento `index`, para cualquier índice válido, esté o no
    /// compuesto: Compose busca la clave del primer elemento visible en una
    /// ventana de hasta 230 índices a su alrededor tras cada cambio de datos.
    ///
    /// Las claves deben ser únicas en la lista (Compose lanza una excepción con
    /// claves repetidas). Para elementos sin clave propia, Compose usa
    /// `DefaultLazyKey(index)`: el equivalente es una clave derivada del índice
    /// que no pueda coincidir con ninguna clave del usuario.
    fn key(&mut self, index: usize) -> u64;

    /// Mide el elemento `index` con `constraints` (las que Compose pasa a cada
    /// elemento: ancho máximo de la lista menos el relleno horizontal, alto
    /// infinito, mínimos a cero) o devuelve [`NotComposed`] si aún no está
    /// compuesto. Un elemento sin nodos mide `Size::new(0, 0)`. El tamaño se
    /// lleva dentro de `constraints` como hace `Placeable` con el suyo.
    ///
    /// Debe ser determinista dentro de una misma llamada al estado; la lista
    /// no lo llama dos veces para el mismo índice en una pasada.
    fn measure(&mut self, index: usize, constraints: Constraints) -> Result<Size, NotComposed>;
}

/// Adaptador de dos cierres a [`LazyItems`]: `measure` devuelve `None` si el
/// elemento no está compuesto.
pub struct LazyItemsFn<K, M> {
    pub key: K,
    pub measure: M,
}

impl<K, M> LazyItems for LazyItemsFn<K, M>
where
    K: FnMut(usize) -> u64,
    M: FnMut(usize, Constraints) -> Option<Size>,
{
    fn key(&mut self, index: usize) -> u64 {
        (self.key)(index)
    }

    fn measure(&mut self, index: usize, constraints: Constraints) -> Result<Size, NotComposed> {
        (self.measure)(index, constraints).ok_or(NotComposed)
    }
}

// --- Parámetros ------------------------------------------------------------------

/// Relleno del contenido (`contentPadding: PaddingValues`) en píxeles.
///
/// `start` y `end` son relativos a la dirección de lectura, como en
/// `PaddingValues(start, top, end, bottom)`. Compose redondea cada lado por
/// separado con `roundToPx` ([`LazyContentPadding::from_dp`]). Ningún lado
/// puede ser negativo (`PaddingValues` lo rechaza).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct LazyContentPadding {
    pub start: i32,
    pub top: i32,
    pub end: i32,
    pub bottom: i32,
}

impl LazyContentPadding {
    /// Desde dp, con el redondeo de Compose (`Dp.roundToPx` por lado).
    pub fn from_dp(start: Dp, top: Dp, end: Dp, bottom: Dp, density: Density) -> Self {
        LazyContentPadding {
            start: start.round_to_px(density),
            top: top.round_to_px(density),
            end: end.round_to_px(density),
            bottom: bottom.round_to_px(density),
        }
    }
}

/// Parámetros de una `LazyColumn`, ya en píxeles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LazyColumnParams {
    /// Restricciones que recibe la lista. El alto máximo debe estar acotado.
    pub constraints: Constraints,
    /// `contentPadding`.
    pub content_padding: LazyContentPadding,
    /// Espacio entre elementos en píxeles:
    /// `Arrangement.spacedBy(d)` da `d.round_to_px(density)`; el
    /// `Arrangement.Top` por defecto da 0. Puede ser negativo.
    pub spacing: i32,
    /// `horizontalAlignment` (por defecto `Alignment.Start`).
    pub horizontal_alignment: Horizontal,
    /// `LocalLayoutDirection`.
    pub layout_direction: LayoutDirection,
    /// `beyondBoundsItemCount`: elementos que se componen y colocan antes y
    /// después de los visibles. `LazyColumn` usa 0 en Android y escritorio
    /// (`defaultLazyListBeyondBoundsItemCount`).
    pub beyond_bounds_item_count: usize,
}

impl LazyColumnParams {
    /// Los valores por defecto de `LazyColumn` con estas restricciones.
    pub const fn new(constraints: Constraints) -> Self {
        LazyColumnParams {
            constraints,
            content_padding: LazyContentPadding {
                start: 0,
                top: 0,
                end: 0,
                bottom: 0,
            },
            spacing: 0,
            horizontal_alignment: Horizontal::Start,
            layout_direction: LayoutDirection::Ltr,
            beyond_bounds_item_count: 0,
        }
    }
}

/// Casos en que Compose lanzaría una excepción.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LazyListError {
    /// `checkScrollableContainerConstraints`: "Vertically scrollable component
    /// was measured with an infinity maximum height constraints".
    InfiniteHeight,
    /// `PaddingValues`: "Padding must be non-negative".
    NegativeContentPadding,
    /// Restricciones inválidas o no representables (las de la lista o las de
    /// sus elementos).
    Constraints(ConstraintsError),
    /// La acción de accesibilidad `scrollToIndex` con un índice fuera de
    /// `[0, count)`: "Can't scroll to index $index, it is out of bounds".
    IndexOutOfBounds { index: usize, count: usize },
}

impl fmt::Display for LazyListError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            LazyListError::InfiniteHeight => {
                write!(f, "lista vertical medida con alto máximo infinito")
            }
            LazyListError::NegativeContentPadding => write!(f, "relleno de contenido negativo"),
            LazyListError::Constraints(e) => write!(f, "restricciones inválidas: {e:?}"),
            LazyListError::IndexOutOfBounds { index, count } => {
                write!(f, "índice {index} fuera de [0, {count})")
            }
        }
    }
}

impl std::error::Error for LazyListError {}

// --- Resultado -------------------------------------------------------------------

/// Un elemento colocado.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LazyListItem {
    pub index: usize,
    pub key: u64,
    /// `LazyListItemInfo.offset`: posición en el eje principal relativa al
    /// principio del contenido (después de `before_content_padding`).
    pub offset: i32,
    /// Posición en la que se coloca, en coordenadas de la lista (relleno
    /// incluido): `x` = relleno izquierdo + alineación horizontal; `y` =
    /// `offset` + relleno superior.
    pub x: i32,
    pub y: i32,
    /// Tamaño medido.
    pub size: Size,
}

/// Resultado de una medida (`LazyListMeasureResult`, que también es el
/// `LazyListLayoutInfo` de `LazyListState.layoutInfo`).
#[derive(Clone, Debug, PartialEq)]
pub struct LazyListLayout {
    /// `firstVisibleItem?.index ?: 0`.
    pub first_visible_item_index: usize,
    /// `firstVisibleItemScrollOffset`.
    pub first_visible_item_scroll_offset: i32,
    /// Clave del primer elemento visible (`None` sin elementos).
    pub first_visible_item_key: Option<u64>,
    /// Desplazamiento consumido en esta pasada con el signo interno de Compose
    /// (negativo = hacia delante).
    pub consumed_scroll: f32,
    pub can_scroll_forward: bool,
    pub can_scroll_backward: bool,
    /// Tamaño de la lista, relleno incluido (`viewportSize`).
    pub size: Size,
    /// Elementos colocados en el orden en que Compose los coloca (que es el
    /// orden de dibujo): los de `beyond_bounds_item_count` anteriores en
    /// orden descendente, los visibles y los posteriores.
    pub items: Vec<LazyListItem>,
    /// `items[visible]` es `visibleItemsInfo` (orden ascendente de índice).
    pub visible: Range<usize>,
    /// `totalItemsCount`.
    pub total_items_count: usize,
    /// `viewportStartOffset` (= -`before_content_padding`).
    pub viewport_start_offset: i32,
    /// `viewportEndOffset`.
    pub viewport_end_offset: i32,
    pub before_content_padding: i32,
    pub after_content_padding: i32,
    /// `mainAxisItemSpacing`.
    pub main_axis_item_spacing: i32,
    /// Índices que la pasada necesitó y el anfitrión no ha compuesto. Si es
    /// `Some`, el estado no cambió y el resto de campos es provisional
    /// (calculado con tamaños estimados): hay que componerlos y repetir la
    /// llamada.
    pub missing: Option<Range<usize>>,
    /// `remeasureNeeded`: se compusieron elementos que no quedaron visibles;
    /// impide el desplazamiento sin medida.
    remeasure_needed: bool,
    /// Posición en `items` de `firstVisibleItem`.
    first_item_pos: Option<usize>,
}

impl LazyListLayout {
    /// `EmptyLazyListMeasureResult`: el valor de `layoutInfo` antes de la
    /// primera medida.
    const fn empty() -> Self {
        LazyListLayout {
            first_visible_item_index: 0,
            first_visible_item_scroll_offset: 0,
            first_visible_item_key: None,
            consumed_scroll: 0.0,
            can_scroll_forward: false,
            can_scroll_backward: false,
            size: Size::new(0, 0),
            items: Vec::new(),
            visible: 0..0,
            total_items_count: 0,
            viewport_start_offset: 0,
            viewport_end_offset: 0,
            before_content_padding: 0,
            after_content_padding: 0,
            main_axis_item_spacing: 0,
            missing: None,
            remeasure_needed: false,
            first_item_pos: None,
        }
    }

    /// `visibleItemsInfo`.
    pub fn visible_items_info(&self) -> &[LazyListItem] {
        &self.items[self.visible.clone()]
    }

    /// `mainAxisSizeWithSpacings` de un elemento de esta medida: tamaño más el
    /// espacio que lo sigue (ninguno tras el último de la lista), nunca
    /// negativo.
    fn size_with_spacings(&self, item: &LazyListItem) -> i32 {
        let spacing = if item.index + 1 == self.total_items_count {
            0
        } else {
            self.main_axis_item_spacing
        };
        item.size.height.wrapping_add(spacing).max(0)
    }

    /// Alto medio de los visibles, para estimar los que faltan.
    fn average_visible_height(&self) -> Option<i32> {
        let visible = self.visible_items_info();
        if visible.is_empty() {
            return None;
        }
        let sum: i64 = visible.iter().map(|i| i64::from(i.size.height)).sum();
        Some((sum / visible.len() as i64) as i32)
    }

    /// `LazyListMeasureResult.copyWithScrollDeltaWithoutRemeasure`: aplica
    /// `delta` moviendo los elementos visibles si no cambia el primer elemento
    /// ni entra o sale ninguno de la ventana. Devuelve `false` (sin cambiar
    /// nada) si hace falta medir.
    ///
    /// Como en Compose, solo se desplazan los elementos de `visibleItemsInfo`:
    /// los colocados por `beyond_bounds_item_count` se quedan donde estaban.
    fn scroll_without_remeasure(&mut self, delta: i32) -> bool {
        if self.remeasure_needed || self.visible.is_empty() {
            return false;
        }
        let Some(first_pos) = self.first_item_pos else {
            return false;
        };
        let new_offset = self.first_visible_item_scroll_offset.wrapping_sub(delta);
        let first_size = self.size_with_spacings(&self.items[first_pos]);
        if !(0..first_size).contains(&new_offset) {
            // Cambiaría el primer elemento visible.
            return false;
        }
        let first = &self.items[self.visible.start];
        let last = &self.items[self.visible.end - 1];
        let can_apply = if delta < 0 {
            // Hacia delante.
            let to_first_change = first
                .offset
                .wrapping_add(self.size_with_spacings(first))
                .wrapping_sub(self.viewport_start_offset);
            let to_last_change = last
                .offset
                .wrapping_add(self.size_with_spacings(last))
                .wrapping_sub(self.viewport_end_offset);
            to_first_change.min(to_last_change) > delta.wrapping_neg()
        } else {
            // Hacia atrás.
            let to_first_change = self.viewport_start_offset.wrapping_sub(first.offset);
            let to_last_change = self.viewport_end_offset.wrapping_sub(last.offset);
            to_first_change.min(to_last_change) > delta
        };
        if !can_apply {
            return false;
        }
        for item in &mut self.items[self.visible.clone()] {
            // `LazyListMeasuredItem.applyScrollDelta`.
            item.offset = item.offset.wrapping_add(delta);
            item.y = item.y.wrapping_add(delta);
        }
        self.first_visible_item_scroll_offset = new_offset;
        // Tras desplazarse hacia atrás siempre se puede avanzar.
        self.can_scroll_forward = self.can_scroll_forward || delta > 0;
        self.consumed_scroll = delta as f32;
        self.can_scroll_backward = self.first_visible_item_index != 0 || new_offset != 0;
        true
    }
}

/// Resultado de [`LazyListState::scroll_by`].
#[derive(Clone, Debug, PartialEq)]
pub struct LazyScroll {
    /// Desplazamiento consumido, con el signo de `scrollBy` (positivo = hacia
    /// delante). Es 0 si `missing` es `Some`.
    pub consumed: f32,
    /// Ver [`LazyListLayout::missing`]: si es `Some`, el estado no cambió y
    /// hay que repetir la llamada tras componer esos índices.
    pub missing: Option<Range<usize>>,
}

/// Valores de accesibilidad de la lista (`LazyLayoutSemanticState` de
/// `LazyListSemantics.kt` y `LazyLayoutSemanticsModifierNode`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LazyListSemantics {
    /// `CollectionInfo(rowCount = totalItemsCount, columnCount = 1)`, con el
    /// `totalItemsCount` de la última medida.
    pub row_count: usize,
    pub column_count: usize,
    /// `verticalScrollAxisRange.value`: `estimatedLazyScrollOffset`,
    /// `firstVisibleItemScrollOffset + firstVisibleItemIndex * 500` (aritmética
    /// de `Int`), como `Float`. Es una pseudoposición: Compose no conoce el
    /// tamaño de los elementos fuera de la ventana.
    pub scroll_value: f32,
    /// `verticalScrollAxisRange.maxValue`: `scroll_value + 100` si se puede
    /// avanzar, si no `scroll_value`.
    pub scroll_max_value: f32,
    /// `ScrollAxisRange.reverseScrolling` (siempre `false` sin orden inverso).
    pub reverse_scrolling: bool,
    /// `getScrollViewportLength`: alto de la lista menos los rellenos
    /// superior e inferior.
    pub viewport_length: f32,
    /// `isTraversalGroup` (siempre `true`).
    pub is_traversal_group: bool,
}

/// `estimatedLazyScrollOffset` (`LazyLayoutSemantics.kt`).
fn estimated_lazy_scroll_offset(index: usize, offset: i32) -> f32 {
    offset.wrapping_add((index as i32).wrapping_mul(500)) as f32
}

/// `indexForKey` de la semántica (`LazyLayoutSemanticsModifierNode`): busca la
/// clave en toda la lista, en orden, sin la ventana de [`LazyListState`].
pub fn index_for_key<I: LazyItems + ?Sized>(
    items: &mut I,
    item_count: usize,
    key: u64,
) -> Option<usize> {
    (0..item_count).find(|&i| items.key(i) == key)
}

// --- Estado ------------------------------------------------------------------------

/// Elemento medido (`LazyListMeasuredItem` de un solo `Placeable`).
#[derive(Clone, Copy, Debug)]
struct MeasuredItem {
    index: usize,
    key: u64,
    /// `crossAxisSize`.
    width: i32,
    /// `size` (eje principal).
    height: i32,
    /// Espacio tras el elemento (0 para el último de la lista).
    spacing: i32,
}

impl MeasuredItem {
    /// `mainAxisSizeWithSpacings`.
    fn size_with_spacings(&self) -> i32 {
        self.height.wrapping_add(self.spacing).max(0)
    }
}

/// Memoria de trabajo reutilizada entre pasadas.
#[derive(Clone, Debug, Default)]
struct Scratch {
    /// Caché de la pasada: clave y tamaño (`None` si no estaba compuesto).
    cache: HashMap<usize, (u64, Option<Size>)>,
    visible: VecDeque<MeasuredItem>,
    extra_before: Vec<MeasuredItem>,
    extra_after: Vec<MeasuredItem>,
    positioned: Vec<(MeasuredItem, i32)>,
    sizes: Vec<i32>,
    offsets: Vec<i32>,
}

/// Estado de una `LazyColumn` (`LazyListState` + `LazyListScrollPosition`).
///
/// No tiene referencias ni tiempos de vida y es `Send`. Para sobrevivir a la
/// muerte del proceso como `rememberLazyListState`, guardar
/// [`LazyListState::save`] y recrear con [`LazyListState::restore`].
#[derive(Clone, Debug)]
pub struct LazyListState {
    // LazyListScrollPosition.
    index: usize,
    scroll_offset: i32,
    had_first_not_empty_layout: bool,
    last_known_first_item_key: Option<u64>,
    /// `LazyLayoutNearestRangeState.lastFirstVisibleItem`: ancla de la ventana
    /// de búsqueda por clave.
    nearest_range_anchor: usize,
    // LazyListState.
    scroll_to_be_consumed: f32,
    can_scroll_forward: bool,
    can_scroll_backward: bool,
    /// `layoutInfo`: la última medida completa.
    layout: LazyListLayout,
    /// Pasada en curso (o la provisional si faltan elementos).
    pending: LazyListLayout,
    /// `layoutInfo` anterior a la operación en curso, para deshacerla si una
    /// pasada repetida necesita elementos sin componer.
    spare: LazyListLayout,
    scratch: Scratch,
}

/// Los campos escalares de [`LazyListState`], para deshacer una operación.
#[derive(Clone, Copy)]
struct Scalars {
    index: usize,
    scroll_offset: i32,
    had_first_not_empty_layout: bool,
    last_known_first_item_key: Option<u64>,
    nearest_range_anchor: usize,
    scroll_to_be_consumed: f32,
    can_scroll_forward: bool,
    can_scroll_backward: bool,
}

impl Default for LazyListState {
    fn default() -> Self {
        LazyListState::new(0, 0)
    }
}

impl LazyListState {
    /// `LazyListState(firstVisibleItemIndex, firstVisibleItemScrollOffset)`.
    pub fn new(first_visible_item_index: usize, first_visible_item_scroll_offset: i32) -> Self {
        LazyListState {
            index: first_visible_item_index,
            scroll_offset: first_visible_item_scroll_offset,
            had_first_not_empty_layout: false,
            last_known_first_item_key: None,
            nearest_range_anchor: first_visible_item_index,
            scroll_to_be_consumed: 0.0,
            can_scroll_forward: false,
            can_scroll_backward: false,
            layout: LazyListLayout::empty(),
            pending: LazyListLayout::empty(),
            spare: LazyListLayout::empty(),
            scratch: Scratch::default(),
        }
    }

    /// `LazyListState.Saver`: guarda `(firstVisibleItemIndex,
    /// firstVisibleItemScrollOffset)`.
    pub fn save(&self) -> (usize, i32) {
        (self.index, self.scroll_offset)
    }

    /// `LazyListState.Saver`: recrea el estado guardado con
    /// [`LazyListState::save`].
    pub fn restore(saved: (usize, i32)) -> Self {
        LazyListState::new(saved.0, saved.1)
    }

    /// `firstVisibleItemIndex`.
    pub fn first_visible_item_index(&self) -> usize {
        self.index
    }

    /// `firstVisibleItemScrollOffset`.
    pub fn first_visible_item_scroll_offset(&self) -> i32 {
        self.scroll_offset
    }

    /// Clave que se usará para seguir al primer elemento visible si cambian
    /// los datos (`lastKnownFirstItemKey`); `None` tras
    /// [`LazyListState::request_scroll_to_item`] o sin elementos.
    pub fn first_visible_item_key(&self) -> Option<u64> {
        self.last_known_first_item_key
    }

    /// `canScrollForward`.
    pub fn can_scroll_forward(&self) -> bool {
        self.can_scroll_forward
    }

    /// `canScrollBackward`.
    pub fn can_scroll_backward(&self) -> bool {
        self.can_scroll_backward
    }

    /// `layoutInfo`: la última medida completa (vacía antes de la primera).
    pub fn layout_info(&self) -> &LazyListLayout {
        &self.layout
    }

    /// La política de medida de `LazyColumn`: sigue al primer elemento visible
    /// por clave si cambiaron los datos (`updateScrollPositionIfTheFirstItemWasMoved`),
    /// mide (`measureLazyList`) consumiendo el desplazamiento pendiente y
    /// aplica el resultado (`applyMeasureResult`). Si la medida movió la
    /// ventana de búsqueda por clave, mide otra vez, como Compose (ver
    /// `measure_and_settle`).
    ///
    /// Llamar cuando Compose mediría: al cambiar los datos, las restricciones o
    /// los parámetros, y tras [`LazyListState::request_scroll_to_item`]. No es
    /// idempotente: una medida consume la fracción de píxel pendiente de
    /// [`LazyListState::scroll_by`] si llega a medio píxel hacia delante, y
    /// recalcula el ancho con solo los elementos que mide.
    ///
    /// Si el resultado trae `missing`, el estado no cambió: componer esos
    /// índices y repetir la llamada.
    pub fn measure<I: LazyItems + ?Sized>(
        &mut self,
        item_count: usize,
        params: &LazyColumnParams,
        items: &mut I,
    ) -> Result<&LazyListLayout, LazyListError> {
        let pending = self.scroll_to_be_consumed;
        if self.measure_and_settle(item_count, params, items, pending, |_| {})? {
            Ok(&self.layout)
        } else {
            Ok(&self.pending)
        }
    }

    /// `ScrollableState.scrollBy(value)` (y `dispatchRawDelta`): desplaza
    /// `delta` píxeles, positivo hacia delante (el contenido sube), y devuelve
    /// lo consumido con el mismo signo. Porta `LazyListState.onScroll`: no hace
    /// nada si no se puede desplazar en ese sentido, guarda la fracción de
    /// píxel pendiente para el siguiente desplazamiento, aplica los
    /// desplazamientos pequeños sin medir y, si no, mide con los datos
    /// actuales (incluido el seguimiento por clave).
    ///
    /// Requiere una medida previa (Compose espera a la primera). Si el
    /// resultado trae `missing`, el estado no cambió: componer esos índices y
    /// repetir la llamada con el mismo `delta`.
    pub fn scroll_by<I: LazyItems + ?Sized>(
        &mut self,
        delta: f32,
        item_count: usize,
        params: &LazyColumnParams,
        items: &mut I,
    ) -> Result<LazyScroll, LazyListError> {
        // DefaultScrollableState.scrollBy.
        if delta.is_nan() {
            return Ok(LazyScroll {
                consumed: 0.0,
                missing: None,
            });
        }
        // `ScrollableState { -onScroll(-it) }`.
        let distance = -delta;
        // LazyListState.onScroll.
        if distance < 0.0 && !self.can_scroll_forward || distance > 0.0 && !self.can_scroll_backward
        {
            return Ok(LazyScroll {
                consumed: -0.0,
                missing: None,
            });
        }
        debug_assert!(
            self.scroll_to_be_consumed.abs() <= 0.5,
            "entered drag with non-zero pending scroll"
        );
        let to_be_consumed = self.scroll_to_be_consumed + distance;
        if to_be_consumed.abs() > 0.5 {
            let int_delta = round_f32(to_be_consumed);
            if self.layout.scroll_without_remeasure(int_delta) {
                self.scroll_to_be_consumed = to_be_consumed;
                self.apply_measure_result(true);
            } else {
                // remeasurement.forceRemeasure(); la medida que repite Compose
                // llega después de que `onScroll` devuelva lo consumido.
                let mut consumed = 0.0;
                let done =
                    self.measure_and_settle(item_count, params, items, to_be_consumed, |s| {
                        consumed = s.finish_scroll(distance);
                    })?;
                return Ok(if done {
                    LazyScroll {
                        consumed: -consumed,
                        missing: None,
                    }
                } else {
                    LazyScroll {
                        consumed: 0.0,
                        missing: self.pending.missing.clone(),
                    }
                });
            }
        } else {
            self.scroll_to_be_consumed = to_be_consumed;
        }
        Ok(LazyScroll {
            consumed: -self.finish_scroll(distance),
            missing: None,
        })
    }

    /// El final de `LazyListState.onScroll`: lo consumido de `distance` (con
    /// el signo interno) y la fracción que queda pendiente.
    fn finish_scroll(&mut self, distance: f32) -> f32 {
        if self.scroll_to_be_consumed.abs() <= 0.5 {
            // Se consumió todo: la fracción queda pendiente para después.
            distance
        } else {
            // No se consumió todo: se devuelve el resto.
            let consumed = distance - self.scroll_to_be_consumed;
            self.scroll_to_be_consumed = 0.0;
            consumed
        }
    }

    /// `requestScrollToItem(index, scrollOffset)`: la próxima medida pondrá
    /// `index` al principio desplazado `scroll_offset` (positivo = más arriba)
    /// en vez de seguir al primer elemento por clave.
    pub fn request_scroll_to_item(&mut self, index: usize, scroll_offset: i32) {
        // snapToItemIndexInternal -> requestPositionAndForgetLastKnownKey.
        self.update(index, scroll_offset);
        self.last_known_first_item_key = None;
    }

    /// `scrollToItem(index, scrollOffset)`: [`LazyListState::request_scroll_to_item`]
    /// y una medida inmediata. Si faltan elementos, la petición queda hecha:
    /// basta repetir esta llamada (o [`LazyListState::measure`]) tras
    /// componerlos.
    pub fn scroll_to_item<I: LazyItems + ?Sized>(
        &mut self,
        index: usize,
        scroll_offset: i32,
        item_count: usize,
        params: &LazyColumnParams,
        items: &mut I,
    ) -> Result<&LazyListLayout, LazyListError> {
        self.request_scroll_to_item(index, scroll_offset);
        self.measure(item_count, params, items)
    }

    /// Valores de accesibilidad de la lista.
    pub fn semantics(&self) -> LazyListSemantics {
        let scroll_value = estimated_lazy_scroll_offset(self.index, self.scroll_offset);
        // estimatedLazyMaxScrollOffset.
        let scroll_max_value = if self.can_scroll_forward {
            scroll_value + 100.0
        } else {
            scroll_value
        };
        let padding = self
            .layout
            .before_content_padding
            .wrapping_add(self.layout.after_content_padding);
        LazyListSemantics {
            row_count: self.layout.total_items_count,
            column_count: 1,
            scroll_value,
            scroll_max_value,
            reverse_scrolling: false,
            viewport_length: self.layout.size.height.wrapping_sub(padding) as f32,
            is_traversal_group: true,
        }
    }

    /// La acción de accesibilidad `scrollToIndex`: exige `index < item_count`
    /// y hace `scrollToItem(index)`.
    pub fn semantic_scroll_to_index<I: LazyItems + ?Sized>(
        &mut self,
        index: usize,
        item_count: usize,
        params: &LazyColumnParams,
        items: &mut I,
    ) -> Result<&LazyListLayout, LazyListError> {
        if index >= item_count {
            return Err(LazyListError::IndexOutOfBounds {
                index,
                count: item_count,
            });
        }
        self.scroll_to_item(index, 0, item_count, params, items)
    }

    // --- Internos -----------------------------------------------------------------

    /// `LazyListScrollPosition.update`.
    fn update(&mut self, index: usize, scroll_offset: i32) {
        self.index = index;
        self.nearest_range_anchor = index;
        self.scroll_offset = scroll_offset;
    }

    fn scalars(&self) -> Scalars {
        Scalars {
            index: self.index,
            scroll_offset: self.scroll_offset,
            had_first_not_empty_layout: self.had_first_not_empty_layout,
            last_known_first_item_key: self.last_known_first_item_key,
            nearest_range_anchor: self.nearest_range_anchor,
            scroll_to_be_consumed: self.scroll_to_be_consumed,
            can_scroll_forward: self.can_scroll_forward,
            can_scroll_backward: self.can_scroll_backward,
        }
    }

    fn set_scalars(&mut self, s: Scalars) {
        self.index = s.index;
        self.scroll_offset = s.scroll_offset;
        self.had_first_not_empty_layout = s.had_first_not_empty_layout;
        self.last_known_first_item_key = s.last_known_first_item_key;
        self.nearest_range_anchor = s.nearest_range_anchor;
        self.scroll_to_be_consumed = s.scroll_to_be_consumed;
        self.can_scroll_forward = s.can_scroll_forward;
        self.can_scroll_backward = s.can_scroll_backward;
    }

    /// Una medida completa de la lista consumiendo `scroll_to_be_consumed`,
    /// con las pasadas que Compose encadena detrás.
    ///
    /// La política de medida lee el proveedor de elementos, un `derivedStateOf`
    /// que depende de `nearestRange` (`rememberLazyListItemProviderLambda`,
    /// `LazyListItemProvider.kt`), y `applyMeasureResult` escribe ese estado
    /// al final de la medida (`LazyListScrollPosition.update` ->
    /// `LazyLayoutNearestRangeState.update`). Si la ventana cambió, la
    /// escritura invalida la medida y Compose mide otra vez con la nueva
    /// posición. Esa pasada recalcula el ancho solo con los elementos que mide
    /// y puede consumir la fracción de desplazamiento pendiente, así que el
    /// resultado cambia. Se repite mientras la ventana se mueva.
    ///
    /// Cuándo llega la invalidación depende del anfitrión: en el oráculo de
    /// escritorio, en el mismo fotograma, en el siguiente o, si la entrega
    /// coincide con una subcomposición dentro de la medida, nunca (ver
    /// `LazyOracle.kt`). El port aplica siempre la pasada, de inmediato.
    ///
    /// `between` es lo que la operación hace con el estado entre la primera
    /// medida y las repetidas (el final de `onScroll`). Devuelve `false` si
    /// faltan elementos en cualquier pasada; entonces el estado queda como
    /// antes de la llamada y `self.pending` lleva la pasada provisional.
    fn measure_and_settle<I, F>(
        &mut self,
        item_count: usize,
        params: &LazyColumnParams,
        items: &mut I,
        scroll_to_be_consumed: f32,
        between: F,
    ) -> Result<bool, LazyListError>
    where
        I: LazyItems + ?Sized,
        F: FnOnce(&mut Self),
    {
        let saved = self.scalars();
        let mut read = nearest_items_range(self.nearest_range_anchor);
        let Some(moved_index) = self.pass(item_count, params, items, scroll_to_be_consumed)? else {
            return Ok(false);
        };
        self.scroll_to_be_consumed = scroll_to_be_consumed;
        self.commit(moved_index);
        between(self);
        let mut kept = false;
        // Cada pasada sin desplazamiento pendiente deja quieta la ventana; con
        // la fracción pendiente se mueve como mucho un píxel.
        for _ in 0..8 {
            let written = nearest_items_range(self.nearest_range_anchor);
            if written == read {
                return Ok(true);
            }
            read = written;
            if !kept {
                // `self.pending` tiene el `layoutInfo` anterior a la operación.
                std::mem::swap(&mut self.pending, &mut self.spare);
                kept = true;
            }
            let pending = self.scroll_to_be_consumed;
            match self.pass(item_count, params, items, pending)? {
                Some(moved_index) => self.commit(moved_index),
                None => {
                    self.set_scalars(saved);
                    std::mem::swap(&mut self.layout, &mut self.spare);
                    return Ok(false);
                }
            }
        }
        // No se ha visto nunca: se deja la última pasada.
        Ok(true)
    }

    /// Una pasada de la política de medida en `self.pending`, sin cambiar el
    /// estado. Devuelve el índice que dejó
    /// `updateScrollPositionIfTheFirstItemWasMoved`, o `None` si faltan
    /// elementos.
    fn pass<I: LazyItems + ?Sized>(
        &mut self,
        item_count: usize,
        params: &LazyColumnParams,
        items: &mut I,
        scroll_to_be_consumed: f32,
    ) -> Result<Option<usize>, LazyListError> {
        let input = PassInput {
            index: self.index,
            scroll_offset: self.scroll_offset,
            last_known_key: self.last_known_first_item_key,
            nearest_range_anchor: self.nearest_range_anchor,
            scroll_to_be_consumed,
            previous_average: self.layout.average_visible_height(),
        };
        let moved_index = measure_pass(
            &mut self.scratch,
            &mut self.pending,
            &input,
            item_count,
            params,
            items,
        )?;
        Ok(if self.pending.missing.is_some() {
            None
        } else {
            Some(moved_index)
        })
    }

    /// Aplica la pasada de `self.pending`.
    fn commit(&mut self, moved_index: usize) {
        // updateScrollPositionIfTheFirstItemWasMoved, que Compose aplica antes
        // de medir. Actualiza la ventana con el índice *anterior*, como el
        // original (LazyListScrollPosition.kt).
        if moved_index != self.index {
            let previous = self.index;
            self.index = moved_index;
            self.nearest_range_anchor = previous;
        }
        std::mem::swap(&mut self.layout, &mut self.pending);
        self.apply_measure_result(false);
    }

    /// `LazyListState.applyMeasureResult` con `self.layout` como resultado.
    fn apply_measure_result(&mut self, visible_items_stayed_the_same: bool) {
        self.can_scroll_backward = self.layout.can_scroll_backward;
        self.can_scroll_forward = self.layout.can_scroll_forward;
        self.scroll_to_be_consumed -= self.layout.consumed_scroll;
        if visible_items_stayed_the_same {
            // LazyListScrollPosition.updateScrollOffset.
            self.scroll_offset = self.layout.first_visible_item_scroll_offset;
        } else {
            // LazyListScrollPosition.updateFromMeasureResult: hasta la primera
            // medida con elementos se conservan el índice y el desplazamiento
            // iniciales.
            self.last_known_first_item_key = self.layout.first_visible_item_key;
            if self.had_first_not_empty_layout || self.layout.total_items_count > 0 {
                self.had_first_not_empty_layout = true;
                self.update(
                    self.layout.first_visible_item_index,
                    self.layout.first_visible_item_scroll_offset,
                );
            }
        }
    }
}

// --- Pasada de medida ------------------------------------------------------------

/// Lo que la pasada lee del estado.
struct PassInput {
    index: usize,
    scroll_offset: i32,
    last_known_key: Option<u64>,
    nearest_range_anchor: usize,
    scroll_to_be_consumed: f32,
    previous_average: Option<i32>,
}

/// `calculateNearestItemsRange` (`LazyLayoutNearestRangeState.kt`): rango
/// semiabierto de índices cuyas claves conoce el mapa clave -> índice.
fn nearest_items_range(first_visible_item: usize) -> Range<usize> {
    let sliding_window_start = NEAREST_ITEMS_SLIDING_WINDOW_SIZE
        * (first_visible_item / NEAREST_ITEMS_SLIDING_WINDOW_SIZE);
    let start = sliding_window_start.saturating_sub(NEAREST_ITEMS_EXTRA_ITEM_COUNT);
    let end =
        sliding_window_start + NEAREST_ITEMS_SLIDING_WINDOW_SIZE + NEAREST_ITEMS_EXTRA_ITEM_COUNT;
    start..end
}

/// `LazyLayoutItemProvider.findIndexByKey` con el `NearestRangeKeyIndexMap`
/// de `LazyListItemProvider`: la clave se busca primero en el índice anterior
/// y después solo dentro de la ventana de [`nearest_items_range`]; si no
/// aparece, se queda el índice anterior.
fn find_index_by_key<I: LazyItems + ?Sized>(
    items: &mut I,
    item_count: usize,
    key: Option<u64>,
    last_known_index: usize,
    nearest_range_anchor: usize,
) -> usize {
    let Some(key) = key else {
        // No hubo elementos en la medida anterior.
        return last_known_index;
    };
    if item_count == 0 {
        return last_known_index;
    }
    if last_known_index < item_count && items.key(last_known_index) == key {
        // Sigue en el mismo índice.
        return last_known_index;
    }
    // NearestRangeKeyIndexMap: `map[key] = i` en orden creciente, así que con
    // claves repetidas gana la última.
    let range = nearest_items_range(nearest_range_anchor);
    let last = (range.end - 1).min(item_count - 1);
    let mut found = None;
    if last >= range.start {
        for i in range.start..=last {
            if items.key(i) == key {
                found = Some(i);
            }
        }
    }
    // Si no se conoce el nuevo índice, se queda el anterior.
    found.unwrap_or(last_known_index)
}

/// `LazyListMeasuredItemProvider` sobre [`LazyItems`], con la caché de la
/// pasada y el registro de los elementos que faltan.
struct Provider<'a, I: ?Sized> {
    items: &'a mut I,
    cache: &'a mut HashMap<usize, (u64, Option<Size>)>,
    child_constraints: Constraints,
    items_count: usize,
    spacing: i32,
    missing: Option<(usize, usize)>,
    known_sum: i64,
    known_count: i64,
    estimate_fallback: i32,
}

impl<I: LazyItems + ?Sized> Provider<'_, I> {
    /// `getAndMeasure(index)`. Un elemento sin componer se anota en `missing`
    /// y se sustituye por una estimación (el alto medio de los medidos) para
    /// poder terminar la pasada y pedir de una vez todo lo que falta.
    fn get_and_measure(&mut self, index: usize) -> MeasuredItem {
        let (key, size) = match self.cache.get(&index) {
            Some(&entry) => entry,
            None => {
                let key = self.items.key(index);
                // Placeable.width/height: el tamaño medido dentro de las
                // restricciones.
                let size = self
                    .items
                    .measure(index, self.child_constraints)
                    .ok()
                    .map(|s| self.child_constraints.constrain_size(s));
                if let Some(s) = size {
                    self.known_sum += i64::from(s.height);
                    self.known_count += 1;
                }
                self.cache.insert(index, (key, size));
                (key, size)
            }
        };
        let size = size.unwrap_or_else(|| {
            self.missing = Some(match self.missing {
                None => (index, index),
                Some((lo, hi)) => (lo.min(index), hi.max(index)),
            });
            let estimate = if self.known_count > 0 {
                (self.known_sum / self.known_count) as i32
            } else {
                self.estimate_fallback
            };
            Size::new(0, estimate.max(1))
        });
        // LazyList.kt, createItem: todos los elementos salvo el último llevan
        // el espacio detrás.
        let spacing = if index == self.items_count - 1 {
            0
        } else {
            self.spacing
        };
        MeasuredItem {
            index,
            key,
            width: size.width,
            height: size.height,
            spacing,
        }
    }
}

/// Lo que `measureLazyList` recibe además del proveedor.
struct MeasureArgs {
    items_count: usize,
    main_axis_available_size: i32,
    before_content_padding: i32,
    after_content_padding: i32,
    space_between_items: i32,
    first_visible_item_index: usize,
    first_visible_item_scroll_offset: i32,
    scroll_to_be_consumed: f32,
    /// Las restricciones del contenido (sin rellenos).
    constraints: Constraints,
    beyond_bounds_item_count: usize,
}

/// Lo que `measureLazyList` devuelve; los elementos quedan en
/// `Scratch::positioned`.
struct Measured {
    first_item: Option<MeasuredItem>,
    first_item_pos: Option<usize>,
    first_visible_item_scroll_offset: i32,
    can_scroll_forward: bool,
    consumed_scroll: f32,
    layout_width: i32,
    layout_height: i32,
    viewport_start_offset: i32,
    viewport_end_offset: i32,
    remeasure_needed: bool,
    visible: Range<usize>,
}

impl LazyColumnParams {
    /// Restricciones con que la lista mide cada elemento
    /// (`LazyListMeasuredItemProvider.childConstraints`): el ancho del
    /// contenido y el eje principal sin límite. Sirve al anfitrión para volver
    /// a medir los elementos ya colocados sin medir la lista.
    pub fn item_constraints(&self) -> Result<Constraints, LazyListError> {
        let container = self
            .constraints
            .check()
            .map_err(LazyListError::Constraints)?;
        let p = self.content_padding;
        let content = container.offset((p.start.wrapping_add(p.end)).wrapping_neg(), 0);
        Constraints::new(0, content.max_width, 0, Constraints::INFINITY)
            .check()
            .map_err(LazyListError::Constraints)
    }
}

/// La política de medida de `rememberLazyListMeasurePolicy` (`LazyList.kt`)
/// para una lista vertical sin orden inverso, escrita en `out`. Devuelve el
/// índice que deja `updateScrollPositionIfTheFirstItemWasMoved`.
fn measure_pass<I: LazyItems + ?Sized>(
    s: &mut Scratch,
    out: &mut LazyListLayout,
    input: &PassInput,
    item_count: usize,
    params: &LazyColumnParams,
    items: &mut I,
) -> Result<usize, LazyListError> {
    let container = params
        .constraints
        .check()
        .map_err(LazyListError::Constraints)?;
    // checkScrollableContainerConstraints.
    if !container.has_bounded_height() {
        return Err(LazyListError::InfiniteHeight);
    }
    let padding = params.content_padding;
    if padding.start < 0 || padding.top < 0 || padding.end < 0 || padding.bottom < 0 {
        return Err(LazyListError::NegativeContentPadding);
    }
    // En vertical, el relleno horizontal es absoluto: calculateLeftPadding y
    // calculateRightPadding según la dirección.
    let (left, right) = match params.layout_direction {
        LayoutDirection::Ltr => (padding.start, padding.end),
        LayoutDirection::Rtl => (padding.end, padding.start),
    };
    let top = padding.top;
    let bottom = padding.bottom;
    let total_vertical = top.wrapping_add(bottom);
    let total_horizontal = left.wrapping_add(right);
    let before = top;
    let after = total_vertical.wrapping_sub(before);
    let content = container.offset(
        total_horizontal.wrapping_neg(),
        total_vertical.wrapping_neg(),
    );
    // Puede ser negativo si los rellenos superan el alto máximo.
    let main_axis_available_size = container.max_height.wrapping_sub(total_vertical);
    // LazyListMeasuredItemProvider.childConstraints: el eje principal sin
    // límite.
    let child_constraints = Constraints::new(0, content.max_width, 0, Constraints::INFINITY)
        .check()
        .map_err(LazyListError::Constraints)?;

    let first_visible_item_index = find_index_by_key(
        items,
        item_count,
        input.last_known_key,
        input.index,
        input.nearest_range_anchor,
    );

    s.cache.clear();
    let mut provider = Provider {
        items,
        cache: &mut s.cache,
        child_constraints,
        items_count: item_count,
        spacing: params.spacing,
        missing: None,
        known_sum: 0,
        known_count: 0,
        estimate_fallback: input
            .previous_average
            .unwrap_or(main_axis_available_size)
            .max(1),
    };
    let args = MeasureArgs {
        items_count: item_count,
        main_axis_available_size,
        before_content_padding: before,
        after_content_padding: after,
        space_between_items: params.spacing,
        first_visible_item_index,
        first_visible_item_scroll_offset: input.scroll_offset,
        scroll_to_be_consumed: input.scroll_to_be_consumed,
        constraints: content,
        beyond_bounds_item_count: params.beyond_bounds_item_count,
    };
    let m = measure_lazy_list(
        &mut provider,
        &mut s.visible,
        &mut s.extra_before,
        &mut s.extra_after,
        &mut s.positioned,
        &mut s.sizes,
        &mut s.offsets,
        &args,
    );
    let missing = provider.missing;

    out.items.clear();
    for &(item, offset) in &s.positioned {
        // LazyListMeasuredItem.position + place: alineación en el ancho del
        // contenido y desplazamiento visual (relleno izquierdo y superior).
        let x =
            params
                .horizontal_alignment
                .align(item.width, m.layout_width, params.layout_direction);
        out.items.push(LazyListItem {
            index: item.index,
            key: item.key,
            offset,
            x: x.wrapping_add(left),
            y: offset.wrapping_add(top),
            size: Size::new(item.width, item.height),
        });
    }
    out.first_visible_item_index = m.first_item.map_or(0, |i| i.index);
    out.first_visible_item_scroll_offset = m.first_visible_item_scroll_offset;
    out.first_visible_item_key = m.first_item.map(|i| i.key);
    out.consumed_scroll = m.consumed_scroll;
    out.can_scroll_forward = m.can_scroll_forward;
    out.can_scroll_backward =
        out.first_visible_item_index != 0 || m.first_visible_item_scroll_offset != 0;
    // El `layout` de LazyList.kt suma los rellenos.
    out.size = Size::new(
        container.constrain_width(m.layout_width.wrapping_add(total_horizontal)),
        container.constrain_height(m.layout_height.wrapping_add(total_vertical)),
    );
    out.visible = m.visible;
    out.total_items_count = item_count;
    out.viewport_start_offset = m.viewport_start_offset;
    out.viewport_end_offset = m.viewport_end_offset;
    out.before_content_padding = before;
    out.after_content_padding = after;
    out.main_axis_item_spacing = params.spacing;
    out.missing = missing.map(|(lo, hi)| lo..hi + 1);
    out.remeasure_needed = m.remeasure_needed;
    out.first_item_pos = m.first_item_pos;
    Ok(first_visible_item_index)
}

/// `measureLazyList` (`LazyListMeasure.kt`) para una lista vertical sin orden
/// inverso, sin animaciones, sin cabeceras fijas, sin elementos fijados y sin
/// anticipación. La aritmética entera es la de `Int` en Kotlin (con
/// desbordamiento circular).
#[allow(clippy::too_many_arguments)]
fn measure_lazy_list<I: LazyItems + ?Sized>(
    provider: &mut Provider<'_, I>,
    visible: &mut VecDeque<MeasuredItem>,
    extra_before: &mut Vec<MeasuredItem>,
    extra_after: &mut Vec<MeasuredItem>,
    positioned: &mut Vec<(MeasuredItem, i32)>,
    sizes: &mut Vec<i32>,
    offsets: &mut Vec<i32>,
    a: &MeasureArgs,
) -> Measured {
    let items_count = a.items_count;
    let before_content_padding = a.before_content_padding;
    let after_content_padding = a.after_content_padding;
    let space_between_items = a.space_between_items;
    positioned.clear();

    if items_count == 0 {
        // Sin datos: se olvida el desplazamiento y se informa tamaño mínimo.
        return Measured {
            first_item: None,
            first_item_pos: None,
            first_visible_item_scroll_offset: 0,
            can_scroll_forward: false,
            consumed_scroll: 0.0,
            layout_width: a.constraints.min_width,
            layout_height: a.constraints.min_height,
            viewport_start_offset: before_content_padding.wrapping_neg(),
            viewport_end_offset: a
                .main_axis_available_size
                .wrapping_add(after_content_padding),
            remeasure_needed: false,
            visible: 0..0,
        };
    }

    let mut current_first_item_index = a.first_visible_item_index;
    let mut current_first_item_scroll_offset = a.first_visible_item_scroll_offset;
    if current_first_item_index >= items_count {
        // Los datos cambiaron y ahora hay menos elementos que el índice al
        // que se había desplazado.
        current_first_item_index = items_count - 1;
        current_first_item_scroll_offset = 0;
    }

    // Lo que realmente se desplaza en esta pasada.
    let mut scroll_delta = round_f32(a.scroll_to_be_consumed);

    // Se aplica todo lo pedido; después se ve si no cabe.
    current_first_item_scroll_offset = current_first_item_scroll_offset.wrapping_sub(scroll_delta);

    // Por debajo del mínimo posible.
    if current_first_item_index == 0 && current_first_item_scroll_offset < 0 {
        scroll_delta = scroll_delta.wrapping_add(current_first_item_scroll_offset);
        current_first_item_scroll_offset = 0;
    }

    visible.clear();

    let min_offset =
        before_content_padding
            .wrapping_neg()
            .wrapping_add(if space_between_items < 0 {
                space_between_items
            } else {
                0
            });
    let max_offset = a.main_axis_available_size;

    // Se incluye el relleno inicial para componer los elementos que caen en
    // él (y neutralizar un espacio negativo); se quita antes de avanzar.
    current_first_item_scroll_offset = current_first_item_scroll_offset.wrapping_add(min_offset);

    let mut max_cross_axis = 0;
    let mut remeasure_needed = false;

    // Se desplazó hacia atrás o hay que llenar el relleno inicial: se
    // componen los anteriores al primero.
    while current_first_item_scroll_offset < 0 && current_first_item_index > 0 {
        let previous = current_first_item_index - 1;
        let item = provider.get_and_measure(previous);
        visible.push_front(item);
        max_cross_axis = max_cross_axis.max(item.width);
        current_first_item_scroll_offset =
            current_first_item_scroll_offset.wrapping_add(item.size_with_spacings());
        current_first_item_index = previous;
    }

    // No había bastantes elementos antes: no se consumió todo.
    if current_first_item_scroll_offset < min_offset {
        let not_consumed = min_offset.wrapping_sub(current_first_item_scroll_offset);
        current_first_item_scroll_offset = min_offset;
        scroll_delta = scroll_delta.wrapping_sub(not_consumed);
    }

    // Se quita el relleno añadido.
    current_first_item_scroll_offset = current_first_item_scroll_offset.wrapping_sub(min_offset);

    let mut index = current_first_item_index;
    let max_main_axis = max_offset.wrapping_add(after_content_padding).max(0);
    let mut current_main_axis_offset = current_first_item_scroll_offset.wrapping_neg();

    // Primero se saltan los ya compuestos hacia atrás.
    let mut index_in_visible = 0;
    while index_in_visible < visible.len() {
        if current_main_axis_offset >= max_main_axis {
            // Queda fuera y no será visible.
            visible.remove(index_in_visible);
            remeasure_needed = true;
        } else {
            index += 1;
            current_main_axis_offset = current_main_axis_offset
                .wrapping_add(visible[index_in_visible].size_with_spacings());
            index_in_visible += 1;
        }
    }

    // Después se componen hacia delante hasta llenar la ventana. Siempre queda
    // al menos un elemento, aunque los rellenos ocupen todo.
    while index < items_count
        && (current_main_axis_offset < max_main_axis
            || current_main_axis_offset <= 0 // llenando el relleno inicial
            || visible.is_empty())
    {
        let item = provider.get_and_measure(index);
        current_main_axis_offset = current_main_axis_offset.wrapping_add(item.size_with_spacings());

        if current_main_axis_offset <= min_offset && index != items_count - 1 {
            // Fuera de la ventana: avanza el primer elemento visible.
            current_first_item_index = index + 1;
            current_first_item_scroll_offset =
                current_first_item_scroll_offset.wrapping_sub(item.size_with_spacings());
            remeasure_needed = true;
        } else {
            max_cross_axis = max_cross_axis.max(item.width);
            visible.push_back(item);
        }

        index += 1;
    }

    // No se llenó la ventana desde el primer elemento: se retrocede si hay
    // elementos antes.
    if current_main_axis_offset < max_offset {
        let to_scroll_back = max_offset.wrapping_sub(current_main_axis_offset);
        current_first_item_scroll_offset =
            current_first_item_scroll_offset.wrapping_sub(to_scroll_back);
        current_main_axis_offset = current_main_axis_offset.wrapping_add(to_scroll_back);
        while current_first_item_scroll_offset < before_content_padding
            && current_first_item_index > 0
        {
            let previous = current_first_item_index - 1;
            let item = provider.get_and_measure(previous);
            visible.push_front(item);
            max_cross_axis = max_cross_axis.max(item.width);
            current_first_item_scroll_offset =
                current_first_item_scroll_offset.wrapping_add(item.size_with_spacings());
            current_first_item_index = previous;
        }
        scroll_delta = scroll_delta.wrapping_add(to_scroll_back);
        if current_first_item_scroll_offset < 0 {
            scroll_delta = scroll_delta.wrapping_add(current_first_item_scroll_offset);
            current_main_axis_offset =
                current_main_axis_offset.wrapping_add(current_first_item_scroll_offset);
            current_first_item_scroll_offset = 0;
        }
    }

    // Lo consumido: `scrollDelta` puede ser menor que lo pedido (no había
    // bastantes elementos) o mayor (cambiaron tamaños o datos); en esos casos
    // se informa lo pedido.
    let requested = round_f32(a.scroll_to_be_consumed);
    let consumed_scroll = if requested.signum() == scroll_delta.signum()
        && requested.wrapping_abs() >= scroll_delta.wrapping_abs()
    {
        scroll_delta as f32
    } else {
        a.scroll_to_be_consumed
    };

    // requirePrecondition: "negative currentFirstItemScrollOffset".
    debug_assert!(current_first_item_scroll_offset >= 0);
    let visible_items_scroll_offset = current_first_item_scroll_offset.wrapping_neg();
    let mut first_pos = 0;

    // Los elementos que caen enteros en el relleno inicial no cuentan para la
    // posición del estado (primer elemento y desplazamiento).
    if before_content_padding > 0 || space_between_items < 0 {
        for i in 0..visible.len() {
            let size = visible[i].size_with_spacings();
            if current_first_item_scroll_offset != 0
                && size <= current_first_item_scroll_offset
                && i != visible.len() - 1
            {
                current_first_item_scroll_offset =
                    current_first_item_scroll_offset.wrapping_sub(size);
                first_pos = i + 1;
            } else {
                break;
            }
        }
    }

    // createItemsBeforeList (sin elementos fijados).
    extra_before.clear();
    let start = current_first_item_index.saturating_sub(a.beyond_bounds_item_count);
    for i in (start..current_first_item_index).rev() {
        extra_before.push(provider.get_and_measure(i));
    }
    for item in extra_before.iter() {
        max_cross_axis = max_cross_axis.max(item.width);
    }

    // createItemsAfterList (sin elementos fijados).
    extra_after.clear();
    let last_visible = visible.back().map_or(0, |i| i.index);
    let end = last_visible
        .saturating_add(a.beyond_bounds_item_count)
        .min(items_count - 1);
    for i in last_visible + 1..=end {
        extra_after.push(provider.get_and_measure(i));
    }
    for item in extra_after.iter() {
        max_cross_axis = max_cross_axis.max(item.width);
    }

    let layout_width = a.constraints.constrain_width(max_cross_axis);
    let layout_height = a.constraints.constrain_height(current_main_axis_offset);

    // calculateItemsOffsets.
    let main_axis_layout_size = layout_height;
    let has_spare_space = current_main_axis_offset < main_axis_layout_size.min(max_offset);
    let visible_range = if has_spare_space {
        // checkPrecondition "non-zero itemsScrollOffset" y requirePrecondition
        // "no extra items": se cumplen siempre que sobra espacio.
        debug_assert!(visible_items_scroll_offset == 0);
        debug_assert!(extra_before.is_empty() && extra_after.is_empty());
        sizes.clear();
        sizes.extend(visible.iter().map(|i| i.height));
        offsets.clear();
        offsets.resize(sizes.len(), 0);
        // verticalArrangement.arrange: `Arrangement.spacedBy(spacing)`
        // (`Arrangement.Top` coloca igual con espacio 0). Con densidad 1 el
        // espacio en dp es el mismo número de píxeles.
        Arrangement::SpacedBy(Dp(space_between_items as f32)).arrange_vertical(
            Density::new(1.0, 1.0),
            main_axis_layout_size,
            sizes,
            offsets,
        );
        for (item, &offset) in visible.iter().zip(offsets.iter()) {
            positioned.push((*item, offset));
        }
        0..visible.len()
    } else {
        let mut current = visible_items_scroll_offset;
        for item in extra_before.iter() {
            current = current.wrapping_sub(item.size_with_spacings());
            positioned.push((*item, current));
        }
        current = visible_items_scroll_offset;
        for item in visible.iter() {
            positioned.push((*item, current));
            current = current.wrapping_add(item.size_with_spacings());
        }
        for item in extra_after.iter() {
            positioned.push((*item, current));
            current = current.wrapping_add(item.size_with_spacings());
        }
        extra_before.len()..extra_before.len() + visible.len()
    };

    Measured {
        first_item: visible.get(first_pos).copied(),
        first_item_pos: Some(visible_range.start + first_pos),
        first_visible_item_scroll_offset: current_first_item_scroll_offset,
        can_scroll_forward: index < items_count || current_main_axis_offset > max_offset,
        consumed_scroll,
        layout_width,
        layout_height,
        viewport_start_offset: before_content_padding.wrapping_neg(),
        viewport_end_offset: max_offset.wrapping_add(after_content_padding),
        remeasure_needed,
        visible: visible_range,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Elementos de alto fijo por índice, todos compuestos.
    struct Fixed {
        heights: Vec<i32>,
        keys: Vec<u64>,
        composed: Option<Range<usize>>,
    }

    impl Fixed {
        fn new(heights: Vec<i32>) -> Self {
            let keys = (0..heights.len() as u64).map(|k| k + 1000).collect();
            Fixed {
                heights,
                keys,
                composed: None,
            }
        }
    }

    impl LazyItems for Fixed {
        fn key(&mut self, index: usize) -> u64 {
            self.keys[index]
        }

        fn measure(&mut self, index: usize, c: Constraints) -> Result<Size, NotComposed> {
            if let Some(r) = &self.composed
                && !r.contains(&index)
            {
                return Err(NotComposed);
            }
            Ok(Size::new(c.max_width, self.heights[index]))
        }
    }

    fn params(height: i32) -> LazyColumnParams {
        LazyColumnParams::new(Constraints::new(0, 100, 0, height))
    }

    fn indices(layout: &LazyListLayout) -> Vec<usize> {
        layout
            .visible_items_info()
            .iter()
            .map(|i| i.index)
            .collect()
    }

    #[test]
    fn fills_viewport_and_scrolls() {
        let mut items = Fixed::new(vec![30; 20]);
        let mut state = LazyListState::new(0, 0);
        let p = params(100);
        let l = state.measure(20, &p, &mut items).unwrap();
        assert_eq!(indices(l), [0, 1, 2, 3]);
        assert_eq!(l.size, Size::new(100, 100));
        assert!(l.can_scroll_forward && !l.can_scroll_backward);
        let s = state.scroll_by(45.0, 20, &p, &mut items).unwrap();
        assert_eq!(s.consumed, 45.0);
        assert_eq!(state.first_visible_item_index(), 1);
        assert_eq!(state.first_visible_item_scroll_offset(), 15);
        // Al final: 20 * 30 - 100 = 500 como máximo.
        let s = state.scroll_by(1000.0, 20, &p, &mut items).unwrap();
        assert_eq!(s.consumed, 455.0);
        assert!(!state.can_scroll_forward());
        assert_eq!(state.first_visible_item_index(), 16);
        assert_eq!(state.first_visible_item_scroll_offset(), 20);
    }

    #[test]
    fn small_scroll_skips_measure_and_keeps_fraction() {
        let mut items = Fixed::new(vec![30; 20]);
        let mut state = LazyListState::new(0, 0);
        let p = params(100);
        state.measure(20, &p, &mut items).unwrap();
        // Sin elementos compuestos: el desplazamiento corto no mide.
        items.composed = Some(0..0);
        assert_eq!(
            state.scroll_by(0.4, 20, &p, &mut items).unwrap().consumed,
            0.4
        );
        assert_eq!(state.first_visible_item_scroll_offset(), 0);
        assert_eq!(
            state.scroll_by(0.4, 20, &p, &mut items).unwrap().consumed,
            0.4
        );
        assert_eq!(state.first_visible_item_scroll_offset(), 1);
        assert_eq!(state.layout_info().items[0].y, -1);
    }

    #[test]
    fn missing_protocol_converges() {
        let mut items = Fixed::new(vec![30; 20]);
        items.composed = Some(0..0);
        let mut state = LazyListState::new(5, 0);
        let p = params(100);
        let mut rounds = 0;
        loop {
            rounds += 1;
            let l = state.measure(20, &p, &mut items).unwrap();
            match l.missing.clone() {
                Some(r) => {
                    let c = items.composed.clone().unwrap();
                    let lo = if c.is_empty() {
                        r.start
                    } else {
                        c.start.min(r.start)
                    };
                    items.composed = Some(lo..c.end.max(r.end));
                }
                None => break,
            }
            assert_eq!(state.first_visible_item_index(), 5);
            assert!(rounds < 10);
        }
        assert_eq!(indices(state.layout_info()), [5, 6, 7, 8]);
    }

    #[test]
    fn follows_first_item_key_within_window() {
        let mut items = Fixed::new(vec![30; 300]);
        let mut state = LazyListState::new(0, 0);
        let p = params(100);
        state.measure(300, &p, &mut items).unwrap();
        // Diez elementos nuevos arriba: el primero visible sigue siendo la
        // clave 1000, ahora en el índice 10.
        let mut keys: Vec<u64> = (0..10).map(|k| k + 1).collect();
        keys.extend(items.keys.iter().copied());
        items.keys = keys;
        items.heights = vec![30; 310];
        state.measure(310, &p, &mut items).unwrap();
        assert_eq!(state.first_visible_item_index(), 10);
        // Doscientos más: la clave queda fuera de la ventana [0, 130) y se
        // conserva el índice.
        let mut keys: Vec<u64> = (0..200).map(|k| k + 5000).collect();
        keys.extend(items.keys.iter().copied());
        items.keys = keys;
        items.heights = vec![30; 510];
        state.measure(510, &p, &mut items).unwrap();
        assert_eq!(state.first_visible_item_index(), 10);
        assert_eq!(state.first_visible_item_key(), Some(5010));
    }

    #[test]
    fn save_restore_and_semantics() {
        let mut items = Fixed::new(vec![30; 20]);
        let mut state = LazyListState::new(3, 7);
        let p = params(100);
        state.measure(20, &p, &mut items).unwrap();
        assert_eq!(state.save(), (3, 7));
        let restored = LazyListState::restore(state.save());
        assert_eq!(restored.first_visible_item_index(), 3);
        let sem = state.semantics();
        assert_eq!(sem.row_count, 20);
        assert_eq!(sem.scroll_value, 1507.0);
        assert_eq!(sem.scroll_max_value, 1607.0);
        assert_eq!(sem.viewport_length, 100.0);
        assert_eq!(
            state.semantic_scroll_to_index(20, 20, &p, &mut items),
            Err(LazyListError::IndexOutOfBounds {
                index: 20,
                count: 20
            })
        );
        assert_eq!(index_for_key(&mut items, 20, 1004), Some(4));
    }

    #[test]
    fn moving_the_key_window_measures_again() {
        // Ancho ajustado al contenido; solo el elemento 50 es ancho.
        let mut items = LazyItemsFn {
            key: |i: usize| i as u64,
            measure: |i: usize, c: Constraints| {
                Some(Size::new(
                    if i == 50 { 90 } else { 40 }.min(c.max_width),
                    30,
                ))
            },
        };
        let mut state = LazyListState::new(100, 0);
        let p = params(100);
        assert_eq!(state.measure(200, &p, &mut items).unwrap().size.width, 40);
        let s = state.scroll_by(-100_000.0, 200, &p, &mut items).unwrap();
        assert_eq!(s.consumed, -3000.0);
        assert_eq!(state.first_visible_item_index(), 0);
        // La medida del desplazamiento recorrió hacia atrás todos los
        // elementos (el 50 incluido) y movió la ventana de claves de [0, 220)
        // a [0, 130); la repetida mide solo los visibles.
        assert_eq!(state.layout_info().size.width, 40);
        assert_eq!(indices(state.layout_info()), [0, 1, 2, 3]);
    }

    #[test]
    fn state_is_send() {
        fn assert_send<T: Send + 'static>() {}
        assert_send::<LazyListState>();
    }
}
