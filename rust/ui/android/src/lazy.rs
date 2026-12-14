//! Estado de las listas perezosas de una ventana (`LazyListState` de cada
//! `lazy_column`), entre pasadas de medida.
//!
//! El motor de colocación pide a [`Pass`] la medida de cada lista; esta usa
//! `unbound_ui_layout::LazyListState` (el `measureLazyList` de Compose) con
//! las claves de la app y los elementos ya compuestos. Si faltan elementos, la
//! pasada termina y la ventana compone los que faltan (como la subcomposición
//! de `LazyLayout`, pero entre dos pasadas porque las hojas las mide el
//! anfitrión).
//!
//! El desplazamiento que pide el anfitrión (arrastre, lanzamiento o
//! accesibilidad) se guarda como pendiente y se aplica en la siguiente
//! pasada con `scroll_by`, que es lo que hace `LazyListState.onScroll` en el
//! `forceRemeasure` de Compose. Lo consumido queda para el anfitrión, que lo
//! necesita para parar un lanzamiento al llegar a un extremo.

use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;

use unbound_ui::{Arrangement, Horizontal, Key, NodeId, Tree};
use unbound_ui_layout as lay;

/// Una lista: su estado y lo que el anfitrión necesita de la última pasada.
pub(crate) struct ListEntry {
    state: lay::LazyListState,
    /// Si ya se midió (Compose no desplaza antes de la primera medida).
    measured: bool,
    /// Desplazamiento pedido aún sin aplicar (positivo: hacia delante).
    pending: f32,
    /// Consumido desde la última consulta del anfitrión.
    consumed: f32,
    /// Índices colocados en la última pasada, en orden.
    pub(crate) placed: Vec<usize>,
    /// Número de elementos en la última pasada.
    count: usize,
    /// Hay un `request_scroll_to_item` pendiente de medir.
    requested: bool,
    /// Medidas hechas (ver [`ListInfo::measures`]).
    measures: u64,
    /// Claves y parámetros de la última medida.
    inputs: Option<(Rc<[u64]>, lay::LazyColumnParams)>,
    /// Sello de medida (`Tree::measure_stamp`) de cada elemento medido, por
    /// clave: si alguno cambia, la lista se vuelve a medir.
    stamps: HashMap<u64, u64>,
}

impl ListEntry {
    fn new(saved: Option<(usize, i32)>) -> ListEntry {
        ListEntry {
            state: saved.map_or_else(lay::LazyListState::default, lay::LazyListState::restore),
            measured: false,
            pending: 0.0,
            consumed: 0.0,
            placed: Vec::new(),
            count: 0,
            requested: false,
            measures: 0,
            inputs: None,
            stamps: HashMap::new(),
        }
    }

    /// Rango de índices colocados (vacío si no hay ninguno).
    pub(crate) fn placed_range(&self) -> Range<usize> {
        match (self.placed.iter().min(), self.placed.iter().max()) {
            (Some(&a), Some(&b)) => a..b + 1,
            _ => 0..0,
        }
    }
}

/// Lo que el anfitrión lee de una lista tras una pasada.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ListInfo {
    /// Consumido desde la consulta anterior (positivo: hacia delante).
    pub consumed: f32,
    pub can_scroll_backward: bool,
    pub can_scroll_forward: bool,
    pub first_visible_item_index: usize,
    pub first_visible_item_scroll_offset: i32,
    pub item_count: usize,
    /// `ScrollAxisRange` de la semántica de Compose.
    pub scroll_value: f32,
    pub scroll_max_value: f32,
    /// Alto visible sin el relleno del contenido.
    pub viewport_length: f32,
    /// Medidas de la lista hechas hasta ahora (no cuenta las pasadas que
    /// reutilizan la última medida).
    pub measures: u64,
}

/// Listas de una ventana, por la clave de la lista.
#[derive(Default)]
pub struct Lists {
    entries: HashMap<Key, ListEntry>,
    /// Posiciones guardadas que aún no se han usado (tras recrear la ventana).
    restored: HashMap<String, (usize, i32)>,
}

impl Lists {
    pub(crate) fn restore(&mut self, saved: HashMap<String, (usize, i32)>) {
        self.restored = saved;
    }

    /// `(clave, índice, desplazamiento)` de cada lista, para guardarlas como
    /// `LazyListState.Saver`.
    pub(crate) fn save(&self) -> Vec<(String, usize, i32)> {
        let mut out: Vec<(String, usize, i32)> = self
            .entries
            .iter()
            .map(|(k, e)| {
                let (i, o) = e.state.save();
                (key_name(k), i, o)
            })
            .collect();
        // Las que no llegaron a medirse conservan su posición guardada.
        for (k, &(i, o)) in &self.restored {
            if !out.iter().any(|(n, _, _)| n == k) {
                out.push((k.clone(), i, o));
            }
        }
        out.sort();
        out
    }

