//! Una ventana: el motor de la app más la cola de órdenes para el anfitrión.
//! Sin JNI, para poder probarla en el ordenador.

use std::sync::{Arc, OnceLock};

use unbound_ui::{
    App, DirectionMode, Env, EventKind, Executor, PlatformEvent, Runtime, ThreadPool,
};

use crate::commands::CommandQueue;
use crate::layout::{LayoutParams, LayoutState, LeafHost};
use crate::lazy::{ListInfo, Lists};

/// Parámetros de pantalla que fija el anfitrión al crear la ventana.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Screen {
    pub density: f32,
    pub font_scale: f32,
    pub rtl: bool,
}

/// Grupo de trabajadores compartido por todas las ventanas del proceso. Dos
/// hilos bastan para efectos breves y no pesan en teléfonos de 2 GB.
pub fn shared_executor() -> Arc<dyn Executor> {
    static POOL: OnceLock<Arc<ThreadPool>> = OnceLock::new();
    POOL.get_or_init(|| Arc::new(ThreadPool::new(2))).clone()
}

/// Operaciones de una ventana sin conocer el tipo de la app.
pub trait AnyWindow {
    fn take(&mut self) -> Option<Vec<u8>>;
    fn event(&mut self, target: u64, kind: EventKind) -> Option<Vec<u8>>;
    fn platform(&mut self, subscription: u64, ev: PlatformEvent) -> Option<Vec<u8>>;
    /// Respuesta del anfitrión a una orden (`ctx.call`).
    fn call_result(&mut self, id: u64, result: unbound_ui::CallResult) -> Option<Vec<u8>>;
    fn drain(&mut self) -> Option<Vec<u8>>;
    /// Medida y colocación de la ventana (`root` 0) o de un diálogo (`root`,
    /// su id): `[ancho, alto, (índice, generación, x, y, w, h, wc, hc)*]`.
    /// `[-1]` si una lista perezosa necesitó componer elementos: el anfitrión
    /// aplica el lote pendiente (`take`) y vuelve a pedir la colocación.
    fn layout(&mut self, root: u64, constraints: [i32; 4], leaves: &mut dyn LeafHost) -> Vec<i32>;
    /// Desplaza la lista `node` (positivo: hacia delante) en la siguiente pasada.
    fn scroll(&mut self, node: u64, delta: f32);
    /// Lleva la lista `node` al elemento `index` en la siguiente pasada.
    fn scroll_to_item(&mut self, node: u64, index: usize, offset: i32);
    /// Estado de la lista `node` tras la última pasada.
    fn list_info(&mut self, node: u64) -> Option<ListInfo>;
    fn save(&self) -> Option<Vec<u8>>;
    fn destroy(&mut self);
}

pub struct Window<A: App> {
    rt: Runtime<A>,
    queue: CommandQueue,
    screen: Screen,
    seen_errors: u64,
    layout: LayoutState,
    lists: Lists,
}

/// Composiciones seguidas que puede pedir una sola colocación.
pub const MAX_LAZY_ROUNDS: u32 = 8;
/// Distancia máxima (en elementos) para unir la ventana compuesta con los
/// que faltan; más lejos, la lista saltó y se compone solo lo que falta.
const JOIN_GAP: usize = 32;

impl<A: App> Window<A> {
    pub fn new(
        saved: Option<&[u8]>,
        screen: Screen,
        env: Env,
        executor: Arc<dyn Executor>,
        waker: Arc<dyn Fn() + Send + Sync>,
    ) -> Window<A> {
        let queue = CommandQueue::new();
        let (app_saved, lists_saved) = match saved {
            Some(b) => crate::lazy::decode_saved(b),
            None => (None, Default::default()),
        };
        let rt = Runtime::<A>::with_env(env, app_saved, queue.sink(), executor, waker);
        let mut lists = Lists::default();
        lists.restore(lists_saved);
        let mut w = Window {
            rt,
            queue,
            screen,
            seen_errors: 0,
            layout: LayoutState::default(),
            lists,
        };
        w.note_errors();
        w
    }

    pub fn runtime(&self) -> &Runtime<A> {
        &self.rt
    }

    pub fn runtime_mut(&mut self) -> &mut Runtime<A> {
        &mut self.rt
    }

    fn note_errors(&mut self) {
        let n = self.rt.stats().compose_errors;
        if n != self.seen_errors {
            self.seen_errors = n;
            if let Some(e) = self.rt.last_error() {
                self.queue.compose_error(&e.to_string());
            }
        }
    }

    /// Clave de la lista perezosa `node`, si sigue viva.
    fn list_key(&self, node: u64) -> Option<unbound_ui::Key> {
        let id = unbound_ui::NodeId::from_u64(node);
        let tree = self.rt.tree();
        (tree.kind(id) == Some(unbound_ui::Kind::LazyColumn))
            .then(|| tree.key(id).cloned())
            .flatten()
    }

    /// Compone los elementos que faltan a la lista `node`. Devuelve si hay un
    /// lote nuevo que aplicar antes de repetir la colocación.
    fn compose_missing(&mut self, node: u64, missing: std::ops::Range<usize>) -> bool {
        let Some(key) = self.list_key(node) else {
            return false;
        };
        let current = self.rt.lazy_window(&key).unwrap_or(0..0);
        let window = if current.is_empty()
            || missing.start > current.end + JOIN_GAP
            || current.start > missing.end + JOIN_GAP
        {
            missing
        } else {
            current.start.min(missing.start)..current.end.max(missing.end)
        };
        let changed = self.rt.set_lazy_windows([(key, window)]);
        self.note_errors();
        changed
    }

