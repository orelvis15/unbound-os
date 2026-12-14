//! Una ventana: el motor de la app más la cola de órdenes para el anfitrión.
//! Sin JNI, para poder probarla en el ordenador.

use std::sync::{Arc, OnceLock};

use unbound_ui::{
    App, DirectionMode, Env, EventKind, Executor, PlatformEvent, Runtime, ThreadPool,
};

use crate::commands::CommandQueue;
use crate::layout::{LayoutParams, LayoutState, LeafHost};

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
    fn drain(&mut self) -> Option<Vec<u8>>;
    /// Medida y colocación: `[ancho, alto, (índice, generación, x, y, w, h, wc, hc)*]`.
    fn layout(&mut self, constraints: [i32; 4], leaves: &mut dyn LeafHost) -> Vec<i32>;
    fn save(&self) -> Option<Vec<u8>>;
    fn destroy(&mut self);
}

pub struct Window<A: App> {
    rt: Runtime<A>,
    queue: CommandQueue,
    screen: Screen,
    seen_errors: u64,
    layout: LayoutState,
}

impl<A: App> Window<A> {
    pub fn new(
        saved: Option<&[u8]>,
        screen: Screen,
        env: Env,
        executor: Arc<dyn Executor>,
        waker: Arc<dyn Fn() + Send + Sync>,
    ) -> Window<A> {
        let queue = CommandQueue::new();
        let rt = Runtime::<A>::with_env(env, saved, queue.sink(), executor, waker);
        let mut w = Window {
            rt,
            queue,
            screen,
            seen_errors: 0,
            layout: LayoutState::default(),
        };
        w.note_errors();
        w
    }

    pub fn runtime(&self) -> &Runtime<A> {
        &self.rt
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

    fn flush(&mut self) -> Option<Vec<u8>> {
        self.note_errors();
        self.queue.take()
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

    fn drain(&mut self) -> Option<Vec<u8>> {
        self.rt.drain();
        self.flush()
    }

    fn layout(&mut self, constraints: [i32; 4], leaves: &mut dyn LeafHost) -> Vec<i32> {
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
        match crate::layout::layout(self.rt.tree(), &params, leaves, &mut self.layout) {
            Ok(out) => out,
            Err(e) => {
                // Árbol que Compose rechazaría: se informa con el siguiente lote.
                self.queue.compose_error(&format!("diseño: {e}"));
                Vec::new()
            }
        }
    }

    fn save(&self) -> Option<Vec<u8>> {
        self.rt.save()
    }

    fn destroy(&mut self) {
        self.rt.destroy();
    }
}