    fn entry(&mut self, key: &Key) -> &mut ListEntry {
        if !self.entries.contains_key(key) {
            let saved = self.restored.remove(&key_name(key));
            self.entries.insert(key.clone(), ListEntry::new(saved));
        }
        self.entries.get_mut(key).expect("recién creada")
    }

    pub(crate) fn get(&self, key: &Key) -> Option<&ListEntry> {
        self.entries.get(key)
    }

    /// Desplazamiento pedido por el anfitrión; se aplica en la siguiente pasada.
    pub(crate) fn scroll(&mut self, key: &Key, delta: f32) {
        if delta.is_finite() {
            self.entry(key).pending += delta;
        }
    }

    /// Lleva la lista al elemento `index` en la siguiente pasada
    /// (`scrollToItem`, también la acción `scrollToIndex` de accesibilidad).
    pub(crate) fn scroll_to_item(&mut self, key: &Key, index: usize, offset: i32) {
        let e = self.entry(key);
        e.pending = 0.0;
        e.requested = true;
        e.state.request_scroll_to_item(index, offset);
    }

    /// Estado de la lista tras la última pasada; consume lo desplazado.
    pub(crate) fn info(&mut self, key: &Key) -> Option<ListInfo> {
        let e = self.entries.get_mut(key)?;
        let s = e.state.semantics();
        let info = ListInfo {
            consumed: e.consumed,
            can_scroll_backward: e.state.can_scroll_backward(),
            can_scroll_forward: e.state.can_scroll_forward(),
            first_visible_item_index: e.state.first_visible_item_index(),
            first_visible_item_scroll_offset: e.state.first_visible_item_scroll_offset(),
            item_count: e.count,
            scroll_value: s.scroll_value,
            scroll_max_value: s.scroll_max_value,
            viewport_length: s.viewport_length,
            measures: e.measures,
        };
        e.consumed = 0.0;
        Some(info)
    }

    /// Olvida las listas que ya no están en el árbol.
    pub(crate) fn retain(&mut self, alive: &[Key]) {
        self.entries.retain(|k, _| alive.contains(k));
    }
}

/// Nombre estable de una clave para guardarla.
fn key_name(k: &Key) -> String {
    k.to_string()
}

/// Una pasada de medida: el árbol publicado y las listas de la ventana.
pub(crate) struct Pass<'a, M> {
    pub(crate) tree: &'a Tree<M>,
    pub(crate) lists: &'a mut Lists,
}

/// Claves de la app y elementos compuestos, como `LazyListItemProvider`.
struct Source<'s> {
    keys: &'s [u64],
    items: &'s mut dyn lay::LazyItemMeasure,
}

impl lay::LazyItems for Source<'_> {
    fn key(&mut self, index: usize) -> u64 {
        self.keys[index]
    }

    fn measure(
        &mut self,
        index: usize,
        c: lay::Constraints,
    ) -> Result<lay::Size, lay::NotComposed> {
        self.items.measure(index, c).ok_or(lay::NotComposed)
    }
}

fn unsupported(key: u64, reason: &'static str) -> lay::LayoutError {
    lay::LayoutError::LazyUnsupported { key, reason }
}

fn list_error(key: u64, e: lay::LazyListError) -> lay::LayoutError {
    match e {
        // checkScrollableContainerConstraints.
        lay::LazyListError::InfiniteHeight => lay::LayoutError::InfiniteScrollConstraints {
            key,
            vertical: true,
        },
        lay::LazyListError::NegativeContentPadding => {
            unsupported(key, "relleno del contenido negativo")
        }
        lay::LazyListError::Constraints(_) => unsupported(key, "restricciones inválidas"),
        lay::LazyListError::IndexOutOfBounds { .. } => unsupported(key, "índice fuera de la lista"),
    }
}

fn horizontal(a: Horizontal) -> lay::Horizontal {
    match a {
        Horizontal::Start => lay::Horizontal::Start,
        Horizontal::CenterHorizontally => lay::Horizontal::CenterHorizontally,
        Horizontal::End => lay::Horizontal::End,
    }
}