    /// Tras una colocación, cada lista compone solo lo colocado: lo que salió
    /// de la vista se descarta, como hace `LazyLayout` (el lote se aplica
    /// después). Olvida el estado de las listas que ya no existen.
    fn trim_lists(&mut self) {
        let tree = self.rt.tree();
        let mut alive = Vec::new();
        let mut stack = vec![unbound_ui::NodeId::ROOT];
        while let Some(id) = stack.pop() {
            let children = tree.children(id);
            if tree.kind(id) == Some(unbound_ui::Kind::LazyColumn)
                && let Some(k) = tree.key(id)
            {
                alive.push(k.clone());
            }
            stack.extend_from_slice(children);
        }
        let mut windows = Vec::new();
        for k in &alive {
            if let Some(e) = self.lists.get(k) {
                let placed = e.placed_range();
                if self.rt.lazy_window(k).is_some_and(|w| w != placed) {
                    windows.push((k.clone(), placed));
                }
            }
        }
        self.lists.retain(&alive);
        if !windows.is_empty() {
            self.rt.set_lazy_windows(windows);
            self.note_errors();
        }
    }

    fn flush(&mut self) -> Option<Vec<u8>> {
        self.note_errors();
        self.apply_scroll_requests();
        self.queue.take()
    }

    /// Desplazamientos pedidos por la app (`ctx.scroll_to_item`): se guardan
    /// en el estado de la lista, que los aplica en la siguiente pasada, y se
    /// pide esa pasada aunque no haya parches. La petición para una lista que
    /// no está en el árbol al colocar se olvida con el resto de su estado.
    fn apply_scroll_requests(&mut self) {
        let requests = self.rt.take_scroll_requests();
        if requests.is_empty() {
            return;
        }
        for r in requests {
            self.lists.scroll_to_item(&r.list, r.index, r.offset);
        }
        self.queue.relayout();
    }
}

impl<A: App> AnyWindow for Window<A> {
    fn take(&mut self) -> Option<Vec<u8>> {
        self.flush()
    }

    fn event(&mut self, target: u64, kind: EventKind) -> Option<Vec<u8>> {
        self.rt.event(target, kind);
        self.flush()
    }

    fn platform(&mut self, subscription: u64, ev: PlatformEvent) -> Option<Vec<u8>> {
        self.rt.platform_event(subscription, ev);
        self.flush()
    }

    fn call_result(&mut self, id: u64, result: unbound_ui::CallResult) -> Option<Vec<u8>> {
        self.rt.call_result(id, result);
        self.flush()
    }

    fn drain(&mut self) -> Option<Vec<u8>> {
        self.rt.drain();
        self.flush()
    }

    fn layout(&mut self, root: u64, constraints: [i32; 4], leaves: &mut dyn LeafHost) -> Vec<i32> {
        // El aspecto de la app manda sobre el sistema (LocalLayoutDirection,
        // LocalDensity.fontScale en Compose).
        let a = self.queue.appearance();
        let mut screen = self.screen;
        match a.direction {
            DirectionMode::Ltr => screen.rtl = false,
            DirectionMode::Rtl => screen.rtl = true,
            DirectionMode::System => {}
        }
        screen.font_scale *= a.text_scale;
        let params = LayoutParams {
            constraints,
            screen,
        };
        match crate::layout::layout(
            self.rt.tree(),
            unbound_ui::NodeId::from_u64(root),
            &params,
            leaves,
            &mut self.layout,
            &mut self.lists,
        ) {
            Ok(out) => {
                self.trim_lists();
                out
            }
            Err(unbound_ui_layout::LayoutError::LazyMissing { key, start, end }) => {
                if self.compose_missing(key, start..end) {
                    vec![-1]
                } else {
                    self.queue.compose_error(&format!(
                        "diseño: la lista {key} no compuso {start}..{end}"
                    ));
                    Vec::new()
                }
            }
            Err(e) => {
                // Árbol que Compose rechazaría: se informa con el siguiente lote.
                self.queue.compose_error(&format!("diseño: {e}"));
                Vec::new()
            }
        }
    }

    fn save(&self) -> Option<Vec<u8>> {
        let app = self.rt.save();
        let lists = self.lists.save();
        if lists.is_empty() {
            return app;
        }
        Some(crate::lazy::encode_saved(app.as_deref(), &lists))
    }

    fn scroll(&mut self, node: u64, delta: f32) {
        if let Some(k) = self.list_key(node) {
            self.lists.scroll(&k, delta);
        }
    }

    fn scroll_to_item(&mut self, node: u64, index: usize, offset: i32) {
        if let Some(k) = self.list_key(node) {
            self.lists.scroll_to_item(&k, index, offset);
        }
    }

    fn list_info(&mut self, node: u64) -> Option<ListInfo> {
        let k = self.list_key(node)?;
        self.lists.info(&k)
    }

    fn destroy(&mut self) {
        self.rt.destroy();
    }
}