impl<M: Clone + 'static> lay::LazyLists for Pass<'_, M> {
    fn measure(
        &mut self,
        key: u64,
        constraints: lay::Constraints,
        density: lay::Density,
        direction: lay::LayoutDirection,
        items: &mut dyn lay::LazyItemMeasure,
    ) -> Result<lay::LazyOutcome, lay::LayoutError> {
        let id = NodeId::from_u64(key);
        let (_, params) = self
            .tree
            .layout_data(id)
            .ok_or_else(|| unsupported(key, "lista sin nodo"))?;
        let lp = params
            .lazy
            .as_ref()
            .ok_or_else(|| unsupported(key, "lista sin datos"))?;
        let list_key = self.tree.key(id).expect("nodo vivo").clone();
        let [start, top, end, bottom] = lp.content_padding;
        let p = lay::LazyColumnParams {
            constraints,
            content_padding: lay::LazyContentPadding::from_dp(
                lay::Dp(start.0),
                lay::Dp(top.0),
                lay::Dp(end.0),
                lay::Dp(bottom.0),
                density,
            ),
            // `verticalArrangement = Arrangement.spacedBy(d)`; el resto de
            // disposiciones colocan como `Top` (la medida portada solo
            // admite el espaciado).
            spacing: match params.arrangement {
                Arrangement::SpacedBy(d) => lay::Dp(d.0).round_to_px(density),
                _ => 0,
            },
            horizontal_alignment: horizontal(params.horizontal),
            layout_direction: direction,
            beyond_bounds_item_count: 0,
        };
        let count = lp.keys.len();
        // Sello de cada elemento compuesto, por clave.
        let stamps: HashMap<u64, u64> = self
            .tree
            .children(id)
            .iter()
            .filter_map(|&c| match self.tree.key(c)? {
                Key::Int(k) => Some((*k, self.tree.measure_stamp(c)?)),
                _ => None,
            })
            .collect();
        let mut src = Source {
            keys: &lp.keys,
            items,
        };
        let e = self.lists.entry(&list_key);
        e.count = count;
        // Compose solo mide la lista si cambian sus datos, sus restricciones o
        // parámetros, o algo dentro de un elemento medido (la petición de
        // medida sube al padre), y al desplazar. `measure` no es idempotente
        // (consume la fracción pendiente y recalcula el ancho), así que en las
        // demás pasadas se reutiliza la última medida.
        let same_inputs = e
            .inputs
            .as_ref()
            .is_some_and(|(k, q)| (Rc::ptr_eq(k, &lp.keys) || k[..] == lp.keys[..]) && *q == p);
        let items_changed = e
            .stamps
            .iter()
            .any(|(k, st)| stamps.get(k).is_some_and(|now| now != st));
        let scrolling = e.pending != 0.0 && e.measured;
        if scrolling {
            let s = e
                .state
                .scroll_by(e.pending, count, &p, &mut src)
                .map_err(|x| list_error(key, x))?;
            if let Some(r) = s.missing {
                // El estado no cambió: el desplazamiento sigue pendiente.
                return Ok(lay::LazyOutcome::Missing(r));
            }
            e.consumed += s.consumed;
            e.measures += 1;
            e.pending = 0.0;
            // Si el estado solo movió lo ya medido (el atajo de Compose sin
            // volver a medir), los subárboles se miden igual en esta pasada
            // para colocarlos: es reutilizar sus `Placeable`. Un elemento que
            // cambió de tamaño entre medias habría pedido medir la lista.
            if !replay(e, &p, &mut src)? {
                let l = e
                    .state
                    .measure(count, &p, &mut src)
                    .map_err(|x| list_error(key, x))?;
                if let Some(r) = l.missing.clone() {
                    return Ok(lay::LazyOutcome::Missing(r));
                }
                e.measures += 1;
            }
        } else if !e.measured
            || e.requested
            || !same_inputs
            || items_changed
            || !replay(e, &p, &mut src)?
        {
            let l = e
                .state
                .measure(count, &p, &mut src)
                .map_err(|x| list_error(key, x))?;
            if let Some(r) = l.missing.clone() {
                return Ok(lay::LazyOutcome::Missing(r));
            }
            e.measures += 1;
        }
        let l = e.state.layout_info();
        let placed: Vec<(usize, i32, i32)> = l.items.iter().map(|i| (i.index, i.x, i.y)).collect();
        let size = l.size;
        e.measured = true;
        e.requested = false;
        e.placed = placed.iter().map(|p| p.0).collect();
        e.inputs = Some((lp.keys.clone(), p));
        e.stamps = stamps;
        Ok(lay::LazyOutcome::Placed(lay::LazyPlacement {
            size,
            placed,
        }))
    }
}

/// Vuelve a medir los elementos colocados en la última medida con las mismas
/// restricciones, sin medir la lista (los subárboles se colocan en cada
/// pasada). Devuelve `false` si alguno ya no está compuesto o cambió de
/// tamaño: entonces hay que medir la lista.
fn replay(
    e: &ListEntry,
    p: &lay::LazyColumnParams,
    src: &mut Source<'_>,
) -> Result<bool, lay::LayoutError> {
    let Ok(c) = p.item_constraints() else {
        return Ok(false);
    };
    for it in &e.state.layout_info().items {
        match lay::LazyItems::measure(src, it.index, c) {
            Ok(size) if c.constrain_size(size) == it.size => {}
            _ => return Ok(false),
        }
    }
    Ok(true)
}

/// Envoltorio del estado guardado de una ventana: el de la app y la posición
/// de cada lista. `b"UBW1"`, `u32` longitud del de la app (`u32::MAX` si no
/// hay), sus bytes, `u16` listas y por cada una `u16` longitud de la clave, la
/// clave en UTF-8, `u32` índice e `i32` desplazamiento, todo en little endian.
pub(crate) const SAVE_MAGIC: &[u8; 4] = b"UBW1";

pub(crate) fn encode_saved(app: Option<&[u8]>, lists: &[(String, usize, i32)]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(SAVE_MAGIC);
    match app {
        Some(a) => {
            out.extend_from_slice(&(a.len() as u32).to_le_bytes());
            out.extend_from_slice(a);
        }
        None => out.extend_from_slice(&u32::MAX.to_le_bytes()),
    }
    let n = lists.len().min(u16::MAX as usize);
    out.extend_from_slice(&(n as u16).to_le_bytes());
    for (k, i, o) in lists.iter().take(n) {
        let kb = &k.as_bytes()[..k.len().min(u16::MAX as usize)];
        out.extend_from_slice(&(kb.len() as u16).to_le_bytes());
        out.extend_from_slice(kb);
        out.extend_from_slice(&(*i as u32).to_le_bytes());
        out.extend_from_slice(&o.to_le_bytes());
    }
    out
}

/// Estado de la app y posiciones de las listas. Un estado sin envoltorio
/// (anterior a las listas) es entero de la app.
pub(crate) type Saved<'b> = (Option<&'b [u8]>, HashMap<String, (usize, i32)>);

pub(crate) fn decode_saved(b: &[u8]) -> Saved<'_> {
    fn parse(b: &[u8]) -> Option<Saved<'_>> {
        let rest = b.strip_prefix(SAVE_MAGIC)?;
        let (len, rest) = rest.split_first_chunk::<4>()?;
        let len = u32::from_le_bytes(*len);
        let (app, mut rest) = if len == u32::MAX {
            (None, rest)
        } else {
            let len = len as usize;
            (Some(rest.get(..len)?), rest.get(len..)?)
        };
        let (n, r) = rest.split_first_chunk::<2>()?;
        rest = r;
        let mut lists = HashMap::new();
        for _ in 0..u16::from_le_bytes(*n) {
            let (kl, r) = rest.split_first_chunk::<2>()?;
            let kl = u16::from_le_bytes(*kl) as usize;
            let key = std::str::from_utf8(r.get(..kl)?).ok()?.to_string();
            let r = r.get(kl..)?;
            let (i, r) = r.split_first_chunk::<4>()?;
            let (o, r) = r.split_first_chunk::<4>()?;
            lists.insert(
                key,
                (u32::from_le_bytes(*i) as usize, i32::from_le_bytes(*o)),
            );
            rest = r;
        }
        rest.is_empty().then_some((app, lists))
    }
    parse(b).unwrap_or((Some(b), HashMap::new()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_state_round_trips() {
        let lists = vec![("peers".to_string(), 120, -3), ("#7".to_string(), 0, 0)];
        let b = encode_saved(Some(&[1, 2, 3]), &lists);
        let (app, got) = decode_saved(&b);
        assert_eq!(app, Some(&[1u8, 2, 3][..]));
        assert_eq!(got.get("peers"), Some(&(120, -3)));
        assert_eq!(got.get("#7"), Some(&(0, 0)));
        let b = encode_saved(None, &[]);
        assert_eq!(decode_saved(&b), (None, HashMap::new()));
    }

    #[test]
    fn state_without_envelope_belongs_to_the_app() {
        let raw = [1u8, 42, 0, 0, 0];
        assert_eq!(decode_saved(&raw), (Some(&raw[..]), HashMap::new()));
        // Un envoltorio dañado tampoco se descarta: se entrega a la app.
        let mut bad = encode_saved(Some(&[9]), &[("x".into(), 1, 1)]);
        bad.pop();
        assert_eq!(decode_saved(&bad).0, Some(&bad[..]));
    }
}
